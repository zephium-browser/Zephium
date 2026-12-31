//! Draws the searches over the canvas, at the canvas's place and size.

use super::hand::Carried;
use super::place::Beside;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Div, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    Window,
};
use url::Url;
use zephium_search::Picture as Found;
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::{cables, heading, lifted, Cable, Scale, Shelf, Shot, Still};
use zephium_ui::tokens::{motion, ActiveLook, Look};

/// How the canvas lies under the window in this frame.
pub(super) struct Sight {
    camera: Camera,
    view: Rect,
    pub seen: Rect,
    pub scale: Scale,
    pub look: Look,
    /// The page that comes or goes, and how far it is seen.
    page: Option<(Rect, f32)>,
}

impl Sight {
    /// How much of this place no moving page lies over.
    fn bare(&self, world: Rect) -> f32 {
        let Some((page, seen)) = self.page else {
            return 1.;
        };
        let (from, to) = (page.origin, page.end());
        let wide = to.x.min(world.end().x) - from.x.max(world.origin.x);
        let high = to.y.min(world.end().y) - from.y.max(world.origin.y);
        let all = (world.size.x * world.size.y).max(1.);
        1. - seen * (wide.max(0.) * high.max(0.) / all).min(1.)
    }

    pub fn at(&self, world: Rect) -> Rect {
        let r = self.camera.project(world, self.view);
        r.translated(Point::default() - self.view.origin)
    }
}

/// An element in a place of its own.
pub(super) fn placed(el: Div, r: Rect) -> Div {
    el.absolute()
        .left(px(r.origin.x))
        .top(px(r.origin.y))
        .w(px(r.size.x))
        .h(px(r.size.y))
}

/// How much of a line that goes under the field is still seen.
fn clear_of_field(line: Rect) -> f32 {
    let field = f32::from(zephium_ui::tokens::size::field_bar());
    ((line.center().y - field) / (line.size.y / 2.)).clamp(0., 1.)
}

impl SearchLayer {
    /// The mark of the site at `url`, once it is there.
    pub(super) fn site_icon(&self, url: &Url, icon: Option<&Url>) -> Option<Arc<RenderImage>> {
        if let Some(there) = icon.and_then(|icon| self.reads.still(icon)) {
            return Some(there);
        }
        if zephium_search::answers::leads_on(url) {
            // The page of results had it with the link.
            return self.reads.still(url);
        }
        let host = url.host_str()?;
        self.icons
            .bundled(host.strip_prefix("www.").unwrap_or(host))
    }

    /// The same for a place where people write, which is known by its colour.
    pub(super) fn place_icon(
        &self,
        site: &str,
        url: &Url,
        icon: Option<&Url>,
    ) -> Option<Arc<RenderImage>> {
        let own = zephium_search::form::posts_at(site);
        let own = own.and_then(|host| self.icons.own(host));
        let own = own.or_else(|| self.site_icon(url, icon));
        own.or_else(|| self.named_icon(site))
    }

    /// The mark of a site of which only the name is told.
    pub(super) fn named_icon(&self, site: &str) -> Option<Arc<RenderImage>> {
        let home = zephium_search::form::site_named(site);
        let host = home.as_ref().and_then(Url::host_str).map(|host| {
            let host = host.strip_prefix("www.").unwrap_or(host);
            let whole = self.icons.bundled(host);
            whole.or_else(|| self.icons.bundled(host.split_once('.')?.1))
        });
        host.flatten().or_else(|| {
            let bare: String = site.chars().filter(|c| c.is_alphanumeric()).collect();
            self.icons.bundled(&format!("{}.com", bare.to_lowercase()))
        })
    }

    pub(super) fn picture(&self, picture: Option<&Found>) -> Still {
        let Some(url) = picture.map(|p| &p.url) else {
            return Still::None;
        };
        match self.reads.still(url) {
            Some(image) => Still::Ready {
                image,
                ground: self.reads.ground(url),
                seen: self.reads.seen(url),
            },
            // Its place stays as it was laid out.
            None if self.laid.kept.contains(url) => Still::Coming,
            None => Still::None,
        }
    }

