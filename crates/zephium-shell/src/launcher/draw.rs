//! The launcher as it is drawn.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_find::{Found, What};
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::field::under::{Glance, Glances, Hit, Hits};
use zephium_ui::parts::launcher::{act, foot, sheet, Deed as Do, Figure, First, Line, Tile, Tiles};
use zephium_ui::parts::{Button, ButtonSize, Handler, Lead, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look};

use super::{At, Deed, Launcher};

const HINT: &str = "Search, open or ask";

fn sign_of(what: &What) -> Sign {
    match what {
        What::App(_) => Sign::Monitor,
        What::File(_) => Sign::File,
        What::Page(_) | What::Card(..) | What::Own(_) | What::Site(_) => Sign::Page,
        What::Workspace(_) => Sign::Canvas,
        What::Note(_) => Sign::Note,
        What::Task(_) | What::NewTask(_) => Sign::Task,
        What::Workflow(_) => Sign::Play,
        What::Command(_) => Sign::Keys,
        What::Search { .. } => Sign::Search,
        What::Answer(_) => Sign::Copy,
        What::Focus(_) => Sign::Clock,
    }
}

/// How the first thing goes on after the words: the rest of its name, or the
/// whole of it when it doesn't begin with them.
fn rest(typed: &str, name: &str) -> String {
    let mut own = typed.chars().flat_map(char::to_lowercase);
    let mut at = 0;
    for (i, c) in name.char_indices() {
        let Some(next) = own.next() else {
            return name[i..].to_owned();
        };
        if !c.to_lowercase().eq(std::iter::once(next)) {
            return format!(" – {name}");
        }
        at = i + c.len_utf8();
    }
    if own.next().is_some() {
        format!(" – {name}")
    } else {
        name[at..].to_owned()
    }
}

