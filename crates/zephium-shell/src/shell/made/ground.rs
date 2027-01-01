//! The ground of a map: which part of the world is shown, drawn in our own
//! inks, and where the things on it stand.

use super::*;
use zephium_host::maps::{Atlas, Drawn, Frame, Inks, NameKind};
use zephium_ui::parts::block::{Choice, Duel, Pin, Places, Written};

pub(super) const SIZE: (f32, f32) = (600., 440.);
/// Under what they choose from it is as wide as that, and lower.
const UNDER: f32 = 340.;
/// Room around the outermost of the things.
const EDGE: f32 = 56.;
/// Pixels to a point, sharp a little closer than it stands.
const SHARP: f32 = 2.;

pub(super) struct Ground {
    of: Vec<(f64, f64)>,
    dark: bool,
    frame: Frame,
    still: Still,
    since: Instant,
    names: Vec<Written>,
    draws: Option<gpui::Task<()>>,
}

impl Ground {
    fn came(&mut self, drawn: Option<(Arc<RenderImage>, Vec<Written>)>) {
        (self.since, self.draws) = (Instant::now(), None);
        (self.still, self.names) = match drawn {
            Some((image, names)) => {
                let (ground, seen) = (None, 1.);
                (
                    Still::Ready {
                        image,
                        ground,
                        seen,
                    },
                    names,
                )
            }
            None => (Still::None, vec![]),
        };
    }
}

#[derive(Default)]
pub(super) struct Grounds {
    pub atlas: Option<Arc<Atlas>>,
    all: HashMap<String, Ground>,
}

fn inks(cx: &App) -> Inks {
    let map = cx.look().map;
    let ink = |colour: gpui::Hsla| {
        let c = gpui::Rgba::from(colour);
        [c.r, c.g, c.b, c.a].map(|part| (part * 255.).round() as u8)
    };
    Inks {
        land: ink(map.land),
        water: ink(map.water),
        green: ink(map.green),
        built: ink(map.built),
        road: ink(map.road),
        main_road: ink(map.main_road),
        rail: ink(map.rail),
        edge: ink(map.edge),
    }
}

fn still(drawn: Drawn) -> Option<(Arc<RenderImage>, Vec<Written>)> {
    let pixels = image::RgbaImage::from_raw(drawn.wide, drawn.high, drawn.rgba)?;
    // What runs along a slanting street can't be written level.
    let level =
        |name: &zephium_host::maps::Name| name.kind != NameKind::Street || name.angle.abs() < 6.;
    let names = drawn.names.into_iter().filter(level);
    let names = names.map(|name| Written {
        at: name.at,
        says: name.text.into(),
        town: name.kind == NameKind::Town,
    });
    Some((Arc::new(crate::media::render(pixels)), names.collect()))
}

impl Grounds {
    pub fn arriving(&self) -> bool {
        self.all
            .values()
            .any(|g| matches!(g.still, Still::Ready { .. }) && g.since.elapsed() < motion::open())
    }

    pub fn drop_all(&mut self, cx: &mut Context<MadeView>) {
        for (_, old) in self.all.drain() {
            if let Still::Ready { image, .. } = old.still {
                cx.drop_image(image, None);
            }
        }
    }
}

/// How large the streets around one place are drawn, and how far from it they
/// go, in degrees: as far as one walks in a few minutes.
const ROUND: (f32, f32) = (420., 320.);
const NEAR: f64 = 0.008;
/// A dot where it is, and its rim.
const DOT: f32 = 6.;
const RIM: f32 = 3.;

/// A dot in the middle of a piece of map.
fn dotted(image: &mut image::RgbaImage, [ink, rim]: [[u8; 4]; 2]) {
    let middle = (image.width() as f32 / 2., image.height() as f32 / 2.);
    let most = (DOT + RIM) * SHARP;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let far = (x as f32 + 0.5 - middle.0).hypot(y as f32 + 0.5 - middle.1);
        if far > most + 1. {
            continue;
        }
        let over = |colour: [u8; 4], part: f32, pixel: &mut image::Rgba<u8>| {
            let part = part.clamp(0., 1.);
            for (under, on) in pixel.0.iter_mut().zip(colour).take(3) {
                *under = (f32::from(*under) * (1. - part) + f32::from(on) * part) as u8;
            }
        };
        over(rim, most - far + 0.5, pixel);
        over(ink, DOT * SHARP - far + 0.5, pixel);
    }
}