    /// The same for one that was read from the page itself.
    pub(super) fn still_at(&self, url: Url) -> Still {
        self.picture(Some(&Found {
            url,
            width: None,
            height: None,
            shape: None,
        }))
    }

    pub(super) fn shelf(&self, spot: Spot) -> Shelf {
        let main = self.laid.main.map(|(_, id)| id);
        let is_main = || self.thing(spot).is_some_and(|thing| Some(thing.0) == main);
        Shelf {
            open: match spot {
                Spot::Page(_) | Spot::Jump(_) | Spot::Side(..) | Spot::Shot(_) => {
                    main.is_some() && is_main()
                }
                Spot::Day(day) => self.now.as_ref().is_some_and(|now| now.day == day),
                _ => false,
            },
            over: self.over == Some(spot),
            focused: self.cursor == Some(spot),
        }
    }

    /// How far the open search has come in.
    fn arrived(&self, look: &Look) -> f32 {
        let shown = self.now.as_ref().and_then(|n| n.shown);
        match shown {
            Some(at) if !look.reduce_motion => arrival(
                at.elapsed().as_secs_f32() / motion::lead().as_secs_f32(),
                0.,
            ),
            _ => 1.,
        }
    }

    /// What is drawn at `spot` in a place this large, and what it is called.
    fn face(&self, spot: Spot, room: Point, sight: &Sight) -> Option<(AnyElement, SharedString)> {
        let wide = room.x;
        // The ground of a row reaches past its words.
        let words = wide - 2. * zephium_canvas::model::search::PAD;
        let shelf = self.shelf(spot);
        let scale = sight.scale;
        let dark = sight.look.is_dark();
        let tuned = |icon: Arc<RenderImage>| self.icons.tune(icon, dark);
        if let Spot::Past(i) = spot {
            if i == self.trail.len() {
                let (_, count) = self.laid.earlier?;
                let line = self.earlier_line(count, scale);
                return Some((line, "Searches before today".into()));
            }
            let folded = self.laid.folded.iter().find(|f| f.at == i)?;
            let mut strip = self.strip(i, folded.follows, scale)?;
            strip.marks = strip.marks.into_iter().map(tuned).collect();
            let name = strip.name.clone();
            return Some((strip.into_any_element(), name));
        }
        if self.laid.halves.is_some() && !matches!(spot, Spot::Foot(_)) {
            return self.half_face(spot, shelf, scale, &sight.look);
        }
        if self.has_steps() && !matches!(spot, Spot::Foot(_)) {
            return self.step_face(spot, shelf, scale);
        }
        if self.laid.form.is_some() && !matches!(spot, Spot::Foot(_)) {
            return self.form_face(spot, room, scale, dark);
        }
        if spot == Spot::Name {
            let mut head = self.head(shelf, scale)?;
            head.icon = head.icon.map(tuned);
            let name = head.name.clone();
            return Some((head.into_any_element(), name));
        }
        if let Spot::Foot(i) = spot {
            let mut foot = self.foot(*self.laid.below.get(i)?, shelf, scale);
            foot.mark = foot.mark.map(tuned);
            let name = foot.words.clone();
            return Some((foot.into_any_element(), name));
        }
        let sheet = self.sheet()?;
        Some(match spot {
            Spot::Page(i) => {
                let page = sheet.pages.get(i)?;
                let icon = self.site_icon(&page.url, page.icon.as_ref()).map(tuned);
                if self.in_cards() {
                    let name: SharedString = page.title.clone().into();
                    if i == 0
                        && let Some(mut way) = self.own_way(sheet, shelf, scale)
                    {
                        way.icon = way.icon.map(|icon| self.icons.tune(icon, !dark));
                        return Some((way.into_any_element(), name));
                    }
                    if self.tells(sheet, i) {
                        let told = self.teller(page, icon, shelf, scale);
                        return Some((told.into_any_element(), name));
                    }
                    let mut card = self.page_card(page, icon, shelf, scale);
                    card.wide = wide;
                    card.high = Some(room.y);
                    return Some((card.into_any_element(), name));
                }
                let picture = self.picture(page.picture.as_ref());
                let mut row = self.page_row(i, page, icon, picture, shelf, scale);
                row.wide = words;
                let name = row.title.clone();
                (row.into_any_element(), name)
            }
            Spot::Shot(i) => {
                let shot = sheet.shots.get(*self.laid.band.get(i)?)?;
                let leads = shot.page.as_ref().map_or(&shot.name, |(_, title)| title);
                let el = Shot {
                    picture: self.picture(Some(&shot.picture)),
                    leads: leads.clone().into(),
                    shelf,
                    scale,
                };
                (el.into_any_element(), shot.name.clone().into())
            }
            Spot::Mark(i) => {
                let mut mark = self.marks(scale).into_iter().nth(i)?;
                mark.whose.icon = mark.whose.icon.map(tuned);
                mark.shelf = shelf;
                let name = format!("{}, {}", mark.value, mark.note).into();
                (mark.into_any_element(), name)
            }
            Spot::Jump(i) => {
                let mut way = self.way(sheet.jumps.get(i)?, shelf, scale);
                way.icon = way.icon.map(tuned);
                let name = way.name.clone();
                (way.into_any_element(), name)
            }
            Spot::Side(g, i) => match self.laid.sides.get(g)?.0 {
                kind @ (Beside::Voices | Beside::About | Beside::Near) => {
                    let mut row = Self::voice_row(kind.pages(sheet)?.get(i)?, shelf, scale);
                    row.wide = words;
                    let name = row.title.clone();
                    (row.into_any_element(), name)
                }
                Beside::Added(_) => {
                    let it = sheet.brought.get(i)?;
                    let picture = self.picture(it.page.picture.as_ref());
                    let mut row = Self::added_row(it, picture, shelf, scale);
                    row.wide = words;
                    let name = row.title.clone();
                    (row.into_any_element(), name)
                }
                Beside::Wares => {
                    let ware = sheet.wares.get(i)?;
                    let picture = self.picture(ware.picture.as_ref());
                    let mut row = Self::ware_row(ware, picture, shelf, scale);
                    row.wide = words;
                    let name = row.title.clone();
                    (row.into_any_element(), name)
                }
                Beside::Clips => {
                    let clip = sheet.clips.get(i)?;
                    let mut card = self.clip_card(clip, self.still_of(clip), shelf, scale);
                    card.wide = words.min(zephium_canvas::model::search::WATCH);
                    card.icon = card.icon.map(tuned);
                    let name = card.title.clone();
                    (card.into_any_element(), name)
                }
                kind => {
                    let mut row = Self::short(sheet, kind, i, shelf, scale)?;
                    row.wide = words;
                    let name = row.words.clone();
                    (row.into_any_element(), name)
                }
            },
            Spot::Day(i) => {
                let span = self.span(i, shelf, scale)?;
                let name = self.span_name(i)?;
                (span.into_any_element(), name)
            }
            Spot::Meet(0) => {
                let mut versus = self.versus(shelf, scale)?;
                versus.wide = wide;
                (versus.into_any_element(), sheet.name.clone().into())
            }
            Spot::Meet(i) => {
                let mut row = self.versus_row(i, shelf, scale)?;
                row.wide = words;
                let day = row.day.clone();
                (row.into_any_element(), day)
            }
            Spot::Rest => {
                let leads = usize::from(self.steps_way(shelf, scale).is_some());
                let shown = self.laid.open.as_ref()?.1.jumps.len() - leads;
                let way = Self::rest(sheet.jumps.len().saturating_sub(shown), shelf, scale);
                let name = way.name.clone();
                (way.into_any_element(), name)
            }
            Spot::Missing => {
                let way = Self::missing(shelf, scale);
                let name = way.name.clone();
                (way.into_any_element(), name)
            }
            Spot::Steps => {
                let mut way = self.steps_way(shelf, scale)?;
                way.icon = way.icon.map(|icon| self.icons.tune(icon, !dark));
                let name = format!("{} {}", way.name, way.note);
                (way.into_any_element(), name.into())
            }
            Spot::Name
            | Spot::Own
            | Spot::Grow(_)
            | Spot::Piece(_)
            | Spot::Cast(_)
            | Spot::Turn(_)
            | Spot::Foot(_)
            | Spot::Past(_)
            | Spot::Half(_)
            | Spot::Held(..)
            | Spot::Step(_)
            | Spot::Kind(_)
            | Spot::Film => return None,
        })
    }

