//! The field as it is drawn: the line, the piece that comes out beneath it,
//! and the card with what the words lead to.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, AppContext as _, Bounds, Context, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_ui::movement::{self, Opening};
use zephium_ui::parts::field::piece::{note, Piece, Return};
use zephium_ui::parts::field::sites::initial;
use zephium_ui::parts::field::under::{pad, place, under, Glances, Hit, Hits};
use zephium_ui::parts::field::{body, Field, Hang, Rest, Under, Words, Writing};
use zephium_ui::parts::inline::{IndentInline, MoveDown, MoveUp};
use zephium_ui::parts::{
    coming, Button, ButtonKind, ButtonSize, KeyHint, Lead, Name, Segment, Segmented, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook as _};

use super::room::{beside_who, Line};
use super::{card_sign, Pick, Row, Target};
use crate::model::CardKind;
use crate::shell::actions::TurnField;
use crate::shell::capsule::Voice;
use crate::shell::page::Kept;
use crate::shell::search::Mode;
use crate::shell::{creature, view, Place, Shell};

pub(super) const HINT: &str = "Search, open or ask";
/// Where nobody is asked here: in a private window, and beside the open chat.
pub(super) const OPEN_HINT: &str = "Search or open";
pub(super) const ASK_HINT: &str = "Ask or hand over anything";
const OFFLINE: &str = "The last search couldn’t connect. Check your connection.";
const GOES_ON: &str = "Your search goes on once you answer";

/// The most rows it shows at once.
const ROWS: usize = 9;

/// The two one can turn to.
const WHO: [&str; 2] = ["Search", "Agent"];

/// How wide the two are, with the air around them on their piece.
fn who_wide(cx: &gpui::App) -> Pixels {
    let words = WHO.map(|name| Name::seen(&name.into(), text::label(), Pixels::MAX, cx).1);
    let around = size::field_piece().1 - size::control_m();
    (words[0] + words[1] + size::segment_pad().1 * 4. + around).ceil()
}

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
    /// Where its line lies once it is closed.
    pub closed: Bounds<Pixels>,
    /// The card under it, and how far that has come.
    pub card: Option<(Bounds<Pixels>, f32)>,
}

