use super::*;
use gpui::{AppContext as _, Div, Focusable as _, Stateful, Task};
use std::collections::HashSet;
use zephium_search::Error;

pub(super) struct DragResult {
    pub id: u64,
    pub generation: u64,
}
struct DragLabel(SharedString, Look);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.1.palette;
        div()
            .bg(p.surface.overlay)
            .text_color(p.text.primary)
            .rounded(radius::BUTTON)
            .p(space::S12)
            .max_w(px(280.))
            .truncate()
            .shadow(self.1.depth(Elevation::Popover))
            .child(self.0.clone())
    }
}

#[derive(Default)]
pub(super) struct Previews {
    pub reader: Option<Arc<zephium_search::Pictures>>,
    images: indexmap::IndexMap<u64, Arc<RenderImage>>,
    failed: HashSet<u64>,
    loading: HashMap<u64, Task<()>>,
}
impl Previews {
    pub fn clear(&mut self, cx: &mut Context<SearchLayer>) {
        for image in self.images.drain(..).map(|(_, image)| image) {
            cx.drop_image(image, None);
        }
        *self = Self::default();
    }
    pub fn attach(&self, f: &mut Found) {
        let Some(image) = self.images.get(&f.id) else {
            return;
        };
        let pic = match &mut f.face {
            Face::Image { picture, .. }
            | Face::Video { picture, .. }
            | Face::Product { picture, .. } => Some(picture),
            Face::Person { picture, .. } | Face::News { picture, .. } => picture.as_mut(),
            _ => f.picture.as_mut(),
        };
        // Geometry always uses the metadata that arrived with the result.
        if let Some(pic) = pic {
            pic.image = Some(image.clone());
        }
    }
}