    /// The lines of the form, and what of it is only read.
    fn form_things(
        &self,
        come: f32,
        sight: &Sight,
        out: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let (Some((corner, _)), Some(formed)) = (&self.laid.open, &self.laid.form) else {
            return;
        };
        let was = self.laid.leaves();
        let (_, comes) = self.laid.fades();
        let folds = was.is_some_and(|was| was.form.frame.slim != formed.frame.slim);
        let seen = come * if folds { comes } else { 1. };
        out.extend(self.form_lines(formed, *corner, seen, sight));
        for (id, told, at) in self.told_of(formed, *corner) {
            let place = self.world(Rect {
                size: at.size,
                ..self.gliding(id, at)
            });
            let is_new = was.is_some_and(|was| was.comes.contains(&id));
            if sight.seen.overlaps(place)
                && let Some(el) = self.form_told(told, at.size, sight.scale, &sight.look, cx)
            {
                let seen = come * if is_new { comes } else { 1. };
                let seen = seen * sight.bare(place);
                let el = placed(div(), sight.at(place)).opacity(seen).child(el);
                out.push(el.into_any_element());
            }
        }
    }

    /// What goes out from the name to the branches, and in each to its rows.
    fn form_lines(
        &self,
        formed: &super::form::Formed,
        corner: Point,
        seen: f32,
        sight: &Sight,
    ) -> Option<AnyElement> {
        if formed.cables.is_empty() && formed.stems.is_empty() || seen <= 0. {
            return None;
        }
        let ends = |cable: &Vec<Point>, ink| {
            let at = |p: &Point| {
                let world = self.world(Rect::new(corner.x + p.x, corner.y + p.y, 0., 0.));
                let at = sight.at(world).origin;
                gpui::point(px(at.x), px(at.y))
            };
            Cable {
                points: cable.iter().map(at).collect(),
                ink,
                dot: false,
            }
        };
        let stems = formed.stems.iter();
        let stems = stems.map(|stem| ends(stem, sight.look.stem));
        let lines = formed.cables.iter();
        let lines = lines.map(|cable| ends(cable, sight.look.link));
        let lines: Vec<Cable> = stems.chain(lines).collect();
        let layer = div().absolute().top_0().left_0().size_full().opacity(seen);
        Some(layer.child(cables(lines, sight.scale)).into_any_element())
    }

