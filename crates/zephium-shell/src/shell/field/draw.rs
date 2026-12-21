//! The field as it is drawn: one line, and what it opens into.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, Anchor, AnyElement, AppContext as _, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use std::time::{Duration, Instant};
use zephium_ui::movement::Spring;
use zephium_ui::parts::field::{
    body_on, controls, controls_height, opened, tall, Field, Found, Hang, Rest, Writing,
};
use zephium_ui::parts::{
    coming, Body, Button, ButtonKind, ButtonSize, Chip, KeyHint, Lead, ListRow, Menu, MenuItem,
    Segment, Segmented, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::{card_sign, Pick, Row};
use crate::model::CardKind;
use crate::shell::search::Mode;
use crate::shell::{view, Place, Shell};

const HINT: &str = "Search, open or ask";
const PRIVATE_HINT: &str = "Search or open";

/// A change of size starts where the previous frame left the field.
pub(super) struct Extent {
    value: f32,
    spring: Spring,
}
impl Default for Extent {
    fn default() -> Self {
        Self {
            value: 0.,
            spring: Spring::at(0., motion::lead()),
        }
    }
}
impl Extent {
    fn step(&mut self, to: f32, now: Instant, time: Duration, instant: bool) -> bool {
        self.spring.aim(to, time, instant);
        let moving = self.spring.step(now);
        self.value = self.spring.value();
        moving
    }
}

/// What the field opens into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// Only its line.
    Line,
    /// The person's words and what they lead to.
    Words,
}

/// The field on screen: its outline with the canvas, what is in it, and the
/// part of the window it covers.
pub(in crate::shell) struct Drawn {
    pub outline: AnyElement,
    pub field: AnyElement,
    pub covers: Bounds<Pixels>,
}

impl Shell {
    /// A button of the field, as something to run on the shell.
    pub(in crate::shell) fn on_shell(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let shell = cx.weak_entity();
        move |window, cx| {
            let _ = shell.update(cx, |this, cx| act(this, window, cx));
        }
    }

    /// How far the field is open.
    pub(in crate::shell) fn field_part(&self) -> f32 {
        self.field.opening.value / f32::from(size::field_open())
    }

