//! Draws the map over the canvas, at the canvas's place and size.

use super::reads::Seen;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, point, px, AnyElement, AppContext as _, Div, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, Role, Stateful, StatefulInteractiveElement as _, Styled, Window,
};
use url::Url;
use zephium_canvas::model::{search as map, Camera};
use zephium_search::{Entry, Picture as Found};
use zephium_ui::material::mix;
use zephium_ui::movement::arrival;
use zephium_ui::parts::card::Hold;
use zephium_ui::parts::found::{
    cables, heading, more, Cable, Film, Line, Offer, Paper, PartRow, Past, Plate, Product, Remark,
    Scale, Series, Shelf, Source, Still, View, ViewKind,
};
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, Handler};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, space, ActiveLook, Look};

/// How much of what is not pointed at is left.
const BACK: f32 = 0.42;
/// How far something comes up as it arrives.
const RISE: f32 = 10.;

/// Something carried off the map.
pub(super) struct Carried {
    spot: Spot,
    card: Option<CardId>,
}

struct CarriedName(SharedString);

impl Render for CarriedName {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        zephium_ui::parts::card::piece(
            Hold {
                lift: 1.,
                ..Hold::default()
            },
            &look,
        )
        .px(space::s12())
        .py(space::s8())
        .max_w(zephium_ui::tokens::size::sidebar())
        .child(zephium_ui::parts::found::say(
            self.0.clone(),
            zephium_ui::tokens::text::label(),
            1,
            look.ink.primary,
            Scale(1.),
        ))
    }
}

/// How the canvas lies under the window in this frame.
struct Sight {
    camera: Camera,
    view: Rect,
    seen: Rect,
    scale: Scale,
    look: Look,
}