    /// The form that stood here before, as far as it is still seen. It cannot
    /// be pressed any more.
    fn leaving_things(&mut self, sight: &Sight, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let Some((passed, mut was)) = self.laid.take_leaving() else {
            return;
        };
        let (seen, _) = super::place::fades(passed);
        if seen > 0. {
            self.turn_to(&mut was);
            if let Some(formed) = &self.laid.form {
                if was.folds {
                    out.extend(self.form_lines(formed, was.corner, seen, sight));
                }
                let on = |id: u64, at: Rect| {
                    let to = was.leaves.get(&id)?;
                    let to = to.map_or(at.origin, |to| at.origin.lerp(to.origin, passed));
                    let place = self.world(Rect::new(to.x, to.y, at.size.x, at.size.y));
                    sight.seen.overlaps(place).then_some(place)
                };
                for (id, told, at) in self.told_of(formed, was.corner) {
                    if let Some(place) = on(id, at)
                        && let Some(el) =
                            self.form_told(told, at.size, sight.scale, &sight.look, cx)
                    {
                        let at = placed(div(), sight.at(place));
                        let el = at.opacity(seen).child(el);
                        out.push(el.into_any_element());
                    }
                }
                for &(spot, id, at) in was.spots.iter() {
                    if spot != Spot::Name
                        && let Some(place) = on(id, at)
                        && let Some((el, _)) = self.face(spot, at.size, sight)
                    {
                        let at = placed(div(), sight.at(place));
                        let el = at.opacity(seen).child(el);
                        out.push(el.into_any_element());
                    }
                }
            }
            self.turn_to(&mut was);
        }
        self.laid.keep_leaving(was);
    }