/// The card under the field on its way: how much of it is seen, and where it
/// lies.
struct Below {
    content: AnyElement,
    shown: f32,
    at: Bounds<Pixels>,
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
        } else if self.field.models.open && !self.field.models.beside {
            Shows::Models
        } else if matches!(
            self.field.rows.first().map(|r| &r.pick),
            Some(Pick::Copy(_))
        ) {
            Shows::Answer
        } else if self.agent_first()
            && matches!(self.field.rows.as_slice(), [row] if matches!(row.pick, Pick::Agent(_)))
        {
            // The line says it already, and the key beside it asks.
            Shows::Nothing
        } else if self.field.rows.is_empty() && !self.glancing(cx) && self.to_know(cx).is_none() {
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

        let whole = opens || open > 0.;
        let (over, gliding) = self.over_side(well.size.width, beside, now);
        moving |= gliding;
        let grown = match opens && self.agent_first() {
            true => f32::from(self.field.grown.get()),
            false => 0.,
        };
        self.field.tall.aim(grown, motion::lead(), reduce);
        moving |= self.field.tall.step(now);
        // The two one can turn to stand under it from the start, but not over
        // a page, nor over work that is open in full.
        let covered = over_page || self.whole_talk(well.size.width, cx).is_some();
        let offers = !covered && !self.store.link.private;
        let invites = offers && self.field_invites(cx);
        // Where it is seen first it is already there, or not.
        let out = self.field.out.get_or_insert_with(|| {
            let mut out = Opening::field();
            out.jump(invites);
            out
        });
        out.turn(invites, reduce);
        moving |= out.step(now);
        let part = out.part();
        let tab = offers.then(|| (who_wide(cx), part));
        let hangs = offers && part > 0.;
        let hang = Hang {
            well: self.seen(),
            whole: well,
            open,
            piece: Some(self.piece_wide()),
            tab,
            grown: gpui::px(self.field.tall.value()),
            beside,
            corners: self.cut_corners(),
            right_control: self.field_control(),
            ends: Some(self.field_ends()),
            over,
        };
        let settled = Hang { open: 1., ..hang };
        let closed = Hang { open: 0., ..hang }.bounds();
        let typed = !self.field.text(cx).is_empty();
        let writing = Writing {
            input: Words::Lines(self.field.input.clone(), self.field.grown.clone()),
            typed,
            hint: self.hint_in(self.hint(), settled.bounds().size.width, cx),
        };
        let (rest, end) = self.rest(over_page, closed, cx);
        let mut field = Field::new(hang, rest, writing)
            .closing(!opens && open > 0.)
            .on_open(self.on_shell(cx, |this, window, cx| this.press_field(window, cx)));
        if whole || typed {
            field = field.lead(self.writing_lead(cx));
        }
        if whole || hangs {
            let wide = settled
                .piece()
                .map_or(Pixels::ZERO, |piece| piece.size.width);
            field = field.piece(self.field_piece(wide, open, cx).draw());
        }
        if whole {
            field = field.key(self.return_key(cx));
            if let Some((mark, token)) = self.against_token(cx) {
                field = field.lead(mark).token(token);
            }
        }
        // What the closed line offers has no place beside words being typed.
        if let Some(end) = end.filter(|_| open == 0.) {
            field = field.end(end);
        }

        let (below, below_moves) = self.under_line(settled, open, now, cx);
        moving |= below_moves;
        let card = below.as_ref().map(|b| (b.at, b.shown));
        let under = below.map(|b| {
            let sheet = under(b.at, b.shown, b.content, window, cx);
            movement::pointer_when(self.field.under.heads_open(), sheet)
        });
        if moving {
            window.request_animation_frame();
        }
        let light = self.page_coming(window, cx);
        let covers = if opens || hangs {
            hang.sheet()
        } else {
            hang.bounds()
        };
        let on = self.lies_on(&hang, window, cx);
        #[cfg(windows)]
        let field = match &on {
            Under::Own => zephium_ui::material::acrylic::on_material(|| field.into_any_element()),
            Under::Page(_) => field.into_any_element(),
        };
        #[cfg(feature = "measure")]
        super::super::measure::field(hang.bounds(), cx);
        Drawn {
            outline: div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(body(hang, on))
                // The piece comes out where the light is.
                .children(light.map(|(part, strong)| coming(hang, part, strong * (1. - open))))
                .into_any_element(),
            field: div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .track_focus(&self.field.within)
                .capture_key_down(cx.listener(Self::field_key))
                // The words may stand in several lines, and would take these
                // for themselves.
                .capture_action(
                    cx.listener(|this, _: &MoveUp, window, cx| this.field_walk("up", window, cx)),
                )
                .capture_action(
                    cx.listener(|this, _: &MoveDown, window, cx| {
                        this.field_walk("down", window, cx)
                    }),
                )
                .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                    cx.stop_propagation();
                    this.field_tab(window, cx);
                }))
                .on_action(
                    cx.listener(|this, _: &TurnField, window, cx| this.field_tab(window, cx)),
                )
                .children(under)
                .child(field)
                .into_any_element(),
            covers,
            closed,
            card,
        }
    }

    /// Whether a live page comes to lie under this part of the field.
    ///
    /// On the canvas where a page is in this frame is known only once it is
    /// painted, and one that moves is there a frame later. So what covers it
    /// is there with the first live page, wherever that lies.
    fn pages_reach(&self, at: Bounds<Pixels>) -> bool {
        let pages = self.pages.borrow();
        match self.place {
            Place::Canvas => pages.any_live(),
            _ => pages.lies_under(at),
        }
    }

    /// Whether a live page lies under the field, and what covers it.
    #[cfg(target_os = "macos")]
    fn lies_on(&mut self, hang: &Hang, window: &mut Window, cx: &mut Context<Self>) -> Under {
        if !self.pages_reach(hang.sheet()) {
            return Under::Own;
        }
        Under::Page(self.veil(hang, window, cx))
    }

    /// The window's own material over the page, in the field's own outline.
    #[cfg(target_os = "macos")]
    fn veil(
        &mut self,
        hang: &Hang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use zephium_page_surface::Veil;
        if cx.look().sidebar_cover != 0. {
            return None;
        }
        let veil = self.field.veil.get_or_insert_with(|| Veil::new(window, cx));
        let dark = cx.look().is_dark();
        let line = hang.bounds();
        let piece = hang.piece().map(|piece| zephium_page_surface::Piece {
            wide: piece.size.width.into(),
            high: piece.size.height.into(),
            round: f32::from(radius::window()).into(),
            turn: f32::from(radius::field_turn()).into(),
        });
        let shape = zephium_page_surface::Hung {
            wide: line.size.width.into(),
            high: line.size.height.into(),
            shoulder: f32::from(radius::well()).into(),
            round: f32::from(radius::window()).into(),
            piece,
        };
        veil.as_ref().map(|veil| veil.element(&shape, dark))
    }

    #[cfg(windows)]
    fn lies_on(&mut self, hang: &Hang, window: &mut Window, cx: &mut Context<Self>) -> Under {
        let (at, piece) = (hang.bounds(), hang.piece());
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
        let needed = self.pages_reach(hang.sheet()) || caption.is_some_and(|c| self.pages_reach(c));
        if !needed || cx.look().sidebar_cover >= 1. {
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
                .cut_frame(window, at, piece, caption, radius::window())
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
            return creature::small(self.face_state(), size::icon_l()).into_any_element();
        }
        if let Some(site) = self.field_site() {
            return self.site_of(&site).draw(size::icon_m(), &look);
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

    /// The card under the field at rest in `hang`, and whether it moves.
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
        let at = place(&hang, Pixels::ZERO);
        // It never lies over the canvas's tools.
        let tools = self.island_bounds.filter(|_| self.place == Place::Canvas);
        let foot = hang.well.bottom() - space::s32();
        let foot = tools.map_or(foot, |at| foot.min(at.top() - space::s12()));
        let room = foot - at.top();
        let (content, high) = self.under_parts(self.field.shows, at.size.width, room, cx);
        // On its way out it keeps the size it had.
        if shows != Shows::Nothing {
            self.field
                .under_tall
                .aim(f32::from(high), motion::lead(), reduce || !came);
            moving |= self.field.under_tall.step(now);
        }
        // It has its whole height at once and comes into sight as the card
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
            at: place(&hang, high),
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
        if shows == Shows::Models {
            let high = self.models_high(cx);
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
        if let Some((sign, words)) = self.to_know(cx) {
            parts.push(note(sign, words, cx).into_any_element());
            high += size::control_l();
        }
        if self.glancing(cx) && high + Glances::height() <= room {
            parts.push(self.glance_strip(wide, cx));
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
            let (found, rows) = self.found(fits.min(ROWS), wide, cx);
            parts.push(found.into_any_element());
            high += rows;
        }
        let card = div().flex().flex_col().size_full().p(pad()).children(parts);
        (card.into_any_element(), high)
    }

    /// The one thing to know before Return.
    fn to_know(&self, cx: &gpui::App) -> Option<(Sign, SharedString)> {
        if let Some(short) = self.short_of() {
            return Some((Sign::Wrong, short));
        }
        let offline = self.field.target == Target::New
            && !self.agent_first()
            && self.search.read(cx).offline();
        offline.then_some((Sign::Offline, OFFLINE.into()))
    }

    /// A press on the line at rest.
    fn press_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.place {
            Place::Canvas => self.new_field(window, cx),
            _ => self.edit_field(window, cx),
        }
    }

    /// What the line says while nobody types in it, and what it offers.
    fn rest(
        &mut self,
        over_page: bool,
        at: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> (Rest, Option<AnyElement>) {
        let wide = at.size.width;
        if let Some(line) = over_page.then(|| self.open_card_line()).flatten() {
            let few = usize::from(wide >= size::field_narrow()) + 1;
            for kept in [Kept::All, Kept::Main, Kept::Warning] {
                let all = kept == Kept::All;
                let marks = if all { self.extension_count(few) } else { 0 };
                let own = size::control_s() * marks as f32 + self.page_end_wide(kept, cx);
                let Some(rest) = line.fit(wide, own, kept == Kept::Warning, cx) else {
                    continue;
                };
                let marks = all.then(|| self.extension_buttons(few, cx)).flatten();
                let end = div().flex().flex_none().items_center();
                let end = end.children(marks).children(self.page_end(kept, cx));
                let end = (own > gpui::px(0.)).then(|| end.into_any_element());
                return (rest, end);
            }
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
            let line = Line::of(rest.clone());
            return (line.fit(wide, gpui::px(0.), true, cx).unwrap_or(rest), None);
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
            words: typed.replace('\n', " ").into(),
            detail: None,
            aside: false,
            hint: false,
            keys: None,
        };
        (rest, Some(clear.into_any_element()))
    }

    /// The open card's mark and address: the site, and the rest of it while
    /// the pointer is here.
    fn open_card_line(&self) -> Option<Line> {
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
        let line = Line::of(Rest {
            lead,
            words: words.into(),
            detail: detail.map(SharedString::from),
            aside: page && !waits,
            hint: false,
            keys: None,
        });
        Some(match waits {
            true => line.waits(GOES_ON),
            false => line,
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
        } else if self.store.link.private || self.aside_out() {
            OPEN_HINT.into()
        } else {
            HINT.into()
        }
    }

    /// How wide the piece is: where there is nobody to turn to and nothing to
    /// add, only as wide as the one thing on it.
    fn piece_wide(&self) -> Pixels {
        if self.store.link.private {
            size::field_alone()
        } else {
            size::field_piece().0
        }
    }

    /// Where the words go, or who answers, on the left; who is asked in the
    /// middle; what is added on the right.
    fn field_piece(&self, wide: Pixels, open: f32, cx: &mut Context<Self>) -> Piece {
        let asks = self.agent_first();
        // In a private window there is no agent to turn to.
        if self.store.link.private {
            return Piece::new().middle(self.where_choice(false, cx));
        }
        let short = wide < size::field_narrow();
        let shell = cx.weak_entity();
        // Their names give way to their signs, and what has no room beside
        // them whole is left out.
        let (beside, named) = beside_who(wide, who_wide(cx));
        let button = size::control_m() + space::s4();
        let has_left = beside >= button + space::s24();
        let who = Segmented::new(
            "who-answers",
            "Who answers",
            match named {
                true => WHO.map(Segment::new).to_vec(),
                false => vec![
                    Segment::icon(WHO[0], Sign::Search),
                    Segment::icon(WHO[1], Sign::Agent),
                ],
            },
            usize::from(asks),
        )
        .bare()
        .stands(open)
        .on_change(move |choice, window, cx| {
            let _ = shell.update(cx, |this, cx| {
                if !this.field.open {
                    this.press_field(window, cx);
                }
                this.turn_agent(choice == 1, window, cx)
            });
        });
        let sides = movement::between(open, motion::rows_from(), motion::rows_by());
        let piece = Piece::new().middle(who).sides(sides);
        if !asks {
            let piece = match has_left {
                true => piece.left(self.where_choice(short, cx)),
                false => piece,
            };
            let extra = has_left.then(|| self.extra_choice(short, cx)).flatten();
            return match extra {
                Some(extra) => piece.right(extra),
                None => piece,
            };
        }
        let hears = matches!(
            self.capsule.voice,
            Some(Voice::Listening(_) | Voice::Finishing)
        );
        let speak = Button::icon(
            "dictate",
            Sign::Speak,
            if hears { "Stop dictating" } else { "Dictate" },
        )
        .kind(ButtonKind::Bare)
        .on(hears)
        .on_press(self.on_shell(cx, |this, window, cx| {
            this.field.focus(window, cx);
            this.toggle_voice(window, cx);
        }));
        let mut piece = piece;
        let mut places = (beside / button).floor() as usize;
        if places >= 2 {
            piece = self.attach_choice(cx).into_iter().fold(piece, Piece::left);
        }
        if has_left {
            piece = piece.left(self.model_choice(short, cx));
        }
        places = places.saturating_sub(1);
        let along = self.along(short, cx);
        let along = if short && along.len() > places {
            Vec::new()
        } else {
            along
        };
        piece = along.into_iter().fold(piece, Piece::right);
        match beside >= size::control_m() {
            true => piece.right(speak),
            false => piece,
        }
    }

    /// What Return does with the words, and what it costs.
    fn return_key(&self, cx: &Context<Self>) -> Return {
        let row = self.field.rows.get(self.field.highlight);
        let name = match row {
            _ if self.agent_first() => "Ask",
            Some(row) if matches!(row.pick, Pick::Search { .. }) => "Search",
            _ => "Open",
        };
        let press = self.on_shell(cx, |this, window, cx| this.accept_field(window, cx));
        Return::new(name, press).price(self.price())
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
    fn found(&self, many: usize, wide: Pixels, cx: &mut Context<Self>) -> (Hits, Pixels) {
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
                // Where there is less room its name goes before what it is.
                let tag = row.tag.clone().filter(|_| wide >= size::field_least());
                tag.map(|tag| {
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