impl SearchLayer {
    pub(super) fn load_visible(&mut self, search: &Search, visible: Rect, cx: &mut Context<Self>) {
        let Some(reader) = self.previews.reader.clone() else {
            return;
        };
        if self.previews.loading.len() >= 2 || self.canvas.read(cx).camera().zoom() < 0.3 {
            return;
        }
        let Some(subject) = &self.subject else { return };
        let slots = self.slots(search);
        for (i, slot) in slots.iter().filter(|(_, r)| visible.overlaps(*r)) {
            let found = &self.found[*i].0;
            let id = found.id;
            if self.previews.loading.len() >= 2 {
                break;
            }
            if self.previews.images.contains_key(&id)
                || self.previews.failed.contains(&id)
                || self.previews.loading.contains_key(&id)
            {
                continue;
            }
            if found.picture.is_none()
                && !matches!(
                    found.face,
                    Face::Image { .. }
                        | Face::News { .. }
                        | Face::Video { .. }
                        | Face::Person { .. }
                        | Face::Product { .. }
                )
            {
                continue;
            }
            let Some(pic) = subject
                .hits()
                .get(id as usize - 1)
                .and_then(|h| h.first.item.picture.clone())
            else {
                continue;
            };
            let side = if slot.size.x > 180. { 448 } else { 288 };
            const BUDGET: usize = 18 << 20;
            let reserved =
                self.previews.loading.len() * 448 * 448 * 4 + side as usize * side as usize * 4;
            let mut used = self
                .previews
                .images
                .values()
                .map(|img| crate::media::bytes(img))
                .sum::<usize>();
            while used + reserved > BUDGET
                || self.previews.images.len() + self.previews.loading.len() >= 24
            {
                let Some(&out) = self.previews.images.keys().find(|&&candidate| {
                    !slots
                        .iter()
                        .any(|(j, r)| self.found[*j].0.id == candidate && visible.overlaps(*r))
                }) else {
                    return;
                };
                if let Some(img) = self.previews.images.shift_remove(&out) {
                    used -= crate::media::bytes(&img);
                    cx.drop_image(img, None);
                }
            }
            let reader = reader.clone();
            let task = cx.spawn(async move |this, cx| {
                let image = async {
                    let bytes = reader.fetch(&pic).await.ok()?.image().bytes;
                    tokio::task::spawn_blocking(move || crate::media::decode(&bytes, side))
                        .await
                        .ok()?
                }
                .await;
                let _ = this.update(cx, |this, cx| {
                    this.previews.loading.remove(&id);
                    if let Some(img) = image {
                        this.previews.images.insert(id, Arc::new(img));
                    } else {
                        this.previews.failed.insert(id);
                    }
                    cx.notify();
                });
            });
            self.previews.loading.insert(id, task);
        }
    }
    pub(super) fn status(&self) -> SharedString {
        let n = self.found.len();
        let s = self.subject.as_deref();
        let mut text = match self.problem {
            Some(Error::Offline) => "Can’t connect · Check your connection".to_string(),
            Some(Error::Invalid) => "Try a shorter search".into(),
            Some(Error::Refused) => "Search access denied".into(),
            Some(_) => "Search interrupted · Try again".into(),
            None if self.looking && self.slow => format!("{n} found · Still looking"),
            None if self.looking && n == 0 => "Searching…".into(),
            None if self.looking => format!("{n} so far"),
            None if n == 0 && s.is_some_and(|s| !s.failures().is_empty()) => {
                "Sources unavailable · Try again".into()
            }
            None if n == 0 => "No results · Try fewer words".into(),
            None if n == 1 => "1 result".into(),
            None => format!("{n} results"),
        };
        if let Some(s) = s {
            if n > 0 && !s.failures().is_empty() {
                text.push_str(" · Incomplete ");
                text.push_str(
                    &s.failures()
                        .keys()
                        .map(|k| format!("{k:?}").to_lowercase())
                        .collect::<Vec<_>>()
                        .join(", "),
                );
            }
            if let Some(cost) = s.charge() {
                text.push_str(" · ");
                text.push_str(&cost);
            }
        }
        text.into()
    }
    pub(super) fn guidance(&self) -> SharedString {
        if self.found.is_empty() {
            return if self.looking {
                "Looking for pages, pictures and independent sources…"
            } else {
                "Change the words in the field to try again."
            }
            .into();
        }
        "Drag a result onto the canvas or pick three to compare. Press F6 to browse with the keyboard.".into()
    }
    fn toggle(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(i) = self.selection.iter().position(|v| *v == id) {
            self.selection.remove(i);
            self.expanded = false;
        } else if self.selection.len() < 3 {
            self.selection.push(id);
            self.expanded = self.selection.len() == 3;
        }
        cx.notify()
    }
    pub(super) fn interact(
        &self,
        el: Stateful<Div>,
        id: u64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = self.look;
        let title = self
            .found
            .iter()
            .find(|(f, _)| f.id == id)
            .map(|(f, _)| SharedString::from(title_of(&f.face).to_string()))
            .unwrap_or_default();
        el.tab_index(0)
            .when(self.cursor == Some(id), |el| el.shadow(look.focus_ring()))
            .focus_visible(move |s| s.shadow(look.focus_ring()))
            .when(self.selection.contains(&id), |el| {
                el.border_2().border_color(look.palette.accent)
            })
            .on_drag(
                DragResult {
                    id,
                    generation: self.generation,
                },
                move |_, _, _, cx| cx.new(|_| DragLabel(title.clone(), look)),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                if e.modifiers().shift {
                    this.toggle(id, cx)
                } else {
                    this.choose(id, false, cx)
                }
            }))
            .on_key_down(
                cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| this.navigate(id, e, w, cx)),
            )
    }
    pub(super) fn navigate(
        &mut self,
        id: u64,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
            return;
        }
        match key.key.as_str() {
            "enter" => self.choose(id, false, cx),
            "space" | "c" => self.toggle(id, cx),
            "k" => self.choose(id, true, cx),
            "escape" => {
                self.selection.clear();
                self.expanded = false;
                self.cursor = None;
                self.canvas.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            }
            "left" | "up" | "right" | "down" | "tab" => {
                let backwards = matches!(key.key.as_str(), "up" | "left")
                    || key.key == "tab" && key.modifiers.shift;
                let next = id.saturating_add_signed(if backwards { -1 } else { 1 });
                if let Some(rect) = self.slot_of(next) {
                    self.cursor = Some(next);
                    self.focus.focus(w, cx);
                    cx.emit(Reveal(rect));
                    cx.notify()
                } else if key.key == "tab" {
                    self.cursor = None;
                    self.canvas.read(cx).focus_handle(cx).focus(w, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
    pub(super) fn keyboard(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(rect) = self.slot_of(1) {
            self.cursor = Some(1);
            self.focus.focus(w, cx);
            cx.emit(Reveal(rect));
            cx.notify();
            cx.stop_propagation();
        }
    }
    pub(super) fn buttons(
        &self,
        id: u64,
        lit: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !lit {
            return None;
        }
        let selected = self.selection.contains(&id);
        let keep = !self.pulled.contains_key(&id);
        let label = if self
            .subject
            .as_ref()
            .and_then(|s| s.hits().get(id as usize - 1))
            .is_some_and(|h| {
                h.first.item.kind == zephium_search::Kind::Image
                    && h.first.item.keep == zephium_search::Keep::Session
            }) {
            "Keep link"
        } else {
            "Keep"
        };
        let weak = cx.weak_entity();
        let button =
            |key: &'static str, name: &'static str, act: fn(&mut Self, u64, &mut Context<Self>)| {
                let weak = weak.clone();
                zephium_ui::Button::new((key, id), name)
                    .kind(zephium_ui::ButtonKind::Secondary)
                    .size(zephium_ui::ButtonSize::Regular)
                    .on_click(move |_, cx| {
                        // The result under the button keeps its own click.
                        cx.stop_propagation();
                        let _ = weak.update(cx, |this, cx| act(this, id, cx));
                    })
            };
        Some(
            div()
                .absolute()
                .top(space::S6)
                .right(space::S6)
                .flex()
                .gap(space::S4)
                .when(keep, |el| {
                    el.child(button("keep", label, |this, id, cx| {
                        this.choose(id, true, cx)
                    }))
                })
                .when(selected || self.selection.len() < 3, |el| {
                    el.child(button(
                        "compare",
                        if selected { "Remove" } else { "Compare" },
                        |this, id, cx| this.toggle(id, cx),
                    ))
                }),
        )
    }
    pub(super) fn comparison(&self, view: Rect, cx: &mut Context<Self>) -> Option<AnyElement> {
        let subject = self.subject.as_ref()?;
        let count = self.selection.len();
        if count == 0 {
            return None;
        }
        let p = self.look.palette;
        let width = (view.size.x - 48.).clamp(240., 970.);
        let chosen = self
            .selection
            .iter()
            .filter_map(|&id| Some((id, &subject.hits().get(id as usize - 1)?.first.item)))
            .collect::<Vec<_>>();
        let mut panel = div()
            .absolute()
            .occlude()
            .bottom(px(18.))
            .left(px((view.size.x - width) / 2.))
            .w(px(width))
            .rounded(px(16.))
            .shadow(self.look.depth(Elevation::Popover))
            .bg(p.surface.overlay)
            .border_1()
            .border_color(p.separator)
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .text_color(p.text.primary)
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Compare · {count} of 3")),
                    )
                    .when(count >= 2, |el| {
                        el.child(
                            div()
                                .id("table-toggle")
                                .tab_index(0)
                                .role(gpui::Role::Button)
                                .text_color(p.link)
                                .cursor_pointer()
                                .child(if self.expanded {
                                    "Collapse"
                                } else {
                                    "Show comparison"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.expanded = !this.expanded;
                                    cx.notify()
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("table-clear")
                            .tab_index(0)
                            .role(gpui::Role::Button)
                            .cursor_pointer()
                            .child("Clear")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selection.clear();
                                this.expanded = false;
                                cx.notify()
                            })),
                    ),
            );
        let cell = || div().flex_1().min_w_0().line_clamp(2).text_ellipsis();
        let row = |name: SharedString| {
            div()
                .flex()
                .gap(px(12.))
                .border_t_1()
                .border_color(p.separator)
                .pt(px(8.))
                .when(self.expanded, |el| {
                    el.child(
                        div()
                            .w(px((width * 0.17).min(122.)))
                            .text_color(p.text.secondary)
                            .truncate()
                            .child(name),
                    )
                })
        };
        panel = panel.child(
            row("Source".into()).children(chosen.iter().map(|&(id, item)| {
                cell()
                    .id(("comparison", id))
                    .tab_index(0)
                    .role(gpui::Role::Link)
                    .cursor_pointer()
                    .text_color(p.link)
                    .child(item.title.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(id, false, cx)))
            })),
        );
        if self.expanded {
            let ids = chosen
                .iter()
                .map(|(_, i)| i.id.as_str())
                .collect::<Vec<_>>();
            let rows = subject.compare(&ids).ok()?;
            let body = div()
                .id("facts")
                .flex()
                .flex_col()
                .gap(px(8.))
                .max_h(px((view.size.y * 0.42).max(64.)))
                .overflow_y_scroll()
                .child(
                    row("From".into()).children(
                        chosen
                            .iter()
                            .map(|(_, i)| cell().child(i.site.name.clone())),
                    ),
                )
                .children(rows.into_iter().take(24).map(|r| {
                    row(r.name.to_string().into()).children(r.values.iter().map(|c| {
                        cell().child(
                            c.map(|v| super::super::connect::projection::value(v.fact))
                                .unwrap_or_else(|| "—".into()),
                        )
                    }))
                }))
                .child(row("Excerpt".into()).children(chosen.iter().map(|(_, i)| {
                    cell().child(
                        i.text
                            .as_deref()
                            .unwrap_or("—")
                            .chars()
                            .take(320)
                            .collect::<String>(),
                    )
                })));
            panel = panel.child(body);
        }
        Some(panel.into_any_element())
    }
}