    /// Everything that is in view.
    fn things(&mut self, sight: &Sight, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = sight.look;
        let mut out = Vec::new();
        let come = self.arrived(&look);
        if let Some((corner, _)) = self.laid.open.as_ref().filter(|_| self.both().is_some()) {
            for (at, el) in self.both_things(sight.scale) {
                let at = self.world(at.translated(*corner));
                if sight.seen.overlaps(at) {
                    let el = placed(div(), sight.at(at)).opacity(come).child(el);
                    out.push(el.into_any_element());
                }
            }
        } else if let Some((corner, place)) = self.laid.open.as_ref().filter(|_| self.has_steps()) {
            for (at, el) in self.steps_things(place, sight.scale) {
                let at = self.world(at.translated(*corner));
                if sight.seen.overlaps(at) {
                    let el = placed(div(), sight.at(at)).opacity(come).child(el);
                    out.push(el.into_any_element());
                }
            }
        } else if self.laid.form.is_some() {
            self.leaving_things(sight, &mut out, cx);
            self.form_things(come, sight, &mut out, cx);
        } else if let Some((corner, place)) = &self.laid.open {
            let facts = self
                .facts(sight.scale)
                .map(|facts| facts.fitted(place.facts.size.x, cx))
                .map(|facts| (place.facts, facts.into_any_element()));
            let names = self.laid.sides.iter().zip(&place.side);
            let names = names.map(|((kind, _), (at, _))| {
                let el = heading(kind.name(), &look, sight.scale);
                (*at, el.into_any_element())
            });
            // Those that lead somewhere are drawn with what can be pressed.
            let leads = |i: usize| {
                let figure = self.sheet().and_then(|sheet| sheet.figures.get(i));
                figure.is_some_and(|figure| figure.of.is_some())
            };
            let marks = self.marks(sight.scale).into_iter().zip(&place.marks);
            let marks = marks.enumerate().filter(|(i, _)| !leads(*i));
            let marks = marks.map(|(_, (mut mark, at))| {
                mark.whose.icon = mark.whose.icon.map(|i| self.icons.tune(i, look.is_dark()));
                (*at, mark.into_any_element())
            });
            let told = self.told(sight.scale);
            let told = told.map(|told| (place.words, told.into_any_element()));
            let course = self.course(sight.scale).map(|mut course| {
                course.wide = place.course.size.x;
                (place.course, course.into_any_element())
            });
            let days = (!place.days.1.is_empty()).then(|| {
                let days = match self.course(sight.scale) {
                    Some(_) => format!("Next {} days", place.days.1.len()),
                    None => "Other matches".to_owned(),
                };
                let el = heading(days, &look, sight.scale);
                (place.days.0, el.into_any_element())
            });
            let known = place.days.1.iter().enumerate();
            let known = known.filter(|(i, _)| !self.has_course(*i));
            let known = known.filter_map(|(i, at)| {
                let row = self.span(i, Shelf::default(), sight.scale)?;
                Some((*at, row.into_any_element()))
            });
            let days = days.into_iter().chain(known);
            let more = told.into_iter().chain(course).chain(days);
            let all = facts.into_iter().chain(more).chain(names).chain(marks);
            for (at, el) in all {
                let at = self.world(at.translated(*corner));
                if sight.seen.overlaps(at) {
                    let el = placed(div(), sight.at(at)).opacity(come).child(el);
                    out.push(el.into_any_element());
                }
            }
        }
        let (_, comes) = self.laid.fades();
        for &(spot, id, to) in self.laid.spots.clone().iter() {
            let from = self.gliding(id, to);
            // Only what fills its place grows and shrinks. Words keep theirs.
            let rect = self.world(match self.fills(spot) {
                true => from,
                false => Rect {
                    size: to.size,
                    ..from
                },
            });
            // The time of a search hangs out in the margin.
            if !sight.seen.overlaps(rect.expand(Point::new(48., 0.))) {
                continue;
            }
            // What was read before stays where it is. None of its lines is cut
            // by the field.
            let clear = match spot {
                Spot::Past(_) => clear_of_field(sight.at(rect)),
                _ => 1.,
            };
            if clear <= 0. {
                continue;
            }
            let Some((face, name)) = self.face(spot, to.size, sight) else {
                continue;
            };
            if !self.canvas.read(cx).travelling() {
                self.sharpen(spot, cx);
            }
            let seen = match spot {
                Spot::Past(_) => clear,
                Spot::Name | Spot::Half(_) => 1.,
                _ if self
                    .laid
                    .leaves()
                    .is_some_and(|was| was.comes.contains(&id)) =>
                {
                    come * comes * sight.bare(rect)
                }
                _ => come,
            };
            let acts = self.over == Some(spot) && sight.scale.0 > 0.7 && self.has_hold(spot, to);
            out.push(
                self.wire(placed(div(), sight.at(rect)), spot, id, name, cx)
                    .opacity(seen)
                    .child(face)
                    .when(acts, |el| {
                        el.child(self.actions(spot, id, to.size.x, sight.scale, cx))
                    })
                    .children(self.order(spot, sight.scale))
                    .into_any_element(),
            );
        }
        self.wall_things(sight, &mut out, cx);
        self.tucked_pages(sight, &mut out, cx);
        out.extend(self.moving_page(sight, cx));
        out
    }