impl MadeView {
    pub(super) fn has_maps(&self) -> bool {
        self.grounds.atlas.is_some()
    }

    /// The streets around a place, with a dot where it is.
    pub(super) fn around(
        &self,
        at: &[String; 2],
        cx: &App,
    ) -> Option<impl Future<Output = Option<super::looks::Ready>> + 'static> {
        let atlas = self.grounds.atlas.clone()?;
        let [lat, lon] = at.each_ref().map(|part| part.parse::<f64>());
        let (lat, lon) = (lat.ok()?, lon.ok()?);
        let corners = [(lat - NEAR, lon), (lat + NEAR, lon)];
        let frame = Frame::around(&corners, ROUND.0, ROUND.1, 0.);
        let look = cx.look();
        let colours = [look.ink.primary, look.tone.overlay].map(|colour| {
            let c = gpui::Rgba::from(colour);
            [c.r, c.g, c.b, c.a].map(|part| (part * 255.).round() as u8)
        });
        let (inks, language) = (inks(cx), self.language.clone());
        Some(super::looks::beside(Duration::from_secs(9), async move {
            let drawn = atlas.draw(&frame, &inks, SHARP, &language).await?;
            let drawn = tokio::task::spawn_blocking(move || {
                let mut pixels = image::RgbaImage::from_raw(drawn.wide, drawn.high, drawn.rgba)?;
                dotted(&mut pixels, colours);
                let image = Arc::new(crate::media::render(pixels));
                Some(super::looks::drawn(image))
            });
            drawn.await.ok()?
        }))
    }

    /// Has the ground of a map drawn, once everything on it is known.
    pub(super) fn prepare(&mut self, made: &Made, cx: &mut Context<Self>) {
        let Some((mut ground, atlas)) = self.wanted(made, cx) else {
            return;
        };
        let (frame, inks, id) = (ground.frame, inks(cx), made.id.clone());
        let language = self.language.clone();
        ground.draws = Some(cx.spawn(async move |this, cx| {
            let time = Duration::from_secs(9);
            let drawn = super::looks::beside(time, async move {
                let drawn = atlas.draw(&frame, &inks, SHARP, &language).await?;
                tokio::task::spawn_blocking(move || still(drawn))
                    .await
                    .ok()?
            });
            let drawn = drawn.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(ground) = this.grounds.all.get_mut(&id) {
                    ground.came(drawn);
                }
                cx.notify();
            });
        }));
        self.keep(&made.id, ground, cx);
    }

    /// The ground to be drawn, unless it is there already.
    fn wanted(&self, made: &Made, cx: &App) -> Option<(Ground, Arc<Atlas>)> {
        let places = self.board().places(made);
        if places.iter().any(|p| p.comes) || !self.seen.near {
            return None;
        }
        let of: Vec<_> = places.iter().filter_map(|p| p.at).collect();
        let dark = cx.look().is_dark();
        let same = |g: &Ground| g.of == of && g.dark == dark;
        if of.is_empty() || self.grounds.all.get(&made.id).is_some_and(same) {
            return None;
        }
        let (wide, high) = self.map_size(made);
        let ground = Ground {
            frame: Frame::around(&of, wide, high, EDGE),
            of,
            dark,
            still: Still::Coming,
            since: Instant::now(),
            names: vec![],
            draws: None,
        };
        Some((ground, self.grounds.atlas.clone()?))
    }

    fn keep(&mut self, id: &str, ground: Ground, cx: &mut Context<Self>) {
        let old = self.grounds.all.insert(id.to_owned(), ground);
        if let Some(Still::Ready { image, .. }) = old.map(|old| old.still) {
            cx.drop_image(image, None);
        }
    }

    /// Draws the maps at once, for pictures of them.
    #[cfg(test)]
    pub fn draw_maps(&mut self, cx: &mut Context<Self>) {
        for made in self.made.clone() {
            let Some((mut ground, atlas)) = self.wanted(&made, cx) else {
                continue;
            };
            let (frame, inks) = (ground.frame, inks(cx));
            let drawn = atlas.draw(&frame, &inks, SHARP, &self.language);
            let drawn = tokio::runtime::Handle::current().block_on(drawn);
            ground.came(drawn.and_then(still));
            ground.since = Instant::now() - motion::open();
            self.keep(&made.id, ground, cx);
        }
        self.dark = cx.look().is_dark();
        let all = self.made.iter().flat_map(|made| self.seen_things(made));
        let all: Vec<_> = all.flat_map(|(list, _)| list).collect();
        for from in all {
            let super::looks::From::Around { at, .. } = &from else {
                continue;
            };
            let drawn = self.around(at, cx);
            let drawn = drawn.and_then(|drawn| tokio::runtime::Handle::current().block_on(drawn));
            self.looks.stand(from, drawn);
        }
        self.laid = self.places(cx);
    }

    /// One of places they choose from is read with them, so the two are of one
    /// width.
    fn map_size(&self, made: &Made) -> (f32, f32) {
        let What::Map(map) = &made.what else {
            return SIZE;
        };
        let wide = map.shows.iter().find_map(|id| {
            let of = self.board().block(id)?;
            let wide = match &of.what {
                What::Choose(_) => Choice::WIDE,
                What::Compare(compare) if compare.items.len() == 2 => Duel::WIDE,
                _ => return None,
            };
            Some(wide * self.by(of))
        });
        wide.map_or(SIZE, |wide| (wide, UNDER))
    }

    /// Whether there is anything to show a map of. One without its ground or
    /// without a place on it is not there at all.
    pub(super) fn mapped(&self, made: &Made) -> bool {
        let places = self.board().places(made);
        let some = places.iter().any(|p| p.comes || p.at.is_some());
        let ground = self.grounds.all.get(&made.id);
        let gone = ground.is_some_and(|g| matches!(g.still, Still::None));
        some && !gone && self.grounds.atlas.is_some()
    }

    pub(super) fn map(
        &self,
        made: &Made,
        name: SharedString,
        stills: &[Still],
        does: Option<Does>,
        s: Scale,
    ) -> Places {
        let board = self.board();
        let places = board.places(made);
        let (wide, high) = self.map_size(made);
        let ground = self.grounds.all.get(&made.id);
        let named = places.iter().all(|p| board.price(&p.item).text().is_none());
        let shows = match &made.what {
            What::Map(map) => map.shows.as_slice(),
            _ => &[],
        };
        let pin = |(part, place): (usize, &blocks::Place)| {
            let at = ground?.frame.place(place.at?);
            let price = board.price(&place.item);
            let theirs = board.theirs(&price);
            let price = theirs.as_deref().or(price.text());
            // One that is among the places they choose from, or the one they
            // have to get to from each of them.
            let reach = place.number.is_none() && place.block == made.id && !shows.is_empty();
            let says = match (place.number, price) {
                (Some(n), _) => (n + 1).to_string(),
                (None, Some(price)) => zephium_host::cards::runs::regional(price).to_string(),
                (None, None) if named || reach => {
                    let name = place.item.name.split([',', '(']).next();
                    name.unwrap_or_default().trim().to_owned()
                }
                (None, None) => String::new(),
            };
            Some(Pin {
                at,
                says: says.into(),
                name: place.item.name.clone().into(),
                picture: stills.get(part).cloned().unwrap_or(Still::None),
                numbered: place.number.is_some(),
                strong: place.taken,
                reach,
                part,
            })
        };
        let pins: Vec<_> = places.iter().enumerate().filter_map(pin).collect();
        let still = ground.map_or(Still::Coming, |g| match &g.still {
            Still::Ready { image, ground, .. } => Still::Ready {
                image: image.clone(),
                ground: *ground,
                seen: (g.since.elapsed().as_secs_f32() / motion::open().as_secs_f32()).min(1.),
            },
            other => other.clone(),
        });
        let shown = matches!(still, Still::Ready { .. });
        Places {
            name,
            pins: if shown { pins } else { vec![] },
            names: ground.map_or(vec![], |g| g.names.clone()),
            ground: still,
            wide,
            high,
            credit: if shown {
                "© OpenStreetMap, OpenMapTiles"
            } else {
                ""
            }
            .into(),
            does,
            scale: s,
        }
    }
}
