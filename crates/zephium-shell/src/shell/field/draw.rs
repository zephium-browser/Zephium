//! The field as it is drawn: one line, what it opens into, and what the words
//! lead to, all on one sheet.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, AppContext as _, Bounds, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::movement::{self, Opening};
use zephium_ui::parts::field::models::Models;
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::field::under::{pad, under, Glances, Hit, Hits};
use zephium_ui::parts::field::{
    body, controls, controls_height, Field, Hang, Rest, Under, Writing,
};
use zephium_ui::parts::{
    coming, Button, ButtonKind, ButtonSize, KeyHint, Lead, Segment, Segmented, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::{card_sign, Pick, Row, Target};
use crate::model::CardKind;
use crate::shell::island::Voice;
use crate::shell::search::Mode;
use crate::shell::{view, Place, Shell};

const HINT: &str = "Search, open or ask";
const PRIVATE_HINT: &str = "Search or open";
const ASK_HINT: &str = "Ask or hand over anything";
const GOES_ON: &str = "Your search goes on once you answer";

/// The most rows it shows at once.
const ROWS: usize = 9;

/// What lies under the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    Nothing,
    /// One answer, worked out here.
    Answer,
    /// What the words lead to, and places to go back to or ask about.
    Found,
    Models,
}

/// The field on screen: its outline with the canvas, what is in it, and the
/// part of the window it covers.
pub(in crate::shell) struct Drawn {
    pub outline: AnyElement,
    pub field: AnyElement,
    pub covers: Bounds<Pixels>,
}

/// What is under the line on its way: how much of it is seen, and how high
/// the sheet is for it.
struct Below {
    content: AnyElement,
    shown: f32,
    high: Pixels,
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