    /// The pages in the lines of the folded searches. They go under the field
    /// with their line, so they are drawn with it.
    fn tucked_pages(&self, sight: &Sight, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let Some(board) = &self.board else { return };
        for &card in &self.laid.tucked {
            let id = crate::shell::canvas_id(card);
            let Some(place) = self.canvas.read(cx).shown(id) else {
                continue;
            };
            let at = sight.at(place);
            let clear = clear_of_field(at);
            if clear <= 0. || !sight.seen.overlaps(place) {
                continue;
            }
            let Some(page) = crate::shell::board::face::Seen::of(card, &board.borrow()) else {
                continue;
            };
            let (near, look) = (sight.camera.zoom(), sight.look);
            // So small, a picture says it without a frame.
            let picture = page.picture.clone().filter(|_| place.size.x < 180.);
            let corner = match picture {
                Some(_) => zephium_ui::tokens::radius::badge(),
                None => zephium_ui::tokens::radius::card(),
            };
            let corner = sight.scale.of(corner);
            let paint = move |at, _: (), w: &mut Window, cx: &mut gpui::App| match picture {
                Some(picture) => {
                    let all = gpui::Corners::all(corner);
                    crate::shell::paint::cover(w, at, all, picture)
                }
                None => page.paint(at, near, &look, w, cx),
            };
            let page = gpui::canvas(|_, _, _| (), paint).size_full();
            let page = lifted(corner, &sight.look).size_full().child(page);
            out.push(
                placed(div(), at)
                    .opacity(clear)
                    .child(page)
                    .into_any_element(),
            );
        }
    }

    /// The page that was closed goes back to what it was opened from, as it
    /// was seen last. One that comes lies over everything on its way.
    fn moving_page(&mut self, sight: &Sight, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.laid.goes.is_some() && self.laid.going().is_none() {
            let picture = self.laid.goes.take()?.seen?.picture?;
            cx.drop_image(picture, None);
            return None;
        }
        let corner = sight.scale.of(zephium_ui::tokens::radius::card());
        let (page, ground) = match &self.laid.goes {
            Some(goes) => (goes.seen.clone(), lifted(corner, &sight.look)),
            None if self.laid.passed().is_some() => {
                let ground = div().rounded(corner).bg(sight.look.tone.raised);
                (Some(self.page_comes.clone()?), ground)
            }
            None => {
                self.page_comes = None;
                return None;
            }
        };
        let (at, seen) = sight.page?;
        let (near, look) = (sight.camera.zoom(), sight.look);
        let page = page.map(|page| {
            let paint = move |at, _: (), w: &mut Window, cx: &mut gpui::App| {
                page.paint(at, near, &look, w, cx)
            };
            gpui::canvas(|_, _, _| (), paint).size_full()
        });
        let page = ground.size_full().children(page);
        let page = placed(div(), sight.at(at)).opacity(seen).child(page);
        Some(page.into_any_element())
    }

