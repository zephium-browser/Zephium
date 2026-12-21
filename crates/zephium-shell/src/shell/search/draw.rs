//! Draws the map over the canvas, at the canvas's place and size.

use super::hand::Carried;
use super::reads::Seen;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, AnyElement, Div, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, Styled, Window,
};
use url::Url;
use zephium_canvas::model::{search as map, Camera};
use zephium_search::Picture as Found;
use zephium_ui::movement::arrival;
use zephium_ui::parts::card::Hold;
use zephium_ui::parts::found::{
    cables, heading, more, Film, Line, Offer, Paper, PartRow, Past, Plate, Product, Remark, Scale,
    Series, Shelf, Source, Still, View, ViewKind,
};
use zephium_ui::parts::Handler;
use zephium_ui::tokens::{motion, ActiveLook, Look};

/// How much of what is not pointed at is left.
const BACK: f32 = 0.42;
/// How far something comes up as it arrives.
const RISE: f32 = 10.;

/// How the canvas lies under the window in this frame.
pub(super) struct Sight {
    camera: Camera,
    view: Rect,
    pub(super) seen: Rect,
    scale: Scale,
    pub look: Look,
}

impl Sight {
    pub fn at(&self, world: Rect) -> Rect {
        let r = self.camera.project(world, self.view);
        r.translated(Point::default() - self.view.origin)
    }
    pub fn point(&self, world: Point) -> gpui::Point<Pixels> {
        let p = self.camera.screen(world, self.view) - self.view.origin;
        point(px(p.x), px(p.y))
    }
}

/// An element in a place of its own on the map.
fn placed(el: Div, r: Rect) -> Div {
    el.absolute()
        .left(px(r.origin.x))
        .top(px(r.origin.y))
        .w(px(r.size.x))
        .h(px(r.size.y))
}