    /// Draws the field into the canvas at `well`, with `beside` left free on
    /// each side of it.
    pub(in crate::shell) fn render_field(
        &mut self,
        well: Bounds<Pixels>,
        beside: (Pixels, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Drawn {
        #[cfg(any(test, feature = "measure"))]
        crate::shell::bench::FIELD.with(|n| n.set(n.get() + 1));
        self.sync_field(window, cx);
        let reduce = self.reduce();
        let over_page = self.place != Place::Canvas;
        let opens = self.field.open;
        if opens {
            let profile = self.store.scope().0.profile;
            let settings = &self.store.state.settings;
            if self
                .field
                .shortcuts
                .as_ref()
                .is_none_or(|(owner, rev, _)| *owner != profile || *rev != settings.revision)
            {
                self.field.shortcuts =
                    Some((profile, settings.revision, settings.value.shortcuts()));
            }
            self.field.shows = Shows::Words;
        }
        let now = cx.background_executor().now();
        let duration = if opens {
            motion::lead()
        } else {
            motion::menu_close()
        };
        let starting = opens && self.field.opening.value == 0.;
        let mut moving = self.field.opening.step(
            f32::from(opens) * f32::from(size::field_open()),
            now,
            duration,
            reduce,
        );
        // The spring settles within a fraction of a point. Run it in
        // points so the final step cannot snap several rows into place.
        let open = self.field_part().clamp(0., 1.);
        if open == 0. && !opens {
            self.field.shows = Shows::Line;
            self.field.rows.clear();
        }

        let mut parts: Vec<AnyElement> = Vec::new();
        let height = match self.field.shows {
            Shows::Line => size::field_bar(),
            Shows::Words => self.words_parts(&mut parts, well, cx),
        };
        let high = f32::from(height);
        moving |= self
            .field
            .tall
            .step(high, now, motion::lead(), reduce || starting || open == 0.);
        let (over, gliding) = self.over_side(well.size.width, beside, now);
        moving |= gliding;
        if moving {
            window.request_animation_frame();
        }

        let hang = Hang {
            well,
            open,
            tall: px(self.field.tall.value),
            beside,
            over,
        };
        let typed = !self.field.text(cx).is_empty();
        let writing = Writing {
            input: self.field.input.clone(),
            typed,
            hint: self.hint().into(),
        };
        let (rest, end) = self.rest(over_page, cx);
        let extensions = self.extension_buttons(hang.bounds(), cx);
        let end = match (self.private_mark(cx).or(extensions), end) {
            (Some(mark), end) => Some(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(mark)
                    .children(end)
                    .into_any_element(),
            ),
            (None, end) => end,
        };
        let mut field = Field::new(hang, rest, writing)
            .children(parts)
            .on_open(self.on_shell(cx, |this, window, cx| this.press_field(window, cx)));
        if let Some(row) = self
            .field
            .rows
            .first()
            .filter(|row| matches!(row.pick, Pick::Site(_)))
        {
            field = field.site(row.lead.clone());
        }
        // What the closed line offers has no place beside words being typed.
        if let Some(end) = end.filter(|_| open == 0.) {
            field = field.end(end);
        }
        let light = self.page_coming(window, cx);
        let mut covers = hang.bounds();
        let quick = if open > 0.
            && !self.field.folded
            && let Some(Pick::Copy(answer)) = self.field.rows.first().map(|r| &r.pick)
        {
            let (card, h) = self.quick_card(answer, covers.size.width, cx);
            let at = covers.bottom() + space::s12();
            covers.size.height += space::s12() + h;
            Some(
                div()
                    .absolute()
                    .left(covers.left())
                    .top(at)
                    .w(covers.size.width)
                    .h(h)
                    .opacity(open)
                    .rounded(radius::card())
                    .bg(cx.look().tone.raised)
                    .child(card),
            )
        } else if open == 0.
            && !opens
            && let Some(reply) = self.reply_card(cx)
        {
            let at = covers.bottom() + space::s12();
            let high = self.reply_height();
            let width = size::field_closed().min(well.size.width - space::s16() * 2.);
            let left = (covers.center().x - width / 2.)
                .min(well.right() - width - space::s16())
                .max(well.left() + space::s16());
            covers = covers.union(&Bounds::new(
                gpui::point(left, at),
                gpui::size(width, high - space::s12()),
            ));
            Some(
                div()
                    .absolute()
                    .left(left)
                    .top(at)
                    .w(width)
                    .h(high - space::s12())
                    .child(reply),
            )
        } else {
            None
        };
        Drawn {
            outline: div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(body_on(
                    hang,
                    self.open_page_id().is_some() && self.top.value() > 0.99,
                ))
                .children(light.map(|(part, strong)| coming(hang, part, strong)))
                .into_any_element(),
            field: div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .track_focus(&self.field.within)
                .capture_key_down(cx.listener(Self::field_key))
                .child(field)
                .children(quick)
                .into_any_element(),
            covers,
        }
    }

    /// A press on the line at rest.
    fn press_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.place {
            Place::Canvas => self.new_field(window, cx),
            _ => self.edit_field(window, cx),
        }
    }

    /// What the line says while nobody types in it, and what it offers.
    fn rest(&mut self, over_page: bool, cx: &mut Context<Self>) -> (Rest, Option<AnyElement>) {
        if let Some(rest) = over_page.then(|| self.open_card_line()).flatten() {
            return (rest, self.page_end(cx));
        }
        let typed = self.field.text(cx);
        if typed.is_empty() {
            let rest = Rest {
                lead: Lead::Sign(Sign::Search),
                words: self.hint().into(),
                detail: None,
                aside: false,
                hint: true,
                keys: Some(self.shortcut("url.focus")),
            };
            return (rest, None);
        }
        let clear = Button::icon("field-clear", Sign::Close, "Clear")
            .size(ButtonSize::Small)
            .on_press(self.on_shell(cx, |this, window, cx| {
                this.field.close(window, cx);
                this.field.clear(window, cx);
                this.save_field(cx);
                cx.notify();
            }));
        let rest = Rest {
            lead: Lead::Sign(Sign::Search),
            words: typed.into(),
            detail: None,
            aside: false,
            hint: false,
            keys: None,
        };
        (rest, Some(clear.into_any_element()))
    }

    /// The open card's mark and address: the site, and the rest of it while
    /// the pointer is here.
    fn open_card_line(&self) -> Option<Rest> {
        let id = self.shown_card()?;
        let card = self.card(id)?;
        let info = self.page_state(id);
        let board = self.board.borrow();
        let site = board.faces.get(&id).and_then(|f| f.site.clone());
        let page = matches!(card.kind, CardKind::Page(_));
        let lead = board
            .icon(id, site.as_deref())
            .map_or(Lead::Sign(card_sign(&card.kind)), Lead::Picture);
        let address = info.filter(|_| page).and_then(|i| view::pretty_url(&i.url));
        let (words, detail) = match address {
            Some(address) => {
                let cut = address.find('/').unwrap_or(address.len());
                let (host, rest) = address.split_at(cut);
                let rest = Some(rest.to_owned()).filter(|rest| !rest.is_empty());
                (host.to_owned(), rest)
            }
            None => (card.title.clone(), None),
        };
        Some(Rest {
            lead,
            words: words.into(),
            detail: detail.map(SharedString::from),
            aside: page,
            hint: false,
            keys: None,
        })
    }

    fn hint(&self) -> &'static str {
        if self.store.link.private {
            PRIVATE_HINT
        } else {
            HINT
        }
    }