impl Sight {
    fn at(&self, world: Rect) -> Rect {
        let r = self.camera.project(world, self.view);
        r.translated(Point::default() - self.view.origin)
    }
    fn point(&self, world: Point) -> gpui::Point<Pixels> {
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

fn clock(seconds: u32) -> String {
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
        candidates: &[Found],
        waiting: bool,
        wide: f32,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Still {
        match self.reads.look(key, candidates, waiting) {
            Seen::None => Still::None,
            Seen::Coming => {
                self.load(candidates, (wide * 2.) as u32, cx);
                Still::Coming
            }
            Seen::Ready(url) => {
                self.reads.show(key, &url);
                let Some((image, ground, at)) = self.reads.ready(&url) else {
                    return Still::Coming;
                };
                let seen = if look.reduce_motion {
                    1.
                } else {
                    arrival(
                        at.elapsed().as_secs_f32() / motion::fold().as_secs_f32(),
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
    fn arrived(&self, spot: Spot, look: &Look) -> f32 {
        if look.reduce_motion {
            return 1.;
        }
        let born = self
            .spot_key(spot)
            .and_then(|k| self.now.as_ref()?.born.get(&k));
        let after = match spot {
            Spot::Cell(_, i) | Spot::Part(i) => i.min(6) as f32 * 0.12,
            _ => 0.,
        };
        born.map_or(1., |at| {
            let t = at.elapsed().as_secs_f32() / motion::fold().as_secs_f32();
            arrival((t - after).clamp(0., 1.), 0.)
        })
    }

    fn arm_of(spot: Spot) -> Option<usize> {
        match spot {
            Spot::Cell(arm, _) | Spot::More(arm) => Some(arm),
            _ => None,
        }
    }

    /// How bright an arm is while something is pointed at.
    fn light(&self, arm: Option<usize>) -> f32 {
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

    /// Everything that can be done with a thing by pointing at it.
    fn wire(&self, el: Div, spot: Spot, name: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = self.spot_key(spot).unwrap_or_default();
        let title: SharedString = name.to_owned().into();
        let carried = Carried {
            spot,
            card: self.card(),
        };
        el.id(("found", key))
            .role(match spot {
                Spot::More(_) | Spot::Past(_) => Role::Button,
                _ => Role::Link,
            })
            .aria_label(title.clone())
            .cursor_pointer()
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                let next = inside.then_some(spot);
                if this.over != next && (*inside || this.over == Some(spot)) {
                    this.over = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                let keys = e.modifiers();
                if keys.shift || keys.secondary(cx) {
                    this.mark(spot, cx);
                } else {
                    this.press(spot, cx);
                }
            }))
            .when(
                matches!(spot, Spot::Subject | Spot::Part(_) | Spot::Cell(..)),
                |el| {
                    el.on_drag(carried, move |_, _, _, cx| {
                        cx.new(|_| CarriedName(title.clone()))
                    })
                },
            )
    }

    /// The mark beside a place of the subject's own, such as its channel.
    /// Either all of them have one or none shows it.
    fn place_icon(&self, part: usize, dark: bool) -> Option<Arc<RenderImage>> {
        let about = &self.now.as_ref()?.story.about;
        let mark = |p: &zephium_search::Part| self.site_icon(&p.url, None, dark);
        let place = about.places.get(part.checked_sub(about.parts.len())?)?;
        about
            .places
            .iter()
            .all(|p| mark(p).is_some())
            .then(|| mark(place))?
    }

    fn source(&mut self, e: &Entry, end: SharedString, cx: &mut Context<Self>) -> Source {
        if let Some(icon) = &e.icon {
            self.load_icon(icon, cx);
        }
        let dark = cx.look().is_dark();
        Source {
            icon: e
                .url
                .as_ref()
                .filter(|_| e.source.is_some())
                .and_then(|u| self.site_icon(u, e.icon.as_ref(), dark)),
            name: e.source.clone().unwrap_or_default().into(),
            end,
        }
    }

    fn load_icon(&mut self, icon: &Url, cx: &mut Context<Self>) {
        let icon = Found {
            url: icon.clone(),
            width: None,
            height: None,
            shape: None,
        };
        self.load(std::slice::from_ref(&icon), reads::ICON, cx);
        if self.reads.ready(&icon.url).is_some() {
            self.reads.show(key(icon.url.as_str()), &icon.url);
        }
    }

    /// One thing found, in the shape its topic asks for.
    fn face(
        &mut self,
        arm: usize,
        i: usize,
        e: &Entry,
        size: Point,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let topic = self.laid.arms[arm].topic;
        let shelf = self.shelf(Spot::Cell(arm, i));
        let scale = sight.scale;
        let first = i == 0;
        let wide = match topic {
            Topic::Pictures | Topic::Products => size.x,
            Topic::Views | Topic::Videos if first => size.x,
            _ => 120.,
        };
        let shows = !matches!(
            topic,
            Topic::News | Topic::Filings | Topic::Papers | Topic::Discussions | Topic::Figures
        );
        let picture = if shows {
            self.still(key(&e.id), &e.pictures, e.waiting, wide, &sight.look, cx)
        } else {
            Still::None
        };
        let when: SharedString = e.when.clone().unwrap_or_default().into();
        let title: SharedString = e.title.clone().into();
        let words: SharedString = e.text.clone().unwrap_or_default().into();
        let price: SharedString = e
            .price
            .as_ref()
            .map(zephium_search::price)
            .unwrap_or_default()
            .into();
        let length: SharedString = e.seconds.map(clock).unwrap_or_default().into();
        match topic {
            Topic::News | Topic::Filings => Line {
                when: zephium_search::when_short(&when).into(),
                title,
                source: self.source(e, "".into(), cx),
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Discussions => {
                let said = e.text.is_some();
                Remark {
                    words: if said { words } else { title },
                    said,
                    source: self.source(e, when, cx),
                    shelf,
                    scale,
                }
                .into_any_element()
            }
            Topic::Papers => Paper {
                year: place::year(&when),
                title,
                claim: words,
                source: self.source(e, "".into(), cx),
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Pictures => Plate {
                title,
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Products => {
                let rated = e.rating.map(|(r, _)| format!("{}.{} of 5", r / 10, r % 10));
                let there = self.laid.arms[arm].slots.len();
                let pictured = (0..there)
                    .filter_map(|i| self.entry(arm, i))
                    .any(|e| self.entry_seen(e) != Seen::None);
                Product {
                    pictured,
                    title,
                    price,
                    source: self.source(e, rated.unwrap_or_default().into(), cx),
                    picture,
                    shelf,
                    scale,
                }
                .into_any_element()
            }
            Topic::Shops => Offer {
                shop: e.source.clone().unwrap_or_default().into(),
                title,
                price,
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
            Topic::Videos if first => Film {
                title,
                length,
                source: self.source(e, when, cx),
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
                kind: if first && topic == Topic::Views {
                    ViewKind::Lead
                } else {
                    ViewKind::Row
                },
                title,
                words,
                source: self.source(e, if topic == Topic::Videos { length } else { when }, cx),
                picture,
                shelf,
                scale,
            }
            .into_any_element(),
        }
    }

    /// What it costs is over what may be spent.
    fn too_dear(&self, e: &Entry) -> bool {
        let price = e.price.as_ref().and_then(|p| p.amount.parse::<f32>().ok());
        self.budget.zip(price).is_some_and(|(most, p)| p > most)
    }

    /// Keeps and marks what the pointer is on, for a hand on the mouse.
    fn actions(&self, spot: Spot, cx: &mut Context<Self>) -> Div {
        let button = |id, sign, name: &'static str, keys: &'static str| {
            Button::icon(id, sign, name)
                .kind(ButtonKind::Usual)
                .size(ButtonSize::Small)
                .help_keys(keys)
        };
        let act = |act: fn(&mut Self, Spot, &mut Context<Self>)| {
            let weak = cx.weak_entity();
            move |_: &mut Window, cx: &mut gpui::App| {
                // What lies under the button keeps its own press.
                cx.stop_propagation();
                let _ = weak.update(cx, |this, cx| act(this, spot, cx));
            }
        };
        div()
            .absolute()
            .top(space::s4())
            .right(space::s4())
            .flex()
            .gap(space::s4())
            .child(
                button("look-at", Sign::Open, "Look without opening", "Space")
                    .on_press(act(|this, spot, cx| this.peek(spot, cx))),
            )
            .child(
                button("keep", Sign::Add, "Keep in the workspace", "K")
                    .on_press(act(|this, spot, cx| this.choose(spot, true, None, cx))),
            )
            .when(matches!(spot, Spot::Cell(..)), |el| {
                el.child(
                    button("mark", Sign::Split, "Compare", "C")
                        .on_press(act(|this, spot, cx| this.mark(spot, cx))),
                )
            })
    }

    /// The lines of the map, the pointed one bright and over the others.
    fn lines(&self, sight: &Sight) -> Vec<Cable> {
        let look = &sight.look;
        let on = self.path.and_then(Self::arm_of);
        let map = &self.laid.map;
        // Solid, so lines that share a way do not add up.
        let solid = |ink: gpui::Hsla| look.tone.well.blend(ink);
        let link = solid(look.link);
        let mut out: Vec<(bool, Cable)> = Vec::new();
        let on_screen = |points: &[Point]| {
            points
                .iter()
                .map(|p| {
                    sight.point(
                        self.world(Rect {
                            origin: *p,
                            size: Point::default(),
                        })
                        .origin,
                    )
                })
                .collect::<Vec<_>>()
        };
        for (a, arm) in map.arms.iter().enumerate() {
            let t = self.arrived(Spot::Cell(a, 0), look);
            let Some(head) = self.head(a) else { continue };
            let off = head.origin.y - arm.head.origin.y;
            let mut points = arm.cable.clone();
            // Its end follows the heading while that glides.
            if points.len() > 2 {
                for p in points.iter_mut().rev().take(2) {
                    p.y += off;
                }
            }
            let bright = on == Some(a);
            let ink = if bright {
                mix(link, solid(look.ink.secondary), self.back.part())
            } else {
                let rest = if on.is_some() {
                    self.light(Some(a))
                } else {
                    1.
                };
                solid(look.link.opacity(rest * t))
            };
            out.push((
                bright,
                Cable {
                    points: on_screen(&points),
                    ink,
                    dot: true,
                },
            ));
        }
        out.sort_by_key(|(bright, _)| *bright);
        let quiet = |points: Vec<gpui::Point<Pixels>>| Cable {
            points,
            ink: link,
            dot: false,
        };
        let mut all: Vec<Cable> = Vec::new();
        if let Some((top, end)) = map.stem {
            // Down along the parts, and over to each row of them.
            let left = map.parts[0].origin.x;
            for rect in map.parts.iter().filter(|r| r.origin.x == left) {
                let at = Point::new(top.x, rect.center().y);
                let over = Point::new(left - 2., at.y);
                all.push(quiet(on_screen(&if at.y == end.y {
                    vec![top, at, over]
                } else {
                    vec![at, over]
                })));
            }
        }
        all.extend(
            map.past
                .iter()
                .filter(|p| p.1.len() > 1)
                .map(|(_, c)| quiet(on_screen(c))),
        );
        all.extend(out.into_iter().map(|(_, cable)| cable));
        // Cards kept from the map stay tied to what they came from.
        for (key, card) in &self.pulled {
            if let Some(from) = self.slot_of(*key) {
                all.push(Cable {
                    points: tie(sight.at(from), sight.at(*card))
                        .into_iter()
                        .map(|p| point(px(p.x), px(p.y)))
                        .collect(),
                    ink: link,
                    dot: true,
                });
            }
        }
        all
    }

    fn draw_past(&self, i: usize, sight: &Sight) -> Option<(Past, String)> {
        let n = self.trail.len();
        let shown = self.past_shown();
        let rest = n > shown + 1;
        let spot = Spot::Past(i);
        let shelf = self.shelf(spot);
        if rest && i == shown {
            let name = format!("{} earlier searches", n - shown);
            let detail = if self.listed {
                "Fold them"
            } else {
                "Show them"
            };
            return Some((
                Past {
                    name: name.clone().into(),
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
                picture: past.face.clone().map_or(Still::None, |image| Still::Ready {
                    image,
                    ground: None,
                    seen: 1.,
                }),
                shelf,
                scale: sight.scale,
            },
            past.name.to_string(),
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
            if sight.seen.overlaps(head) {
                let t = self.arrived(Spot::Cell(arm, 0), &look) * self.light(Some(arm));
                let name = self.laid.arms[arm].topic.name();
                out.push(
                    placed(heading(name, None, &look, scale), sight.at(head))
                        .opacity(t)
                        .into_any_element(),
                );
            }
        }
        for spot in self.spots() {
            let Some(rect) = self.rect(spot).map(|r| self.world(r)) else {
                continue;
            };
            // A little around it, so a shadow does not end at the window.
            if !sight.seen.overlaps(rect.expand(Point::new(40., 40.))) {
                continue;
            }
            let lit = self.over == Some(spot) || self.cursor == Some(spot);
            let t = self.arrived(spot, &look);
            let mut seen = t * self.light(Self::arm_of(spot));
            let (face, name) = match spot {
                Spot::Subject => {
                    let Some(about) = self.now.as_ref().map(|n| n.story.about.clone()) else {
                        continue;
                    };
                    if let Some(icon) = &about.icon {
                        self.load_icon(icon, cx);
                    }
                    let still = match self.subject_seen() {
                        Seen::None => Still::None,
                        _ => self.still(
                            key("subject"),
                            &about.pictures,
                            about.waiting,
                            map::SUBJECT,
                            &look,
                            cx,
                        ),
                    };
                    let press = |again: bool| -> Handler {
                        let weak = cx.weak_entity();
                        std::rc::Rc::new(move |_, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if again {
                                    if let Some(now) = &this.now {
                                        cx.emit(Again(now.search.clone()));
                                    }
                                } else {
                                    this.choose(Spot::Subject, false, None, cx);
                                }
                            });
                        })
                    };
                    let hold = Hold {
                        over: lit,
                        chosen: self.cursor == Some(spot),
                        ..Hold::default()
                    };
                    let Some(card) = self.subject_card(still, press, scale, hold, look.is_dark())
                    else {
                        continue;
                    };
                    (card.into_any_element(), about.name)
                }
                Spot::Part(i) => {
                    let Some(part) = self.parts().nth(i).cloned() else {
                        continue;
                    };
                    let icon = self.place_icon(i, look.is_dark());
                    let row = PartRow {
                        name: part.name.clone().into(),
                        icon,
                        lit,
                        focused: self.cursor == Some(spot),
                        scale,
                    };
                    (row.into_any_element(), part.name)
                }
                Spot::Past(i) => {
                    let Some((past, name)) = self.draw_past(i, sight) else {
                        continue;
                    };
                    (past.into_any_element(), name)
                }
                Spot::More(arm) => {
                    let laid = &self.laid.arms[arm];
                    let words = if laid.open {
                        "Fewer".to_owned()
                    } else {
                        match (laid.topic, laid.hidden) {
                            (Topic::Other, 1) => "1 page about something else".into(),
                            (Topic::Other, n) => format!("{n} pages about something else"),
                            (_, n) => format!("{n} more"),
                        }
                    };
                    (
                        more(words.clone(), lit, &look, scale).into_any_element(),
                        words,
                    )
                }
                Spot::Cell(arm, i) => {
                    let Some(entry) = self.entry(arm, i).cloned() else {
                        continue;
                    };
                    if self.too_dear(&entry) {
                        seen *= 0.28;
                    }
                    let face = self.face(arm, i, &entry, rect.size, sight, cx);
                    (face, entry.title)
                }
            };
            let mut at = sight.at(rect);
            at.origin.y += RISE * (1. - t) * scale.0;
            let acts = lit
                && self.over == Some(spot)
                && scale.0 > 0.7
                && matches!(spot, Spot::Subject | Spot::Cell(..));
            out.push(
                self.wire(placed(div(), at), spot, &name, cx)
                    .opacity(seen)
                    .child(face)
                    .when(acts, |el| el.child(self.actions(spot, cx)))
                    .into_any_element(),
            );
        }
        out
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
        // The last of a group starts a little after the first.
        let whole = motion::fold() * 2;
        let arriving = self
            .now
            .as_ref()
            .is_some_and(|n| n.born.values().any(|at| at.elapsed() < whole));
        self.glides() || turning || arriving || self.reads.arriving(motion::fold())
    }
}

/// A right-angled way from one thing to another, leaving and arriving at the
/// sides that face each other.
fn tie(a: Rect, b: Rect) -> Vec<Point> {
    let (from, to) = (a.center(), b.center());
    if b.end().y <= a.origin.y || b.origin.y >= a.end().y {
        let down = b.origin.y >= a.end().y;
        let y0 = if down { a.end().y } else { a.origin.y };
        let y1 = if down { b.origin.y } else { b.end().y };
        let middle = (y0 + y1) / 2.;
        vec![
            Point::new(from.x, y0),
            Point::new(from.x, middle),
            Point::new(to.x, middle),
            Point::new(to.x, y1),
        ]
    } else {
        let right = b.origin.x >= a.end().x;
        let x0 = if right { a.end().x } else { a.origin.x };
        let x1 = if right { b.origin.x } else { b.end().x };
        let middle = (x0 + x1) / 2.;
        vec![
            Point::new(x0, from.y),
            Point::new(middle, from.y),
            Point::new(middle, to.y),
            Point::new(x1, to.y),
        ]
    }
}

impl Render for SearchLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) && self.cursor.take().is_some() {
            self.look = None;
        }
        let root = div()
            .id("map")
            .track_focus(&self.focus)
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
                if carried.card == this.card() {
                    let at = window.mouse_position();
                    let canvas = this.canvas.read(cx);
                    let at = Point::new(at.x.into(), at.y.into());
                    let world = canvas.camera().world(at, canvas.viewport());
                    this.choose(carried.spot, true, Some(world), cx);
                }
            }));
        let (camera, view) = {
            let canvas = self.canvas.read(cx);
            (canvas.camera(), canvas.viewport())
        };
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
        self.reads.frame();
        if self.moving(&look) {
            window.request_animation_frame();
        }
        let lines = cables(self.lines(&sight), sight.scale);
        let things = self.things(&sight, cx);
        root.child(lines)
            .children(things)
            .children(self.panels(view.size, cx))
    }
}