    /// What is under the line now.
    fn shows(&self, cx: &gpui::App) -> Shows {
        if !self.field.open || self.field.folded {
            Shows::Nothing
        } else if self.field.models.open {
            Shows::Models
        } else if matches!(
            self.field.rows.first().map(|r| &r.pick),
            Some(Pick::Copy(_))
        ) {
            Shows::Answer
        } else if self.field.rows.is_empty() && !self.glancing(cx) {
            Shows::Nothing
        } else {
            Shows::Found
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
        #[cfg(any(test, feature = "measure"))]
        crate::shell::bench::FIELD.with(|n| n.set(n.get() + 1));
        self.keep_keys(window, cx);
        self.sync_field(window, cx);
        let reduce = self.reduce();
        let over_page = self.place != Place::Canvas;
        let opens = self.field.open;
        let now = cx.background_executor().now();
        self.field.opening.turn(opens, reduce);
        let mut moving = self.field.opening.step(now);
        let open = self.field.opening.part();
        if open == 0. && !opens && !self.field.rows.is_empty() {
            self.field.rows.clear();
            self.field.anew();
        }

        // The line alone, or the line and the one row that says who is asked.
        let whole = opens || open > 0.;
        let row = self.field.target == Target::New;
        let tall = size::field_bar() + controls_height() * f32::from(row);
        self.field
            .tall
            .aim(f32::from(tall), motion::open(), reduce || open == 0.);
        moving |= self.field.tall.step(now);
        let (over, gliding) = self.over_side(well.size.width, beside, now);
        moving |= gliding;

        let hang = Hang {
            well: self.seen(),
            whole: well,
            open,
            tall: gpui::px(self.field.tall.value()),
            below: gpui::px(0.),
            beside,
            corners: self.cut_corners(),
            over,
        };
        let mut parts: Vec<AnyElement> = Vec::new();
        if whole && row {
            let wide = Hang { open: 1., ..hang }.bounds().size.width;
            parts.push(self.controls(wide, cx).into_any_element());
        }
        let typed = !self.field.text(cx).is_empty();
        let writing = Writing {
            input: self.field.input.clone(),
            typed,
            hint: self.hint(),
        };
        let (rest, end) = self.rest(over_page, cx);
        let extensions = self.extension_buttons(hang.bounds(), cx);
        let end = match (extensions, end) {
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
            .closing(!opens && open > 0.)
            .children(parts)
            .on_open(self.on_shell(cx, |this, window, cx| this.press_field(window, cx)));
        if whole {
            field = field.lead(self.writing_lead(cx));
            if let Some((mark, token, _)) = self.site_token(cx) {
                field = field.lead(mark).token(token);
            }
            if let Some((mark, token)) = self.against_token(cx) {
                field = field.lead(mark).token(token);
            }
        }
        // What the closed line offers has no place beside words being typed.
        if let Some(end) = end.filter(|_| open == 0.) {
            field = field.end(end);
        }

        // What is under it has its width from its first frame, so nothing in
        // it is laid out anew while the field grows.
        let settled = Hang {
            open: 1.,
            tall,
            ..hang
        };
        let (below, below_moves) = self.under_line(settled, open, now, cx);
        moving |= below_moves;
        let hang = Hang {
            below: below.as_ref().map_or(gpui::px(0.), |b| b.high * b.shown),
            ..hang
        };
        let under = below.map(|b| {
            let sheet = under(&hang, &settled, b.shown, b.content, window, cx);
            movement::pointer_when(self.field.under.heads_open(), sheet)
        });
        if moving {
            window.request_animation_frame();
        }
        let light = self.page_coming(window, cx);
        let mut covers = hang.bounds();
        if !opens {
            covers.size.height = size::field_bar();
        }
        let on = self.lies_on(hang.sheet(), window, cx);
        #[cfg(feature = "measure")]
        super::super::measure::field(covers, cx);
        Drawn {
            outline: div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(body(hang, on))
                .children(light.map(|(part, strong)| coming(hang, part, strong)))
                .into_any_element(),
            field: div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .track_focus(&self.field.within)
                .capture_key_down(cx.listener(Self::field_key))
                .children(under)
                .child(field)
                .into_any_element(),
            covers,
        }
    }

    /// Whether a live page lies under the field, and what covers it.
    #[cfg(target_os = "macos")]
    fn lies_on(
        &mut self,
        at: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Under {
        // A card carried along under it is there before the next frame.
        let near = if self.place == Place::Canvas {
            space::s24()
        } else {
            gpui::px(0.)
        };
        if !self.pages.borrow().lies_under(at.dilate(near)) {
            return Under::Own;
        }
        Under::Page(self.veil(window, cx))
    }

    /// The window's own material over the page.
    #[cfg(target_os = "macos")]
    fn veil(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use zephium_page_surface::{Round, Veil};
        use zephium_ui::tokens::radius;
        if cx.look().sidebar_cover != 0. {
            return None;
        }
        let radius = f32::from(radius::window()).into();
        let veil = self
            .field
            .veil
            .get_or_insert_with(|| Veil::new(radius, Round::Foot, window, cx));
        let dark = cx.look().is_dark();
        veil.as_ref().map(|veil| veil.element(dark))
    }

    #[cfg(windows)]
    fn lies_on(
        &mut self,
        at: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Under {
        // The base and native pages are separate visuals. An opening in just
        // the base would show the document instead of the window's acrylic.
        let caption = self.cut_corners().1.map(|left| {
            Bounds::from_corners(
                gpui::point(left, size::rim()),
                gpui::point(
                    window.viewport_size().width,
                    size::rim() + size::field_bar(),
                ),
            )
        });
        let near = if self.place == Place::Canvas {
            space::s24()
        } else {
            Pixels::ZERO
        };
        let under = |bounds: Bounds<Pixels>| self.pages.borrow().lies_under(bounds.dilate(near));
        let needed = under(at) || caption.is_some_and(under);
        if !needed || cx.look().sidebar_cover != 0. {
            if let Some(frame) = &self.field.frame
                && frame.hide().is_err()
            {
                self.field.frame = None;
            }
            return Under::Own;
        }
        if self.field.frame.is_none() {
            self.field.frame = zephium_page_surface::MaterialCard::new(window, cx).ok();
        }
        if let Some(frame) = &self.field.frame
            && frame
                .cut_frame(window, at, caption, radius::window())
                .is_ok()
        {
            return Under::Own;
        }
        self.field.frame = None;
        Under::Page(None)
    }

    /// The mark before the words: a site they name, else what is done with
    /// them.
    fn writing_lead(&self, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let sign = |sign: Sign| {
            Lead::Sign(sign)
                .draw(look.ink.secondary, &look)
                .into_any_element()
        };
        if self.agent_first() {
            return sign(Sign::Agent);
        }
        match self.field.rows.first() {
            Some(Row {
                pick: Pick::Site(_) | Pick::Go(_) | Pick::App(_),
                lead,
                ..
            }) if !self.field.text(cx).trim().is_empty() => self
                .own_lead(lead)
                .draw(look.ink.secondary, &look)
                .into_any_element(),
            _ => sign(Sign::Search),
        }
    }

    /// What is under the line of the field at rest in `hang`, and whether it
    /// moves.
    fn under_line(
        &mut self,
        hang: Hang,
        open: f32,
        now: std::time::Instant,
        cx: &mut Context<Self>,
    ) -> (Option<Below>, bool) {
        let reduce = self.reduce();
        let shows = self.shows(cx);
        let came = self.field.under.part() > 0.;
        self.field.under.turn(shows != Shows::Nothing, reduce);
        if shows != Shows::Nothing && shows != self.field.shows {
            // Something else comes into the same place.
            self.field.came = Opening::new(motion::fold(), motion::fold());
            if !came {
                self.field.came = self.field.came.opened();
            }
            self.field.shows = shows;
        }
        self.field.came.turn(true, reduce);
        let mut moving = self.field.under.step(now);
        moving |= self.field.came.step(now);
        let shown = self.field.under.part().min(movement::between(
            open,
            motion::under_from(),
            motion::under_by(),
        ));
        if shows == Shows::Nothing && self.field.under.part() == 0. {
            self.field.shows = Shows::Nothing;
        }
        if self.field.shows == Shows::Nothing {
            return (None, moving);
        }
        let place = hang.bounds();
        let room = hang.well.bottom() - place.bottom() - space::s32();
        let (content, high) = self.under_parts(self.field.shows, place.size.width, room, cx);
        // On its way out it keeps the size it had.
        if shows != Shows::Nothing {
            self.field
                .under_tall
                .aim(f32::from(high), motion::lead(), reduce || !came);
            moving |= self.field.under_tall.step(now);
        }
        // It has its whole height at once and comes into sight as the sheet
        // grows.
        let whole = gpui::px(self.field.under_tall.target());
        let high = gpui::px(self.field.under_tall.value());
        let content = div()
            .w_full()
            .h(whole)
            .opacity(self.field.came.part())
            .child(content);
        let content = content.into_any_element();
        let below = Below {
            content,
            shown,
            high,
        };
        (Some(below), moving)
    }

    fn under_parts(
        &self,
        shows: Shows,
        wide: Pixels,
        room: Pixels,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Pixels) {
        let around = pad() * 2.;
        let look = cx.look();
        if shows == Shows::Models {
            let high = if self.without_models(cx).is_some() {
                Models::height_without()
            } else {
                Models::height()
            };
            return (self.models_card(cx), high.min(room));
        }
        if let Some(Row {
            pick: Pick::Copy(answer),
            ..
        }) = self.field.rows.first()
        {
            let (card, high) = self.quick_card(answer, wide, cx);
            let card = div().p(pad()).child(card);
            return (card.into_any_element(), high + around);
        }
        let mut high = around;
        let mut parts: Vec<AnyElement> = Vec::new();
        if self.field.target == Target::New && !self.agent_first() && self.search.read(cx).offline()
        {
            let note = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s8())
                .h(size::control_l())
                .px(space::s8())
                .step(text::small())
                .text_color(look.ink.secondary)
                .child(Glyph::new(Sign::Offline).size(size::icon_s()))
                .child("The last search couldn’t connect. Check your connection.");
            parts.push(note.into_any_element());
            high += size::control_l();
        }
        if self.glancing(cx) && high + Glances::height() <= room {
            parts.push(self.glance_strip(cx));
            high += Glances::height();
            if !self.field.rows.is_empty() {
                parts.push(div().flex_none().h(space::s4()).into_any_element());
                high += space::s4();
            }
        }
        // It never grows past the foot of the canvas.
        let fits = ((room - high - space::s6()) / Hit::height())
            .floor()
            .max(1.) as usize;
        if !self.field.rows.is_empty() {
            let (found, rows) = self.found(fits.min(ROWS), cx);
            parts.push(found.into_any_element());
            high += rows;
        }
        let card = div().flex().flex_col().size_full().p(pad()).children(parts);
        (card.into_any_element(), high)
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
                words: self.hint(),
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
        let lead = if self.is_pdf(id) {
            Lead::Sign(Sign::Pdf)
        } else {
            lead
        };
        let address = info
            .filter(|_| page && !self.local_pdf(id))
            .and_then(|i| view::pretty_url(&i.url));
        let own = info
            .filter(|_| page)
            .and_then(|i| zephium_core::navigation::extension_page(&i.url));
        // The engine wanted something first, and this is why its page is here.
        let waits = self.waits_on(id) && info.is_some_and(|i| self.asks_first(&i.url));
        let (words, detail) = match address {
            _ if own.is_some() => (board.site_words(&own.unwrap_or_default()).to_string(), None),
            Some(address) => {
                let cut = address.find('/').unwrap_or(address.len());
                let (host, rest) = address.split_at(cut);
                let rest = Some(rest.to_owned()).filter(|rest| !rest.is_empty());
                (host.to_owned(), rest)
            }
            None => (card.title.clone(), None),
        };
        let goes_on = waits.then(|| GOES_ON.to_owned());
        Some(Rest {
            lead,
            words: words.into(),
            detail: goes_on.or(detail).map(SharedString::from),
            aside: page && !waits,
            hint: false,
            keys: None,
        })
    }

    /// What the line says while nothing is typed.
    fn hint(&self) -> SharedString {
        let writes = self.field.open || self.field_part() > 0.;
        if let Some(site) = self.field_site().filter(|_| writes) {
            format!("Search {}", site.name).into()
        } else if writes && self.field.against.is_some() {
            "what else?".into()
        } else if writes && self.agent_first() {
            ASK_HINT.into()
        } else if self.store.link.private {
            PRIVATE_HINT.into()
        } else {
            HINT.into()
        }
    }

    /// Who is asked on the left; on the right where a search goes, or who
    /// answers and by what means; and sending the words.
    fn controls(&self, wide: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let asks = self.agent_first();
        let typed = !self.field.text(cx).trim().is_empty();
        let mut left = Vec::new();
        // In a private window there is no agent to turn to.
        if !self.store.link.private {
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
                let _ = shell.update(cx, |this, cx| this.turn_agent(choice == 1, window, cx));
            });
            left.push(who.into_any_element());
        }
        let mut right = Vec::new();
        if asks {
            right.extend(self.attached_marks(cx));
            right.push(self.model_button(cx));
            let hears = matches!(
                self.island.voice,
                Some(Voice::Listening(_) | Voice::Finishing)
            );
            right.push(
                Button::icon(
                    "dictate",
                    Sign::Speak,
                    if hears { "Stop dictating" } else { "Dictate" },
                )
                .on(hears)
                .on_press(self.on_shell(cx, |this, window, cx| {
                    this.field.focus(window, cx);
                    this.toggle_voice(window, cx);
                }))
                .into_any_element(),
            );
        } else {
            // As many as there is room for beside the switch and the arrow.
            let taken = size::menu_wide() + size::control_m() * 2.;
            let many = ((wide - taken) / size::control_m()).floor().max(0.) as usize;
            right.push(self.site_strip(many, cx));
        }
        let send = Button::icon("send", Sign::Send, if asks { "Ask" } else { "Search" })
            .kind(ButtonKind::Main)
            .disabled(!typed)
            .on_press(self.on_shell(cx, |this, window, cx| this.accept_field(window, cx)));
        right.push(send.into_any_element());
        controls(left, right)
    }

    /// A site's own picture where there is one.
    fn own_lead(&self, lead: &Lead) -> Lead {
        match lead {
            Lead::Letter(site) => self
                .board
                .borrow()
                .site_icon(site)
                .map_or_else(|| lead.clone(), Lead::Picture),
            lead => lead.clone(),
        }
    }

    /// What was found, and how high it is: at most `many` rows of it.
    fn found(&self, many: usize, cx: &mut Context<Self>) -> (Hits, Pixels) {
        // Keep the keyboard target in view even with room for a single row.
        // Keep the page still when the pointer moves between visible rows.
        let first = self.field.highlight / many.max(1) * many;
        let nothing = self.field.glance.is_some() && self.glancing(cx);
        let chosen = if nothing {
            usize::MAX
        } else {
            self.field.highlight - first
        };
        let look = cx.look();
        let words = self.field.text(cx).trim().to_lowercase();
        let mut groups: Vec<Vec<Hit>> = vec![Vec::new(), Vec::new()];
        for (i, row) in self.field.rows.iter().skip(first).take(many).enumerate() {
            let lead = div()
                .flex()
                .flex_none()
                .justify_center()
                .items_center()
                .size(size::control_s())
                .child(match self.own_lead(&row.lead) {
                    Lead::Picture(picture) => img(picture)
                        .size(size::icon_l())
                        .rounded(radius::mark())
                        .into_any_element(),
                    Lead::Letter(site) => initial(&site, size::icon_l(), &look).into_any_element(),
                    lead => lead.draw(look.ink.secondary, &look),
                });
            let drag = match &row.pick {
                Pick::Go(url) | Pick::Note(url) | Pick::Search { words: url, .. } => {
                    Some(SharedString::from(url.clone()))
                }
                _ => None,
            };
            let name = self.row_name(row, cx);
            let carried = name.clone();
            let lead = lead.id(("carry-result", i)).when_some(drag, |el, value| {
                el.on_drag(value, move |_, _, _, cx| {
                    cx.new(|_| zephium_ui::parts::sidebar::Ghost(carried.clone()))
                })
            });
            let typed = if !words.is_empty() && name.to_lowercase().starts_with(&words) {
                words.len()
            } else {
                0
            };
            let detail = if row.detail == name {
                SharedString::default()
            } else {
                row.detail.clone()
            };
            let pick = row.pick.clone();
            let end = if self.goes_by_tab(row, &words) {
                Some(KeyHint("Tab".into()).into_any_element())
            } else if i == chosen {
                Some(KeyHint("↩".into()).into_any_element())
            } else {
                row.tag.clone().map(|tag| {
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(tag)
                        .into_any_element()
                })
            };
            let hit = Hit::new(("found", first + i), name)
                .typed(typed)
                .detail(detail)
                .lead(lead)
                .when_some(end, Hit::end)
                .on_press(self.on_shell(cx, move |this, window, cx| {
                    this.pick(pick.clone(), window, cx)
                }));
            let last = matches!(row.pick, Pick::Note(_) | Pick::Engine(_));
            groups[usize::from(last)].push(hit);
        }
        let high = Hits::height(&[groups[0].len(), groups[1].len()]);
        let shell = cx.weak_entity();
        let hits =
            Hits::new("found", groups, chosen, self.field.by_keys).on_over(move |row, _, cx| {
                let _ = shell.update(cx, |this, cx| {
                    this.field.highlight = first + row;
                    this.field.glance = None;
                    this.field.by_keys = false;
                    cx.notify();
                });
            });
        (hits, high)
    }

    /// The row is a site whose name is typed: Tab searches in it.
    fn goes_by_tab(&self, row: &Row, words: &str) -> bool {
        matches!(row.pick, Pick::Go(_) | Pick::Site(_) | Pick::App(_))
            && self
                .site_named(words)
                .and_then(|id| {
                    let all = self.store.state.settings.value.shortcuts();
                    let site = all.entries().iter().find(|s| s.id == id)?;
                    Some(site.name == row.name.as_ref())
                })
                .unwrap_or_default()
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