    /// The switch and what was found, and how high the field is over them.
    fn words_parts(
        &self,
        parts: &mut Vec<AnyElement>,
        well: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Pixels {
        let anew = self.field.target == super::Target::New;
        if self.field.folded || !anew && self.field.rows.is_empty() {
            return size::field_bar();
        }
        if let Some(Row {
            pick: Pick::Copy(_),
            ..
        }) = self.field.rows.first()
        {
            return size::field_bar();
        }
        let direct = self.field.rows.len() == 1
            && matches!(self.field.rows[0].pick, Pick::Go(_) | Pick::Site(_));
        let width = opened(well.size.width, self.tools_room());
        let stacked = width < size::menu_wide() + space::s32() + space::s16();
        let mut high = px(0.);
        // There is no agent to turn to, and nothing to record.
        if anew && !direct && !self.store.link.private {
            high += controls_height() * if stacked { 2. } else { 1. };
            if self.agent_first() && !self.field.attached.is_empty() {
                let n = self.field.attached.len();
                let summary = if n == 1 {
                    self.store
                        .state
                        .canvas
                        .row(self.field.attached[0].card)
                        .map(|c| c.title.as_str())
                        .filter(|title| !title.is_empty())
                        .unwrap_or("1 item")
                        .to_owned()
                } else {
                    format!("{n} items")
                };
                parts.push(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s8())
                        .h(size::control_l())
                        .px(space::s6())
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .step(text::small())
                                .text_color(cx.look().ink.secondary)
                                .child(format!("Attached · {summary}")),
                        )
                        .child(
                            Button::icon("detach", Sign::Close, "Remove attachments").on_press(
                                self.on_shell(cx, |s, w, cx| {
                                    s.field.attached.clear();
                                    s.field.focus(w, cx);
                                    cx.notify()
                                }),
                            ),
                        )
                        .into_any_element(),
                );
                high += size::control_l();
            }
        }
        if anew && !direct && self.search.read(cx).offline() {
            let look = cx.look();
            let note = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s8())
                .h(size::control_l())
                .px(space::s6())
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(Glyph::new(Sign::Offline).size(size::icon_s()))
                .child("The last search couldn’t connect. Check your connection.");
            parts.push(note.into_any_element());
            high += size::control_l();
        }
        // It never grows past the foot of the canvas.
        let room = well.size.height - tall(high) - space::s32();
        let fits = (room / ListRow::stacked_height()).floor().max(1.) as usize;
        let rows = self.field.rows.len().min(fits);
        parts.push(self.found(rows, cx).into_any_element());
        if anew && !direct && !self.store.link.private {
            parts.push(self.controls(width, stacked, cx).into_any_element());
        }
        tall(high + ListRow::stacked_height() * rows as f32)
    }

    /// Who answers, what a search looks for, what else the words can become,
    /// and sending them.
    fn controls(&self, width: Pixels, stacked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let asks = self.agent_first();
        let typed = !self.field.text(cx).trim().is_empty();
        let shell = cx.weak_entity();
        let who = Segmented::new(
            "ask-who",
            "Who answers",
            if width < size::find() + size::control_m() {
                vec![
                    Segment::icon("Search", Sign::Search),
                    Segment::icon("Agent", Sign::Agent),
                ]
            } else {
                vec![
                    Segment::new("Search").sign(Sign::Search),
                    Segment::new("Agent").sign(Sign::Agent),
                ]
            },
            usize::from(asks),
        )
        .on_change(move |choice, window, cx| {
            let _ = shell.update(cx, |this, cx| {
                this.field.suggestions = None;
                this.field.agent = Some(choice == 1);
                if choice == 0 {
                    this.field.attached.clear();
                }
                this.field.focus(window, cx);
                this.suggest(cx);
            });
        });
        let mut left = vec![who.into_any_element()];
        let menu = |id, sign, label: &'static str, menu| {
            self.opens(
                id,
                move |open, key| {
                    Button::icon(id, sign, label)
                        .on(open)
                        .on_press(move |w, cx| key(w, cx))
                },
                Body::Menu(menu),
            )
            .anchor(Anchor::TopRight)
            .into_any_element()
        };
        if asks {
            left.push(menu(
                "choose-model",
                Sign::Agent,
                "Choose model",
                self.field_models(cx),
            ));
            left.push(
                Button::icon("dictate", Sign::Speak, "Dictate")
                    .on(self.island.voice.is_some())
                    .on_press(self.on_shell(cx, |s, w, cx| {
                        s.field.focus(w, cx);
                        s.toggle_voice(w, cx)
                    }))
                    .into_any_element(),
            );
        } else if let Some((_, _, entries)) = &self.field.shortcuts {
            let items = entries
                .entries()
                .iter()
                .filter(|e| e.enabled)
                .enumerate()
                .filter_map(|(i, e)| {
                    let key = format!("!{}", e.keywords.first()?);
                    Some(
                        MenuItem::new(("shortcut", i), e.name.clone())
                            .keys(key.clone())
                            .on_press(self.on_shell(cx, move |s, w, cx| {
                                let words = format!("{key} {}", s.field.text(cx).trim());
                                s.field.focus(w, cx);
                                s.write_in_field(&words, w, cx)
                            })),
                    )
                })
                .collect::<Vec<_>>();
            if !items.is_empty() {
                left.push(menu(
                    "shortcuts",
                    Sign::Down,
                    "Search shortcuts",
                    Menu::new("field-shortcuts", size::menu_wide()).titled("Search with", items),
                ));
            }
        }
        let words = self.field.text(cx);
        if self.maps_enabled()
            && !asks
            && width >= size::field_open()
            && matches!(
                self.field.rows.first().map(|r| &r.pick),
                Some(Pick::Search { .. })
            )
            && (words.split_whitespace().count() > 1 || Mode::guess(&words).is_some())
            && !zephium_search::currency_query(&words)
        {
            left.extend(self.modes(cx));
        }
        let note = self.on_shell(cx, |this, window, cx| {
            let words = this.field.text(cx);
            this.pick(Pick::Note(words), window, cx);
        });
        let record = self.on_shell(cx, |this, window, cx| this.pick(Pick::Record, window, cx));
        let mut add = Menu::new("add-menu", size::menu_choices());
        if asks {
            let items = self.attachment_items(
                &self.field.attached,
                |s, id, w, cx| {
                    Self::toggle_attachment(id, &mut s.field.attached, &s.store.state.canvas);
                    s.field.focus(w, cx);
                },
                cx,
            );
            if !items.is_empty() {
                add = add.titled("Attach from this workspace", items);
            }
        }
        let add = add.group(vec![
            MenuItem::new("add-note", "A note")
                .sign(Sign::Note)
                .on_press(note),
            MenuItem::new("add-workflow", "A workflow")
                .sign(Sign::Record)
                .on_press(record),
        ]);
        let attached = asks && !self.field.attached.is_empty();
        let add = self
            .opens(
                "add-opens",
                move |open, key| {
                    Button::icon("add", Sign::Add, if asks { "Attach or add" } else { "Add" })
                        .on(open || attached)
                        .on_press(move |window, cx| key(window, cx))
                },
                Body::Menu(add),
            )
            .anchor(Anchor::TopRight);
        let send = Button::icon("send", Sign::Send, if asks { "Ask" } else { "Search" })
            .kind(ButtonKind::Main)
            .disabled(!typed)
            .on_press(self.on_shell(cx, |this, window, cx| this.accept_field(window, cx)));
        let mut right = vec![add.into_any_element(), send.into_any_element()];
        if stacked {
            let tools = left.split_off(1);
            right.splice(0..0, tools);
            div()
                .flex()
                .flex_none()
                .flex_col()
                .child(controls(left, vec![]))
                .child(controls(vec![], right))
        } else {
            controls(left, right)
        }
    }

    pub(in crate::shell) fn toggle_attachment(
        id: crate::model::CardId,
        attached: &mut Vec<crate::pages::runs::Selection>,
        canvas: &zephium_host::contract::CanvasView,
    ) {
        if let Some(i) = attached.iter().position(|a| a.card == id) {
            attached.remove(i);
        } else if let Some(&changed) = canvas.bindings.cards.get(&id) {
            attached.push(crate::pages::runs::Selection {
                card: id,
                changed,
                quote: None,
            });
        }
    }

    pub(in crate::shell) fn attachment_cards(&self) -> impl Iterator<Item = &crate::model::Card> {
        self.cards()
            .iter()
            .rev()
            .filter(|c| {
                matches!(
                    c.kind,
                    CardKind::Page(_) | CardKind::Note(_) | CardKind::Image(_) | CardKind::File(_)
                )
            })
            .filter(|c| !self.store.state.canvas.bindings.anonymous.contains(&c.id))
            .take(24)
            .map(AsRef::as_ref)
    }

    pub(in crate::shell) fn attachment_items(
        &self,
        attached: &[crate::pages::runs::Selection],
        toggle: fn(&mut Self, crate::model::CardId, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Vec<MenuItem> {
        self.attachment_cards()
            .enumerate()
            .map(|(i, c)| {
                let id = c.id;
                let title = if c.title.is_empty() {
                    "Untitled".to_string()
                } else {
                    c.title.clone()
                };
                let item = MenuItem::new(("attach-card", i), title).on_press(self.on_shell(
                    cx,
                    move |s, w, cx| {
                        toggle(s, id, w, cx);
                        cx.notify();
                    },
                ));
                if attached.iter().any(|a| a.card == id) {
                    item.ticked()
                } else {
                    item
                }
            })
            .collect()
    }

    /// What a search drawn on the canvas looks for, each one press away. None
    /// chosen looks for everything; the words may have chosen one already.
    fn modes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = self.field_mode(cx);
        let chip = |mode: Mode| {
            let on = mode == now;
            let to = if on { Mode::Everything } else { mode };
            Chip::new(mode.name(), mode.name())
                .on(on)
                .on_press(self.on_shell(cx, move |this, window, cx| {
                    this.field.mode = Some(to);
                    this.field.agent = Some(false);
                    this.field.focus(window, cx);
                    this.suggest(cx);
                }))
                .into_any_element()
        };
        Mode::OFFERED.into_iter().map(chip).collect()
    }

    /// What was found, under one slip that the keys slide and the pointer
    /// carries along.
    fn found(&self, many: usize, cx: &mut Context<Self>) -> Found {
        // Keep the keyboard target in view even with room for a single row.
        // Keep the page still when the pointer moves between visible rows.
        let first = self.field.highlight / many.max(1) * many;
        let chosen = self.field.highlight - first;
        let look = cx.look();
        let rows = self.field.rows.iter().skip(first).take(many).enumerate();
        let rows = rows.map(|(i, row)| {
            let icon = match &row.lead {
                Lead::Letter(site) => self.board.borrow().site_icon(site).map(Lead::Picture),
                _ => None,
            };
            let lead = div()
                .flex()
                .flex_none()
                .justify_center()
                .items_center()
                .size(size::control_s())
                .child(match icon.as_ref().unwrap_or(&row.lead) {
                    // A site's own picture is larger here than beside words.
                    Lead::Picture(picture) => img(picture.clone())
                        .size(size::icon_l())
                        .rounded(radius::mark())
                        .into_any_element(),
                    Lead::Letter(site) => div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(size::control_s())
                        .rounded(radius::mark())
                        .bg(look.fill.quiet)
                        .step(text::label())
                        .text_color(look.ink.secondary)
                        .child(
                            site.chars()
                                .next()
                                .unwrap_or_default()
                                .to_uppercase()
                                .to_string(),
                        )
                        .into_any_element(),
                    lead => lead.clone().draw(look.ink.secondary, &look),
                });
            let drag = match &row.pick {
                Pick::Go(url) | Pick::Note(url) | Pick::Search { words: url, .. } => {
                    Some(SharedString::from(url.clone()))
                }
                _ => None,
            };
            let name = row.name.clone();
            let lead = lead.id(("carry-result", i)).when_some(drag, |el, value| {
                el.on_drag(value, move |_, _, _, cx| {
                    cx.new(|_| zephium_ui::parts::sidebar::Ghost(name.clone()))
                })
            });
            let pick = row.pick.clone();
            let detail = match &row.tag {
                Some(tag) if row.detail != row.name && !row.detail.is_empty() => {
                    format!("{tag} · {}", row.detail).into()
                }
                Some(tag) => tag.clone(),
                None if row.detail == row.name => "".into(),
                None => row.detail.clone(),
            };
            ListRow::new(("found", first + i), self.row_name(row, cx))
                .stacked()
                .lead(lead)
                .detail(detail)
                .on_press(self.on_shell(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx)
                }))
                .when(i == chosen, |line| {
                    let hint =
                        if matches!(row.pick, Pick::Go(_) | Pick::Site(_) | Pick::Search { .. }) {
                            if cfg!(windows) {
                                "Alt Enter · Background"
                            } else {
                                "⌥↩ · Background"
                            }
                        } else if cfg!(windows) {
                            "Enter"
                        } else {
                            "↩"
                        };
                    line.end(KeyHint(hint.into()))
                })
        });
        let shell = cx.weak_entity();
        Found::new("found", rows.collect(), chosen, self.field.by_keys).on_over(
            move |row, _, cx| {
                let _ = shell.update(cx, |this, cx| {
                    this.field.highlight = first + row;
                    this.field.by_keys = false;
                    cx.notify();
                });
            },
        )
    }

    /// A search says what it looks for.
    fn row_name(&self, row: &Row, cx: &gpui::App) -> SharedString {
        let mode = self.field_mode(cx);
        match row.pick {
            Pick::Search { .. } if self.maps_enabled() && mode != Mode::Everything => {
                format!("Search {}", mode.name().to_lowercase()).into()
            }
            _ => row.name.clone(),
        }
    }
}