impl Launcher {
    fn press(
        &self,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Handler {
        let this = cx.weak_entity();
        Rc::new(move |_, cx| {
            let _ = this.update(cx, |this, cx| does(this, cx));
        })
    }

    /// Its own picture where it has one, `side` large.
    fn mark(&mut self, found: &Found, side: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let picture = match &found.what {
            What::App(_) | What::File(_) => self.icon(&found.what, cx),
            _ => None,
        };
        if let Some(picture) = picture {
            return img(picture).flex_none().size(side).into_any_element();
        }
        if let Some(url) = &found.url {
            // A site's icon has no room of its own around it, as an app's has.
            let side = side * 0.82;
            return match self.site_mark(url, cx) {
                Some(icon) => img(icon)
                    .flex_none()
                    .size(side)
                    .rounded(side * 0.22)
                    .into_any_element(),
                None => {
                    let site = crate::media::site(url).unwrap_or_else(|| found.name.clone());
                    initial(&site, side, &look).into_any_element()
                }
            };
        }
        if matches!(found.what, What::App(_)) {
            // It is read within a frame or two: hold its place, show nothing.
            return div().flex_none().size(side).into_any_element();
        }
        let large = side > size::launcher_mark();
        let sign = Glyph::new(sign_of(&found.what)).color(look.ink.secondary);
        if large {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .size(side * 0.9)
                .rounded(side * 0.22)
                .bg(look.fill.quiet)
                .child(sign.size(size::icon_l()))
                .into_any_element();
        }
        sign.size(size::icon_m()).into_any_element()
    }

    fn line(&mut self, cx: &mut Context<Self>) -> Line {
        let look = cx.look();
        let chosen = match self.at {
            At::Row(i) => self.row(i).cloned(),
            _ => None,
        };
        let named = chosen.filter(|f| {
            use What::{Answer, Focus, NewTask, Search};
            !matches!(f.what, Answer(_) | NewTask(_) | Focus(_) | Search { .. })
        });
        let mark = match &named {
            Some(found) => self.mark(found, size::launcher_mark(), cx),
            None => Glyph::new(Sign::Search)
                .size(size::icon_l())
                .color(look.ink.secondary)
                .into_any_element(),
        };
        let rest = match &named {
            // An address is typed, not its title.
            Some(f) if f.goes => rest(&self.typed, &f.detail),
            Some(f) => rest(&self.typed, &f.name),
            None => String::new(),
        };
        Line::new(self.input.clone(), mark)
            .words(self.typed.clone(), rest)
            .hint(HINT)
    }

    fn hit(&mut self, i: usize, found: &Found, typed: &str, cx: &mut Context<Self>) -> Hit {
        let look = cx.look();
        let chosen = self.at == At::Row(i);
        let own = if found.name.to_lowercase().starts_with(typed) {
            typed.len()
        } else {
            0
        };
        let quiet = |tag: SharedString| {
            div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .child(tag)
                .into_any_element()
        };
        let open = self.is_open(&found.what);
        let end = if chosen {
            Some(act(self.verb(&found.what).into(), cx).into_any_element())
        } else {
            match &found.what {
                // Its own icon says that it is an app.
                What::App(_) => open.then(|| quiet("Open".into())),
                // Its icon and where it lies say that it is a file.
                What::File(_) | What::Page(_) => None,
                _ => found.tag.clone().map(|tag| quiet(tag.into())),
            }
        };
        let pick = found.clone();
        let press = self.press(cx, move |this, cx| this.pick(pick.clone(), cx));
        Hit::new(("launcher-hit", i), found.name.clone())
            .typed(own)
            // A page without a title is called by its address.
            .detail(if found.detail == found.name {
                String::new()
            } else {
                found.detail.clone()
            })
            .lead(self.mark(found, size::control_s(), cx))
            .when_some(end, Hit::end)
            .on_press(move |w, cx| press(w, cx))
    }

    /// A page as it was seen last, when that is what the words lead to.
    fn first(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.first().filter(|f| f.leads)?.clone();
        let What::Card(_, card) = found.what else {
            return None;
        };
        let picture = self.around.picture(card, cx)?;
        let pick = found.clone();
        Some(
            First {
                picture,
                name: found.name.into(),
                about: found.tag.unwrap_or_default().into(),
                detail: found.detail.into(),
                act: self.verb(&pick.what).into(),
                chosen: self.at == At::Row(0),
                press: self.press(cx, move |this, cx| this.pick(pick.clone(), cx)),
            }
            .into_any_element(),
        )
    }

    fn figure(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.first()?;
        let What::Answer(quick) = &found.what else {
            return None;
        };
        let pick = found.clone();
        let from = quick.from.clone();
        Some(
            Figure {
                from: from.map(|(label, value)| (label.into(), value.into())),
                label: quick.label.clone().into(),
                value: quick.value.clone().into(),
                chosen: self.at == At::Row(0),
                press: self.press(cx, move |this, cx| this.pick(pick.clone(), cx)),
            }
            .into_any_element(),
        )
    }

    fn list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.typed.trim().to_lowercase();
        let top = self.figure(cx).or_else(|| self.first(cx));
        let skip = usize::from(top.is_some());
        let own = self.rows.clone();
        let mut hits = Vec::with_capacity(own.len());
        for (i, found) in own.iter().enumerate().skip(skip) {
            hits.push(self.hit(i, found, &typed, cx));
        }
        let more = self.phrases.clone();
        let mut phrases = Vec::with_capacity(more.len());
        for (i, found) in more.iter().enumerate() {
            phrases.push(self.hit(own.len() + i, found, &typed, cx));
        }
        let chosen = match self.at {
            At::Row(i) if i >= skip => i - skip,
            _ => usize::MAX,
        };
        let over = cx.weak_entity();
        let hits = Hits::new("launcher-hits", vec![hits, phrases], chosen, self.by_keys).on_over(
            move |i, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    this.at = At::Row(i + skip);
                    this.by_keys = false;
                    cx.notify();
                });
            },
        );
        let over = cx.weak_entity();
        let top = top.map(|top| {
            div()
                .id("launcher-first")
                .flex_none()
                .pb(space::s4())
                .on_mouse_move(move |_, _, cx| {
                    let _ = over.update(cx, |this, cx| {
                        if this.at != At::Row(0) {
                            this.at = At::Row(0);
                            this.by_keys = false;
                            cx.notify();
                        }
                    });
                })
                .child(top)
        });
        div()
            .id("launcher-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(space::s8())
            .pb(space::s8())
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(top)
            .child(hits)
            .into_any_element()
    }

    /// Keeps what the keys chose in sight.
    pub(super) fn scroll_to_chosen(&self) {
        let At::Row(at) = self.at else { return };
        let bounds = self.scroll.bounds();
        if bounds.size.height == Pixels::ZERO {
            return;
        }
        let whole = self.scroll.max_offset().y + bounds.size.height;
        let below = Hit::height() * (self.many() - at - 1) as f32 + space::s8();
        let below = if at < self.rows.len() && !self.phrases.is_empty() {
            below + space::s6()
        } else {
            below
        };
        let end = whole - below;
        let start = if at == 0 {
            Pixels::ZERO
        } else {
            end - Hit::height()
        };
        let offset = self.scroll.offset();
        let y = (-offset.y)
            .min(start)
            .max(end - bounds.size.height + space::s8());
        self.scroll
            .set_offset(gpui::point(offset.x, -y.max(Pixels::ZERO)));
    }

    fn question(&self, look: &Look, cx: &Context<Self>) -> Option<AnyElement> {
        let question = self.waits.first()?;
        let see = question.key.clone();
        let see = self.press(cx, move |this, cx| this.deed(Deed::See(see.clone()), cx));
        let lead = match &question.lead {
            Lead::By(_, who) => img(who.clone())
                .flex_none()
                .size(size::control_m())
                .into_any_element(),
            lead => lead.clone().draw(look.ink.secondary, look),
        };
        let answers = question
            .answers
            .iter()
            .enumerate()
            .map(|(i, (words, kind))| {
                let (key, name) = (question.key.clone(), words.clone());
                let press = self.press(cx, move |this, cx| {
                    this.deed(Deed::Answer(key.clone(), name.clone()), cx)
                });
                div()
                    .rounded_full()
                    .when(self.at == At::Answer(i), |el| {
                        el.child(zephium_ui::material::focus_ring(size::control_s(), look))
                    })
                    .child(
                        Button::new(("answer", i), words.clone())
                            .size(ButtonSize::Small)
                            .kind(*kind)
                            .on_press(move |w, cx| press(w, cx)),
                    )
            });
        let more = self.waits.len() - 1;
        let about = match more {
            0 => question.about.clone(),
            1 => "1 more waits for you".into(),
            n => format!("{n} more wait for you").into(),
        };
        Some(
            div()
                .id("launcher-question")
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s12())
                .px(space::s12())
                .py(space::s12())
                .rounded(radius::groove())
                .bg(look.fill.quiet)
                .child(lead)
                .child(
                    div()
                        .id("launcher-question-words")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .on_click(move |_, w, cx| see(w, cx))
                        .child(
                            div()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .one_line()
                                .child(question.asks.clone()),
                        )
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .lines(2)
                                .child(if question.means.is_empty() {
                                    about
                                } else {
                                    question.means.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s6())
                        .children(answers),
                )
                .into_any_element(),
        )
    }

    fn tiles(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tiles.is_empty() {
            return None;
        }
        let shown = self.tiles.clone();
        let tiles = shown
            .iter()
            .map(|found| Tile {
                name: found.name.clone().into(),
                mark: self.mark(found, size::launcher_app(), cx),
            })
            .collect();
        let (over, press) = (cx.weak_entity(), cx.weak_entity());
        let chosen = match self.at {
            At::Tile(i) => Some(i),
            _ => None,
        };
        Some(
            Tiles::new("launcher-tiles", tiles)
                .chosen(chosen)
                .on_over(move |i, _, cx| {
                    let _ = over.update(cx, |this, cx| {
                        this.at = At::Tile(i);
                        this.by_keys = false;
                        cx.notify();
                    });
                })
                .on_press(move |i, _, cx| {
                    let _ = press.update(cx, |this, cx| {
                        if let Some(found) = this.tiles.get(i).cloned() {
                            this.pick(found, cx);
                        }
                    });
                })
                .into_any_element(),
        )
    }

    fn places(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.places.is_empty() {
            return None;
        }
        let shown = self.places.clone();
        let places = shown
            .iter()
            .map(|found| Glance {
                name: found.name.clone().into(),
                picture: match found.what {
                    What::Card(_, card) => self.around.picture(card, cx),
                    _ => None,
                },
                mark: self.mark(found, size::favicon(), cx),
                large: self.mark(found, size::launcher_mark(), cx),
                ticked: false,
            })
            .collect();
        let (over, press) = (cx.weak_entity(), cx.weak_entity());
        let chosen = match self.at {
            At::Place(i) => Some(i),
            _ => None,
        };
        Some(
            Glances::new("launcher-places", "Where you were", places)
                .chosen(chosen)
                .on_over(move |at, _, cx| {
                    let Some(i) = at else { return };
                    let _ = over.update(cx, |this, cx| {
                        this.at = At::Place(i);
                        this.by_keys = false;
                        cx.notify();
                    });
                })
                .on_press(move |i, _, cx| {
                    let _ = press.update(cx, |this, cx| {
                        if let Some(found) = this.places.get(i).cloned() {
                            this.pick(found, cx);
                        }
                    });
                })
                .into_any_element(),
        )
    }

    /// What the person has to do today.
    fn dues(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.due.clone();
        let look = cx.look();
        let hits: Vec<_> = shown
            .iter()
            .take(self.dues_shown())
            .enumerate()
            .map(|(i, found)| {
                let pick = found.clone();
                let press = self.press(cx, move |this, cx| this.pick(pick.clone(), cx));
                let end = if self.at == At::Due(i) {
                    act("Open".into(), cx)
                } else {
                    div()
                        .step(text::small())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(found.detail.clone())
                };
                Hit::new(("launcher-due", i), found.name.clone())
                    .lead(self.mark(found, size::control_s(), cx))
                    .end(end)
                    .on_press(move |w, cx| press(w, cx))
            })
            .collect();
        if hits.is_empty() {
            return None;
        }
        let chosen = match self.at {
            At::Due(i) => i,
            _ => usize::MAX,
        };
        let over = cx.weak_entity();
        let hits = Hits::new("launcher-dues", vec![hits], chosen, self.by_keys).on_over(
            move |i, _, cx| {
                let _ = over.update(cx, |this, cx| {
                    this.at = At::Due(i);
                    this.by_keys = false;
                    cx.notify();
                });
            },
        );
        Some(hits.into_any_element())
    }

    fn empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let question = self.question(&look, cx);
        let (tiles, places, dues) = (self.tiles(cx), self.places(cx), self.dues(cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(space::s8())
            .gap(space::s12())
            .children(question)
            .children(tiles)
            .children(places)
            .children(dues)
            .into_any_element()
    }

    /// What can be done with any words, always in the same place. With none
    /// typed it says what the day is.
    fn deeds(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.typed.trim().is_empty() {
            let day = jiff::Zoned::now().strftime("%A, %-d %B").to_string();
            let due = match self.due.len() - self.dues_shown() {
                0 => None,
                1 => Some("1 more task due today".into()),
                n => Some(format!("{n} more tasks due today")),
            };
            let look = cx.look();
            let day = div()
                .px(space::s8())
                .text_color(look.ink.secondary)
                .child(day)
                .into_any_element();
            let due = due.map(|due| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .px(space::s8())
                    .child(Glyph::new(Sign::Task).size(size::icon_s()))
                    .child(due)
                    .into_any_element()
            });
            return foot(vec![day], due, cx).into_any_element();
        }
        let does = |deed: fn(String) -> Deed| {
            self.press(cx, move |this, cx| {
                this.deed(deed(this.typed.trim().to_owned()), cx)
            })
        };
        let key = |keys: &str, other: &str| -> SharedString {
            if cfg!(target_os = "macos") {
                keys.to_owned().into()
            } else {
                other.to_owned().into()
            }
        };
        let all = [
            Do {
                id: "do-search",
                name: "Search the web".into(),
                sign: Sign::Search,
                keys: key("⇧↩", "Shift ↩"),
                press: self.press(cx, |this, cx| this.search(cx)),
            },
            Do {
                id: "do-ask",
                name: "Ask".into(),
                sign: Sign::Agent,
                keys: key("⌘↩", "Ctrl ↩"),
                press: does(Deed::Ask),
            },
            Do {
                id: "do-note",
                name: "Note".into(),
                sign: Sign::Note,
                keys: key("⌘N", "Ctrl N"),
                press: does(Deed::Note),
            },
            Do {
                id: "do-task",
                name: "Task".into(),
                sign: Sign::Task,
                keys: key("⌘T", "Ctrl T"),
                press: does(Deed::Task),
            },
        ];
        // When Return searches, it needs no second way.
        let said = self.said.clone().map(|(kept, words)| {
            let look = cx.look();
            let sign = if kept { Sign::Tick } else { Sign::Warning };
            div()
                .flex()
                .items_center()
                .gap(space::s6())
                .px(space::s8())
                .text_color(look.ink.primary)
                .child(
                    Glyph::new(sign)
                        .size(size::icon_s())
                        .color(look.ink.primary),
                )
                .child(words)
                .into_any_element()
        });
        let searches = matches!(self.chosen().map(|f| &f.what), Some(What::Search { .. }));
        let left = all
            .into_iter()
            .skip(usize::from(searches))
            .map(IntoElement::into_any_element)
            .collect();
        foot(left, said, cx).into_any_element()
    }
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = self.line(cx);
        let body = if self.typed.trim().is_empty() {
            self.empty(cx)
        } else {
            self.list(cx)
        };
        sheet(cx)
            .id("launcher")
            .child(line)
            .child(body)
            .child(self.deeds(cx))
    }
}
