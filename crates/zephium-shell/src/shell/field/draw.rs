//! The field as it is drawn: one line, and what it opens into.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, Anchor, AnyElement, AppContext as _, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use zephium_ui::movement::Spring;
use zephium_ui::parts::field::{
    body, controls, controls_height, tall, Field, Found, Hang, Rest, Writing,
};
use zephium_ui::parts::{
    coming, Body, Button, ButtonKind, ButtonSize, Chip, KeyHint, Lead, ListRow, Menu, MenuItem,
    Opens, Segment, Segmented, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::{card_sign, Pick, Row};
use crate::model::CardKind;
use crate::shell::search::Mode;
use crate::shell::status::RunLine;
use crate::shell::{view, Place, Shell};

const HINT: &str = "Search, open or ask";
const PRIVATE_HINT: &str = "Search or open";

/// What the field opens into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// Only its line.
    Line,
    /// The person's words and what they lead to.
    Words,
    /// The run it speaks for.
    Run,
    /// The decision that run waits for.
    Stop,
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
        self.field.opening.part()
    }

    fn field_shows(&self, line: Option<&RunLine>) -> Shows {
        if self.field.open {
            Shows::Words
        } else if line.is_some_and(RunLine::decides) {
            Shows::Stop
        } else if self.field.run_open && line.is_some() {
            Shows::Run
        } else {
            Shows::Line
        }
    }

    /// Draws the field into the canvas at `well`, with `beside` left free on
    /// each side of it.
    pub(in crate::shell) fn render_field(
        &mut self,
        well: Bounds<Pixels>,
        beside: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Drawn {
        #[cfg(feature = "measure")]
        crate::shell::measure::FIELD.with(|n| n.set(n.get() + 1));
        self.sync_field(window, cx);
        let reduce = self.reduce();
        let over_page = self.place != Place::Canvas;
        // The run in this workspace speaks through the field.
        let line = if over_page { None } else { self.run_line() };
        let shows = self.field_shows(line.as_ref());
        let opens = shows != Shows::Line;
        if opens {
            self.field.shows = shows;
        }
        self.field.opening.turn(opens, reduce);
        let now = cx.background_executor().now();
        let mut moving = self.field.opening.step(now);
        let open = self.field.opening.part();
        if open == 0. && !opens {
            self.field.shows = Shows::Line;
            self.field.rows.clear();
        }

        let inner = size::field_open().min(well.size.width - space::s32() * 2.) - space::s12() * 2.;
        self.field.hosts_stop = false;
        let mut parts: Vec<AnyElement> = Vec::new();
        let height = match self.field.shows {
            Shows::Line => size::field_bar(),
            Shows::Words => self.words_parts(&mut parts, well, cx),
            Shows::Run => line.as_ref().map_or(size::field_bar(), |line| {
                parts.push(self.run_part(line, inner, cx));
                tall(px(self.field.panel.get()))
            }),
            Shows::Stop => match self.stop_panel(f32::from(inner), cx) {
                Some((panel, high)) => {
                    self.field.hosts_stop = true;
                    parts.push(panel);
                    tall(px(high))
                }
                None => size::field_bar(),
            },
        };
        let high = f32::from(height);
        if open == 0. {
            self.field.tall = Spring::at(high, motion::open());
        } else if self.field.tall.target() != high {
            self.field.tall.aim(high, motion::open(), reduce);
        }
        moving |= self.field.tall.step(now);
        let (over, gliding) = self.over_side(well.size.width, beside, now);
        moving |= gliding;
        if moving {
            window.request_animation_frame();
        }

        let hang = Hang {
            well,
            open,
            tall: px(self.field.tall.value()),
            beside,
            over,
        };
        let typed = !self.field.text(cx).is_empty();
        let writing = Writing {
            input: self.field.input.clone(),
            typed,
            hint: self.hint().into(),
        };
        let runs = matches!(self.field.shows, Shows::Run | Shows::Stop)
            || self.field.shows == Shows::Line && line.is_some();
        let (rest, end) = self.rest(line.as_ref().filter(|_| runs), over_page, cx);
        let end = match (self.private_mark(cx).filter(|_| !runs), end) {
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
        if runs {
            field = field.line_stays();
        }
        // What the closed line offers has no place beside words being typed.
        if let Some(end) = end.filter(|_| runs || open == 0.) {
            field = field.end(end);
        }
        let light = self.page_coming(window, cx);
        let covers = hang.bounds().extend(gpui::Edges {
            bottom: space::s24(),
            ..Default::default()
        });
        Drawn {
            outline: div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(body(hang))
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
                .into_any_element(),
            covers,
        }
    }

    /// A press on the line at rest.
    fn press_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let run = (self.place == Place::Canvas)
            .then(|| self.run_line())
            .flatten();
        match run {
            Some(line) if line.opens() => {
                self.field.run_open = !self.field.run_open;
                cx.notify();
            }
            Some(_) => {}
            None if self.place == Place::Canvas => self.new_field(window, cx),
            None => self.edit_field(window, cx),
        }
    }

    /// What the line says while nobody types in it, and what it offers.
    fn rest(
        &mut self,
        line: Option<&RunLine>,
        over_page: bool,
        cx: &mut Context<Self>,
    ) -> (Rest, Option<AnyElement>) {
        if let Some(line) = line {
            // The mark says how it stands; the line says why, in full.
            let (words, detail) = match line {
                RunLine::Failed { what, .. } if !what.is_empty() => (what.clone(), None),
                RunLine::NotSetUp { .. } => (line.step(), None),
                line => (line.word().into(), Some(line.step())),
            };
            let rest = Rest {
                lead: Lead::Run(line.mark()),
                words,
                detail,
                aside: false,
                hint: false,
                keys: None,
            };
            return (rest, Some(self.run_actions(line, cx)));
        }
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
        let mut high = px(0.);
        // There is no agent to turn to, and nothing to record.
        if anew && !self.store.link.private {
            parts.push(self.controls(cx).into_any_element());
            high += controls_height();
        }
        if anew && self.search.read(cx).offline() {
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
        let fits = (room / size::control_l()).floor().max(1.) as usize;
        let rows = self.field.rows.len().min(fits);
        parts.push(self.found(rows, cx).into_any_element());
        tall(high + size::control_l() * rows as f32)
    }

    /// Who answers, what a search looks for, what else the words can become,
    /// and sending them.
    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let asks = self.agent_first();
        let typed = !self.field.text(cx).trim().is_empty();
        let shell = cx.weak_entity();
        let who = Segmented::new(
            "ask-who",
            "Who answers",
            vec![
                Segment::new("Search").sign(Sign::Search),
                Segment::new("Agent").sign(Sign::Agent),
            ],
            usize::from(asks),
        )
        .on_change(move |choice, window, cx| {
            let _ = shell.update(cx, |this, cx| {
                this.field.suggestions = None;
                this.field.agent = Some(choice == 1);
                this.field.focus(window, cx);
                this.suggest(cx);
            });
        });
        let mut left = vec![who.into_any_element()];
        if self.maps_enabled() && !asks {
            left.extend(self.modes(cx));
        }
        let note = self.on_shell(cx, |this, window, cx| {
            let words = this.field.text(cx);
            this.pick(Pick::Note(words), window, cx);
        });
        let record = self.on_shell(cx, |this, window, cx| this.pick(Pick::Record, window, cx));
        let add = Menu::new("add-menu", size::menu_choices()).group(vec![
            MenuItem::new("add-note", "A note")
                .sign(Sign::Note)
                .on_press(note),
            MenuItem::new("add-workflow", "A workflow")
                .sign(Sign::Record)
                .on_press(record),
        ]);
        let add = Opens::new(
            "add-opens",
            |open, key| {
                Button::icon("add", Sign::Add, "Add")
                    .on(open)
                    .on_press(move |window, cx| key(window, cx))
            },
            Body::Menu(add),
        )
        .anchor(Anchor::TopRight);
        let send = Button::icon("send", Sign::Send, if asks { "Ask" } else { "Search" })
            .kind(ButtonKind::Main)
            .disabled(!typed)
            .on_press(self.on_shell(cx, |this, window, cx| this.accept_field(window, cx)));
        controls(left, vec![add.into_any_element(), send.into_any_element()])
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
            let lead = div()
                .flex()
                .flex_none()
                .justify_center()
                .w(size::control_s())
                .child(match &row.lead {
                    // A site's own picture is larger here than beside words.
                    Lead::Picture(picture) => img(picture.clone())
                        .size(size::icon_l())
                        .rounded(radius::mark())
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
            ListRow::new(("found", first + i), self.row_name(row, cx))
                .lead(lead)
                .detail(if row.detail == row.name {
                    "".into()
                } else {
                    row.detail.clone()
                })
                .on_press(self.on_shell(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx)
                }))
                .when_some(row.tag.clone(), |el, tag| {
                    el.end(
                        div()
                            .flex_none()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(tag),
                    )
                })
                .when(i == chosen, |row| row.end(KeyHint("↩".into())))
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
