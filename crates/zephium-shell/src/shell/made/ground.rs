//! The ground of a map: which part of the world is shown, drawn in our own
//! inks, and where the things on it stand.

use super::*;
use zephium_host::maps::{Atlas, Drawn, Frame, Inks, NameKind};
use zephium_ui::parts::block::{Pin, Places, Written};

pub(super) const SIZE: (f32, f32) = (600., 440.);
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

impl MadeView {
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
        let ground = Ground {
            frame: Frame::around(&of, SIZE.0, SIZE.1, EDGE),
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
        self.laid = self.places(cx);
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
        let places = self.board().places(made);
        let ground = self.grounds.all.get(&made.id);
        let pin = |(part, place): (usize, &blocks::Place)| {
            let at = ground?.frame.place(place.at?);
            let price = self.board().price(&place.item);
            let says = match place.number {
                Some(n) => (n + 1).to_string(),
                None => price.text().map_or(String::new(), |p| {
                    zephium_host::cards::runs::regional(p).to_string()
                }),
            };
            Some(Pin {
                at,
                says: says.into(),
                name: place.item.name.clone().into(),
                picture: stills.get(part).cloned().unwrap_or(Still::None),
                numbered: place.number.is_some(),
                strong: place.taken,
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
            wide: SIZE.0,
            high: SIZE.1,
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