    /// Holds on to what is drawn, so its pictures stay.
    fn hold(&mut self) {
        if self.laid.halves.is_some() {
            return self.hold_both();
        }
        if self.has_steps() {
            return self.hold_steps();
        }
        let Some(sheet) = self.sheet().cloned() else {
            return;
        };
        let shots = sheet.shots.iter().map(|shot| &shot.picture.url);
        for url in super::pair::small(&sheet).chain(shots) {
            self.reads.show(url);
        }
        for url in sheet.clips.iter().filter_map(|clip| clip.sharper()) {
            self.reads.show(&url);
        }
        for url in self.told_pictures(&sheet) {
            self.reads.show(&url);
        }
        for url in sheet.clips.iter().filter_map(|clip| clip.icon.as_ref()) {
            self.reads.show(url);
        }
    }

    /// Whether anything still comes in or glides.
    fn moving(&mut self, look: &Look) -> bool {
        self.glides() && !look.reduce_motion
            || self.walls.moves()
            || self.arrived(look) < 1.
            || self.reads.fading()
            || self.told_fading()
    }
}

impl Render for SearchLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) {
            self.cursor = None;
        }
        // What has the keys has no size of its own. It takes the keyboard from
        // every press it lies over, and a page under it never got one.
        let keys = div()
            .id(("searches", cx.entity_id().as_u64()))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e, window, cx| {
                if this.focus.is_focused(window) {
                    this.key(e, window, cx);
                }
            }))
            .absolute()
            .top_0()
            .left_0();
        let root = div()
            .quantize_glyphs()
            .id(("found", cx.entity_id().as_u64()))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_drop(cx.listener(|this, carried: &Carried, window, cx| {
                if carried.is_from(this) {
                    let at = window.mouse_position();
                    let canvas = this.canvas.read(cx);
                    let at = Point::new(at.x.into(), at.y.into());
                    let world = canvas.camera().world(at, canvas.viewport());
                    this.choose(carried.spot(), Wish::Lay(world), cx);
                }
            }));
        let (camera, view) = *self.frame.read(cx);
        if !self.is_shown() || view.size.x < 1. {
            return root.child(keys);
        }
        let look = cx.look();
        let sight = Sight {
            camera,
            view,
            seen: camera.visible(view),
            scale: Scale(camera.zoom()),
            look,
            page: self.laid.going().or_else(|| {
                let (card, _) = self.laid.main.filter(|_| self.laid.passed().is_some())?;
                let id = crate::shell::canvas_id(card);
                Some((self.canvas.read(cx).shown(id)?, 1.))
            }),
        };
        let canvas = self.canvas.read(cx);
        if let Some(id) = self.card()
            && self.unseen()
            && canvas.entered().is_none()
            && !canvas.travelling()
            && self.open_in(sight.seen)
            && self.sheet().is_some()
        {
            self.presented.push_front(id);
            self.presented.truncate(256);
        }
        self.reads.calm = look.reduce_motion;
        let travels = self.canvas.read(cx).travelling();
        let used = self.over.is_some() || self.cursor.is_some();
        if let Some(now) = self.now.as_mut().filter(|now| now.shown.is_some()) {
            let from = now.sight.filter(|_| !travels).unwrap_or(camera);
            now.touched |= used || from != camera;
            now.sight = Some(camera);
        }
        self.reads.frame();
        self.hold();
        if self.moving(&look) {
            window.request_animation_frame();
        }
        let things = self.things(&sight, cx);
        self.reads.trim(cx);
        // Measure the frames themselves. Capturing the check's pictures and
        // pausing between them can take longer than the entire search.
        #[cfg(feature = "check-app")]
        if self.sheet().is_some() {
            self.first_results.get_or_insert_with(Instant::now);
            if self.now.as_ref().is_some_and(|n| n.state == State::Done) {
                self.finished_map.get_or_insert_with(Instant::now);
            }
        }
        root.child(keys.children(things))
    }
}