pub(super) fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl SearchLayer {
    /// The mark of the site at `url`, once it is there, as it can be seen on
    /// this ground.
    pub(super) fn site_icon(
        &self,
        url: &Url,
        icon: Option<&Url>,
        dark: bool,
    ) -> Option<Arc<RenderImage>> {
        let found = icon.and_then(|i| Some(self.reads.ready(i)?.0.clone()));
        let host = url.host_str()?;
        let host = host.strip_prefix("www.").unwrap_or(host);
        let mark = found.or_else(|| self.icons.bundled(host))?;
        Some(self.icons.tune(mark, dark))
    }

    /// A picture as it is drawn now. Starts loading it when it is in view.
    fn still(
        &mut self,
        key: u64,
        waiting: bool,
        wide: f32,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Still {
        match self.reads.look(key, waiting) {
            Seen::None => Still::None,
            Seen::Coming => {
                if let Some(p) = self.reads.picture(key).cloned() {
                    self.load(&p, (wide * 2.) as u32, cx);
                }
                Still::Coming
            }
            Seen::Ready(url) => {
                self.reads.show(&url);
                let Some((image, ground, at)) = self.reads.ready(&url) else {
                    return Still::Coming;
                };
                let seen = if look.reduce_motion {
                    1.
                } else {
                    arrival(
                        at.elapsed().as_secs_f32() / motion::lead().as_secs_f32(),
                        0.,
                    )
                };
                Still::Ready {
                    image: image.clone(),
                    ground,
                    seen,
                }
            }
        }
    }

    /// How far a thing has come in since it was first there.
    pub(super) fn arrived(&self, spot: Spot, look: &Look) -> f32 {
        if look.reduce_motion || spot == Spot::Subject {
            return 1.;
        }
        let born = self
            .spot_key(spot)
            .and_then(|k| self.now.as_ref()?.born.get(&k));
        born.map_or(1., |at| {
            let t = at.elapsed().as_secs_f32() / motion::lead().as_secs_f32();
            arrival(t.min(1.), 0.)
        })
    }

    pub(super) fn arm_of(spot: Spot) -> Option<usize> {
        match spot {
            Spot::Cell(arm, _) | Spot::More(arm) => Some(arm),
            _ => None,
        }
    }

    /// How bright an arm is while something is pointed at.
    pub(super) fn light(&self, arm: Option<usize>) -> f32 {
        let on = self.path.and_then(Self::arm_of);
        if on.is_none() || on == arm {
            1.
        } else {
            1. - (1. - BACK) * self.back.part()
        }
    }

    fn shelf(&self, spot: Spot) -> Shelf {
        Shelf {
            over: self.over == Some(spot),
            focused: self.cursor == Some(spot),
            marked: self
                .spot_key(spot)
                .is_some_and(|k| self.marked.contains(&k)),
        }
    }

    /// The mark beside a place of the subject's own, such as its channel.
    fn place_icon(&self, part: usize, dark: bool) -> Option<Arc<RenderImage>> {
        let about = &self.now.as_ref()?.story.about;
        let place = about.places.get(part.checked_sub(about.parts.len())?)?;
        self.site_icon(&place.url, None, dark)
    }

    fn load_icon(&mut self, icon: &Url, cx: &mut Context<Self>) {
        if self.reads.ready(icon).is_some() {
            self.reads.show(icon);
            return;
        }
        let icon = Found {
            url: icon.clone(),
            width: None,
            height: None,
            shape: None,
        };
        self.load(&icon, reads::ICON, cx);
    }

    /// One thing found, in the shape its topic asks for.
    fn face(
        &mut self,
        arm: usize,
        i: usize,
        size: Point,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, SharedString, bool)> {
        let topic = self.laid.arms[arm].topic;
        let entry = self.entry(arm, i)?;
        let fits = self.fits(topic, entry);
        let entry_id_key = key(&entry.id);
        let entry_waiting = entry.waiting;
        let entry_icon = entry.icon.clone();
        let first = i == 0;
        let wide = match topic {
            // As large as it may become.
            Topic::Pictures => size.x.max(map::COLUMN),
            Topic::Products => size.x,
            Topic::Views | Topic::Videos if first => size.x,
            _ => 120.,
        };
        let picture = if reads::shows_picture(topic) {
            match self.still(entry_id_key, entry_waiting, wide, &sight.look, cx) {
                Still::None if topic == Topic::Videos => Still::Coming,
                still => still,
            }
        } else {
            Still::None
        };
        if let Some(icon) = entry_icon.as_ref()
            && !matches!(
                topic,
                Topic::Pictures | Topic::Picks | Topic::Leaders | Topic::Shops | Topic::Figures
            )
        {
            self.load_icon(icon, cx);
        }
        let e = self.entry(arm, i)?;
        let shelf = self.shelf(Spot::Cell(arm, i));
        let scale = sight.scale;
        let dark = sight.look.is_dark();
        let source = |end: SharedString| Source {
            icon: e
                .url
                .as_ref()
                .filter(|_| e.source.is_some())
                .and_then(|u| self.site_icon(u, e.icon.as_ref(), dark)),
            name: e.source.clone().unwrap_or_default().into(),
            end,
        };
        let when = || -> SharedString {
            if topic == Topic::Videos {
                match (e.when.as_deref(), e.views.as_deref()) {
                    (Some(a), Some(b)) => format!("{a} · {b}").into(),
                    (Some(a), None) => a.to_owned().into(),
                    (None, Some(b)) => b.to_owned().into(),
                    (None, None) => SharedString::default(),
                }
            } else if topic == Topic::Views {
                use std::fmt::Write;
                let mut out = String::new();
                if let Some(price) = &e.price {
                    out.push_str(&zephium_search::price(price));
                }
                if let Some((r, _)) = e.rating {
                    if !out.is_empty() {
                        out.push_str(" · ");
                    }
                    let _ = write!(out, "{}.{} of 5", r / 10, r % 10);
                }
                if let Some(w) = &e.when {
                    if !out.is_empty() {
                        out.push_str(" · ");
                    }
                    out.push_str(w);
                }
                out.into()
            } else {
                e.when.clone().unwrap_or_default().into()
            }
        };
        let price = || -> SharedString {
            e.price
                .as_ref()
                .map(zephium_search::price)
                .unwrap_or_default()
                .into()
        };
        let title: SharedString = e.title.clone().into();
        let name = if self.laid.arms[arm].topic == Topic::Videos
            && let Some(seconds) = e.seconds
        {
            format!("{}, {}", e.title, clock(seconds)).into()
        } else {
            title.clone()
        };
        let face = match topic {
            Topic::News | Topic::Filings | Topic::Money => Line {
                when: e
                    .when
                    .as_deref()
                    .map(zephium_search::when_short)
                    .unwrap_or_default()
                    .into(),
                title,
                source: source(SharedString::default()),
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Discussions => {
                let said = e.text.is_some();
                let words: SharedString = if let Some(text) = &e.text {
                    text.clone().into()
                } else {
                    title
                };
                Remark {
                    words,
                    said,
                    source: source(when()),
                    shelf,
                    scale,
                }
                .into_any_element()
            }
            Topic::Papers => Paper {
                year: e
                    .when
                    .as_deref()
                    .map(place::year)
                    .unwrap_or_default(),
                title,
                claim: e.text.clone().unwrap_or_default().into(),
                source: source(SharedString::default()),
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Pictures => Plate {
                title: e
                    .url
                    .as_ref()
                    .and_then(|u| u.host_str())
                    .map(|host| host.trim_start_matches("www.").to_owned())
                    .unwrap_or_default()
                    .into(),
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Products => {
                let rated = e.rating.map(|(r, _)| format!("{}.{} of 5", r / 10, r % 10));
                let there = self.laid.arms[arm].slots.len();
                let pictured = self.pictured((0..there).filter_map(|i| self.entry(arm, i)));
                Product {
                    pictured,
                    title: e.short.as_ref().map_or(title, |s| s.clone().into()),
                    price: price(),
                    over: !self.affordable(e),
                    source: source(rated.unwrap_or_default().into()),
                    picture: if pictured { picture } else { Still::None },
                    shelf,
                    scale,
                }
                .into_any_element()
            }
            Topic::Picks | Topic::Leaders => Offer {
                shop: title,
                title: e.text.clone().unwrap_or_default().into(),
                price: price(),
                over: !self.affordable(e),
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Shops => Offer {
                shop: e.source.clone().unwrap_or_default().into(),
                title: e.short.as_ref().map_or(title, |s| s.clone().into()),
                price: price(),
                over: !self.affordable(e),
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Videos if first => Film {
                title,
                length: e.seconds.map(clock).unwrap_or_default().into(),
                source: source(when()),
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Figures => {
                let points: Vec<f32> = e.points.iter().map(|p| p.1).collect();
                let day = |p: Option<&(String, f32)>| -> SharedString {
                    p.and_then(|p| zephium_search::when(&p.0))
                        .unwrap_or_default()
                        .into()
                };
                let change = points.first().zip(points.last()).filter(|(a, _)| **a != 0.);
                Series {
                    name: title,
                    value: points
                        .last()
                        .map(|v| format!("{v} {}", e.unit.as_deref().unwrap_or("")))
                        .unwrap_or_default()
                        .trim()
                        .to_owned()
                        .into(),
                    change: change.map(|(a, b)| {
                        let part = (b - a) / a.abs() * 100.;
                        (format!("{part:+.1}%").into(), part >= 0.)
                    }),
                    from: day(e.points.first()),
                    to: day(e.points.last()),
                    points,
                    small: !first,
                    shelf,
                    scale,
                }
                .into_any_element()
            }
            Topic::Views
            | Topic::Videos
            | Topic::People
            | Topic::Companies
            | Topic::Related
            | Topic::Other => View {
                kind: if topic == Topic::Videos {
                    ViewKind::Video
                } else if first && topic == Topic::Views {
                    ViewKind::Lead
                } else {
                    ViewKind::Row
                },
                title,
                words: e.text.clone().unwrap_or_default().into(),
                source: source(when()),
                length: if topic == Topic::Videos {
                    e.seconds.map(clock).unwrap_or_default().into()
                } else {
                    SharedString::default()
                },
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
        };
        Some((face, name, fits))
    }

    fn draw_past(&self, i: usize, sight: &Sight) -> Option<(Past, SharedString)> {
        let n = self.trail.len();
        let shown = self.past_shown();
        let rest = n > shown + 1;
        let spot = Spot::Past(i);
        let shelf = self.shelf(spot);
        if rest && i == shown {
            let name: SharedString = format!("{} earlier searches", n - shown).into();
            let detail = if self.listed {
                "Fold them"
            } else {
                "Show them"
            };
            return Some((
                Past {
                    name: name.clone(),
                    detail: detail.into(),
                    picture: Still::None,
                    shelf,
                    scale: sight.scale,
                },
                name,
            ));
        }
        let back = if rest && i > shown { i - 1 } else { i };
        let past = self.trail.get(n.checked_sub(back + 1)?)?;
        let count = match past.count {
            1 => "1 result".to_owned(),
            n => format!("{n} results"),
        };
        let detail = if past.search.mode == Mode::Everything {
            count
        } else {
            format!("{}  ·  {count}", past.search.mode.name())
        };
        Some((
            Past {
                name: past.name.clone(),
                detail: detail.into(),
                picture: past.face.and_then(|f| self.reads.face(f)).cloned().map_or(
                    Still::None,
                    |image| Still::Ready {
                        image: if image.size(0).width == image.size(0).height {
                            self.icons.tune(image, sight.look.is_dark())
                        } else {
                            image
                        },
                        ground: None,
                        seen: 1.,
                    },
                ),
                shelf,
                scale: sight.scale,
            },
            past.name.clone(),
        ))
    }

    /// Everything on the map that is in view, the farthest back first.
    fn things(&mut self, sight: &Sight, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = sight.look;
        let scale = sight.scale;
        let mut out = Vec::new();
        for arm in 0..self.laid.arms.len() {
            let Some(head) = self.head(arm).map(|r| self.world(r)) else {
                continue;
            };
            if self.laid.arms[arm].slots.is_empty() {
                continue;
            }
            if sight.seen.overlaps(head) {
                let t = self.arrived(Spot::Cell(arm, 0), &look) * self.light(Some(arm));
                let topic = self.laid.arms[arm].topic;
                let name = if topic == Topic::Views
                    && self.now.as_ref().is_some_and(|n| n.story.about.model)
                {
                    "Reviews"
                } else {
                    topic.name()
                };
                out.push(
                    placed(heading(name, None, &look, scale), sight.at(head))
                        .opacity(t)
                        .into_any_element(),
                );
            }
        }
        let needs = self.laid.map.needs.map(|r| self.world(r));
        if let Some(rect) = needs.filter(|r| sight.seen.overlaps(*r)) {
            let t = self.arrived(Spot::Subject, &look) * self.light(None).max(0.7);
            out.push(
                placed(div(), sight.at(rect))
                    .opacity(t)
                    .child(self.needs(scale, cx))
                    .into_any_element(),
            );
        }
        let spots = self.laid.spots.clone();
        for &(spot, id) in spots.iter() {
            let Some(rect) = self.rect(spot).map(|r| self.world(r)) else {
                continue;
            };
            // A little around it, so a shadow does not end at the window.
            if !sight.seen.overlaps(rect.expand(Point::new(40., 40.))) {
                continue;
            }
            let lit = self.over == Some(spot) || self.cursor == Some(spot);
            let t = self.arrived(spot, &look);
            // The subject is on every path.
            let mut seen = if spot == Spot::Subject {
                t
            } else {
                t * self.light(Self::arm_of(spot))
            };
            let (face, name) = match spot {
                Spot::Subject if self.query_only() => {
                    let Some(now) = &self.now else { continue };
                    let label = zephium_ui::parts::found::say(
                        now.search.query.clone(),
                        zephium_ui::tokens::text::title(),
                        3,
                        look.ink.primary,
                        scale,
                    );
                    out.push(placed(label, sight.at(rect)).opacity(t).into_any_element());
                    continue;
                }
                Spot::Subject => {
                    let Some(now) = &self.now else { continue };
                    let waiting = now.story.about.waiting || now.media_pending;
                    if let Some(icon) = now.story.about.icon.clone() {
                        self.load_icon(&icon, cx);
                    }
                    let still = match self.subject_seen() {
                        Seen::None => Still::None,
                        _ => self.still(key("subject"), waiting, map::SUBJECT, &look, cx),
                    };
                    let weak = cx.weak_entity();
                    let press: Handler = std::rc::Rc::new(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| this.press(Spot::Subject, cx));
                    });
                    let hold = Hold {
                        over: lit,
                        chosen: self.cursor == Some(spot),
                        ..Hold::default()
                    };
                    let Some(card) = self.subject_card(still, press, scale, hold, look.is_dark())
                    else {
                        continue;
                    };
                    let name = card.name.clone();
                    (card.into_any_element(), name)
                }
                Spot::Part(i) => {
                    let Some(part) = self.parts().nth(i) else {
                        continue;
                    };
                    let name: SharedString = part.name.clone().into();
                    let icon = self.place_icon(i, look.is_dark());
                    let row = PartRow {
                        account: self
                            .now
                            .as_ref()
                            .is_some_and(|n| i >= n.story.about.parts.len()),
                        name: name.clone(),
                        icon,
                        lit,
                        focused: self.cursor == Some(spot),
                        scale,
                    };
                    (row.into_any_element(), name)
                }
                Spot::Past(i) => {
                    let Some((past, name)) = self.draw_past(i, sight) else {
                        continue;
                    };
                    (past.into_any_element(), name)
                }
                Spot::More(arm) => {
                    let laid = &self.laid.arms[arm];
                    let words: SharedString = if laid.open {
                        "Fewer".into()
                    } else if laid.slots.is_empty()
                        && matches!(laid.topic, Topic::Pictures | Topic::Videos)
                    {
                        format!("{}, {}", laid.topic.name(), laid.hidden).into()
                    } else if laid.slots.is_empty() {
                        laid.topic.name().into()
                    } else {
                        format!("{} more", laid.hidden).into()
                    };
                    (
                        more(words.clone(), lit, &look, scale).into_any_element(),
                        words,
                    )
                }
                Spot::Cell(arm, i) => {
                    let Some((face, name, fits)) = self.face(arm, i, rect.size, sight, cx) else {
                        continue;
                    };
                    if !fits {
                        seen *= 0.28;
                    }
                    (face, name)
                }
            };
            let mut at = sight.at(rect);
            at.origin.y += RISE * (1. - t) * scale.0;
            let acts = lit
                && self.over == Some(spot)
                && scale.0 > 0.7
                && (spot == Spot::Subject || self.has_page(spot) || self.can_compare(spot));
            out.push(
                self.wire(placed(div(), at), spot, id, name, cx)
                    .opacity(seen)
                    .child(face)
                    .when(acts, |el| el.child(self.actions(spot, id, scale, cx)))
                    .into_any_element(),
            );
        }
        out
    }

    pub(super) fn settle(&mut self, cx: &mut Context<Self>) -> bool {
        // Coalesce all finished reads into a single glide. Drawing can
        // enqueue a fallback, so decide only after the visible items ran.
        if !self.reads.reading()
            && let Some(n) = &mut self.now
            && n.remeasure
            && !n.pinned
            && !n.media_pending
            && !n.looking()
        {
            n.remeasure = false;
            self.lay(cx);
            return true;
        }
        false
    }

    /// Whether anything still comes in, fades or glides.
    fn moving(&mut self, look: &Look) -> bool {
        let pointed = self.over.or(self.cursor);
        let on = pointed.is_some_and(|s| Self::arm_of(s).is_some());
        if on {
            self.path = pointed;
        }
        self.back.turn(on, look.reduce_motion);
        let turning = self.back.step(Instant::now());
        if !turning && !on {
            self.path = None;
        }
        if look.reduce_motion {
            return turning;
        }
        let whole = motion::lead();
        let arriving = self
            .now
            .as_ref()
            .is_some_and(|n| n.born.values().any(|at| at.elapsed() < whole));
        let looking = self.look.is_some() && self.looked.elapsed() < motion::lead();
        self.glides() || turning || arriving || looking || self.reads.arriving(motion::lead())
    }
}

impl Render for SearchLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) && self.cursor.take().is_some() {
            self.look = None;
        }
        let root = div()
            .id(("map", cx.entity_id().as_u64()))
            .track_focus(&self.focus)
            .on_scroll(cx.listener(|this, _, _, _| this.pin()))
            .on_key_down(cx.listener(|this, e, window, cx| {
                if this.focus.is_focused(window) {
                    this.key(e, window, cx);
                }
            }))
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
                    this.choose(carried.spot(), true, Some(world), cx);
                }
            }));
        let (camera, view) = *self.frame.read(cx);
        if self.now.is_none() || view.size.x < 1. {
            return root;
        }
        let look = cx.look();
        let sight = Sight {
            camera,
            view,
            seen: camera.visible(view),
            scale: Scale(camera.zoom()),
            look,
        };
        let canvas = self.canvas.read(cx);
        if let Some(id) = self.card()
            && self.unseen()
            && canvas.entered().is_none()
            && !canvas.travelling()
            && self.subject_in(sight.seen)
            && self.subject().is_some_and(|s| !s.hits().is_empty())
        {
            self.presented.push_front(id);
            self.presented.truncate(256);
        }
        self.read_on(sight.seen, cx);
        self.reads.frame();
        if self.moving(&look) {
            window.request_animation_frame();
        }
        let lines = cables(self.lines(&sight), sight.scale);
        let things = self.things(&sight, cx);
        self.reads.trim(cx);
        let settled = self.settle(cx);
        if settled {
            window.request_animation_frame();
        }
        let complete = !settled
            && !self.reading()
            && self
                .now
                .as_ref()
                .is_some_and(|n| n.state == State::Done && !n.media_pending);
        if complete {
            self.reads.until = None;
        }
        // Measure the frames themselves. Capturing the check's pictures and
        // pausing between them can take longer than the entire search.
        #[cfg(feature = "check-app")]
        if self.subject().is_some_and(|s| !s.hits().is_empty()) {
            self.first_results.get_or_insert_with(Instant::now);
            if complete {
                self.finished_map.get_or_insert_with(Instant::now);
            } else {
                self.finished_map = None;
            }
        }
        root.child(lines)
            .children(things)
            .children(self.panels(view.size, &sight, cx))
    }
}
