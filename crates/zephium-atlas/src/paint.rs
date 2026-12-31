//! The style: quiet ground, water, a breath of roads. Each kind of thing is
//! one path over all tiles, so that where tiles overlap nothing is painted
//! twice.

use std::collections::HashMap;

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash,
    Transform,
};

use crate::{
    frame::{At, Frame},
    mvt::{Feature, Layer, Shape, Tile},
    Inks,
};

const MAX_PIXELS: f32 = 4096.0 * 4096.0;
/// Buildings show only this close.
const BUILT_ZOOM: f32 = 15.0;
/// Service roads, driveways and footpaths are drawn only where a point covers
/// less ground than this, in metres.
const SMALL_WAYS: f32 = 1.5;
/// Tracks closer together than this, in points, are drawn as one.
const TRACKS_APART: f32 = 14.0;
/// How finely tracks are walked to see which run side by side, in points.
const STEP: f32 = 2.0;

struct Canvas<'a> {
    frame: &'a Frame,
    tiles: &'a [(At, Tile)],
    scale: f32,
    pixmap: Pixmap,
}

impl Canvas<'_> {
    /// Where a tile's point falls in the picture.
    fn pixel(&self, at: At, point: (f32, f32)) -> (f32, f32) {
        let across = f64::from(1u32 << at.z);
        let x = (at.column as f64 + f64::from(point.0)) / across;
        let y = (at.y as f64 + f64::from(point.1)) / across;
        let (x, y) = self.frame.point(x, y);
        (x * self.scale, y * self.scale)
    }

    fn rings(&self, layer: Layer, keep: impl Fn(&Feature) -> bool) -> Option<Path> {
        let mut path = PathBuilder::new();
        for (at, tile) in self.tiles {
            for feature in tile.of(layer) {
                if feature.shape != Shape::Polygon || !keep(feature) {
                    continue;
                }
                for ring in &feature.parts {
                    let Some((first, rest)) = ring.split_first() else {
                        continue;
                    };
                    let (x, y) = self.pixel(*at, *first);
                    path.move_to(x, y);
                    for &point in rest {
                        let (x, y) = self.pixel(*at, point);
                        path.line_to(x, y);
                    }
                    path.close();
                }
            }
        }
        path.finish()
    }

    /// Lines cut at their tile's edge, so that the next tile carries on.
    fn lines(&self, layer: Layer, keep: impl Fn(&Feature) -> bool) -> Option<Path> {
        let mut path = PathBuilder::new();
        for (at, tile) in self.tiles {
            for feature in tile.of(layer) {
                if feature.shape != Shape::Line || !keep(feature) {
                    continue;
                }
                for line in &feature.parts {
                    let mut last = None;
                    for pair in line.windows(2) {
                        let Some((from, to)) = within(pair[0], pair[1]) else {
                            continue;
                        };
                        if last != Some(from) {
                            let (x, y) = self.pixel(*at, from);
                            path.move_to(x, y);
                        }
                        let (x, y) = self.pixel(*at, to);
                        path.line_to(x, y);
                        last = Some(to);
                    }
                }
            }
        }
        path.finish()
    }

    /// The railway as one line: a track that runs beside one already drawn
    /// is left out, so that a yard of them reads as a single quiet line.
    fn tracks(&self, keep: impl Fn(&Feature) -> bool) -> Option<Path> {
        let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
        for (at, tile) in self.tiles {
            for feature in tile.of(Layer::Transportation) {
                if feature.shape != Shape::Line || !keep(feature) {
                    continue;
                }
                for line in &feature.parts {
                    let line = line.iter().map(|&point| self.pixel(*at, point));
                    lines.push(line.collect());
                }
            }
        }
        let length = |line: &[(f32, f32)]| -> f32 {
            line.windows(2)
                .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
                .sum()
        };
        lines.sort_by(|a, b| length(b).total_cmp(&length(a)));
        single(&lines, TRACKS_APART * self.scale, STEP * self.scale, {
            (self.pixmap.width() as f32, self.pixmap.height() as f32)
        })
    }

    fn fill(&mut self, path: Option<Path>, ink: [u8; 4]) {
        if let Some(path) = path {
            self.pixmap.fill_path(
                &path,
                &brush(ink),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// A line `wide` points across, dashed where `dash` says how.
    fn stroke(&mut self, path: Option<Path>, ink: [u8; 4], wide: f32, dash: Option<(f32, f32)>) {
        if let Some(path) = path {
            let stroke = Stroke {
                width: wide * self.scale,
                line_cap: if dash.is_some() {
                    LineCap::Butt
                } else {
                    LineCap::Round
                },
                line_join: LineJoin::Round,
                dash: dash.and_then(|(on, off)| {
                    StrokeDash::new(vec![on * self.scale, off * self.scale], 0.0)
                }),
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &brush(ink), &stroke, Transform::identity(), None);
        }
    }
}

/// A point of laid track and the way it runs there.
type Track = ((f32, f32), (f32, f32));

/// A path of the lines without what runs beside an earlier one of them.
pub(crate) fn single(
    lines: &[Vec<(f32, f32)>],
    apart: f32,
    step: f32,
    (wide, high): (f32, f32),
) -> Option<Path> {
    let cell = |point: (f32, f32)| {
        (
            (point.0 / apart).floor() as i32,
            (point.1 / apart).floor() as i32,
        )
    };
    // Where track has been laid, and which way it runs there.
    let mut laid: HashMap<(i32, i32), Vec<Track>> = HashMap::new();
    let mut path = PathBuilder::new();
    for line in lines {
        let mut new = Vec::new();
        let mut drawing = false;
        for pair in line.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            // What is far off the picture is not walked.
            let off = |a: f32, b: f32, side: f32| a.max(b) < -apart || a.min(b) > side + apart;
            let length = (to.0 - from.0).hypot(to.1 - from.1);
            if length <= 0.0 || off(from.0, to.0, wide) || off(from.1, to.1, high) {
                drawing = false;
                continue;
            }
            let way = ((to.0 - from.0) / length, (to.1 - from.1) / length);
            let steps = (length / step).ceil().min(4096.0) as usize;
            for n in 0..=steps {
                let t = n as f32 / steps as f32;
                let point = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                let (column, row) = cell(point);
                let beside = (-1..=1).any(|dx| {
                    (-1..=1).any(|dy| {
                        laid.get(&(column.saturating_add(dx), row.saturating_add(dy)))
                            .into_iter()
                            .flatten()
                            .any(|&(other, its)| {
                                let off = (point.0 - other.0, point.1 - other.1);
                                let along = off.0 * its.0 + off.1 * its.1;
                                let across = off.0 * its.1 - off.1 * its.0;
                                (way.0 * its.0 + way.1 * its.1).abs() > 0.9
                                    && along.abs() <= step
                                    && across.abs() <= apart
                            })
                    })
                });
                if beside {
                    drawing = false;
                } else {
                    if drawing {
                        path.line_to(point.0, point.1);
                    } else {
                        path.move_to(point.0, point.1);
                        drawing = true;
                    }
                    new.push((cell(point), (point, way)));
                }
            }
        }
        // Only now, so that a line never hides itself.
        for (cell, track) in new {
            laid.entry(cell).or_default().push(track);
        }
    }
    path.finish()
}

/// The part of a segment that lies on the tile itself.
pub(crate) fn within(from: (f32, f32), to: (f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (mut enter, mut leave) = (0.0f32, 1.0f32);
    for (step, room) in [
        (-dx, from.0),
        (dx, 1.0 - from.0),
        (-dy, from.1),
        (dy, 1.0 - from.1),
    ] {
        if step == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if step < 0.0 {
            enter = enter.max(room / step);
        } else {
            leave = leave.min(room / step);
        }
    }
    let at = |t: f32| (from.0 + dx * t, from.1 + dy * t);
    let cut = |t: f32, end: (f32, f32)| if t == 0.0 || t == 1.0 { end } else { at(t) };
    (enter < leave).then(|| (cut(enter, from), cut(leave, to)))
}

fn brush(ink: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(ink[0], ink[1], ink[2], ink[3]);
    paint.anti_alias = true;
    paint
}

/// The ink with this much of its strength.
fn faint(ink: [u8; 4], strength: f32) -> [u8; 4] {
    let alpha = (f32::from(ink[3]) * strength.clamp(0.0, 1.0)).round() as u8;
    [ink[0], ink[1], ink[2], alpha]
}

/// A width that grows with the zoom, between two ends.
fn grown(zoom: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let t = ((zoom - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    from.1 + (to.1 - from.1) * t
}

/// The picture's size in pixels and its bytes.
pub(crate) fn paint(
    frame: &Frame,
    inks: &Inks,
    scale: f32,
    tiles: &[(At, Tile)],
) -> Option<(u32, u32, Vec<u8>)> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let (wide, high) = (
        (frame.wide() * scale).round(),
        (frame.high() * scale).round(),
    );
    if wide * high > MAX_PIXELS {
        return None;
    }
    let mut pixmap = Pixmap::new(wide as u32, high as u32)?;
    let [r, g, b, a] = inks.land;
    pixmap.fill(Color::from_rgba8(r, g, b, a));
    let mut canvas = Canvas {
        frame,
        tiles,
        scale,
        pixmap,
    };
    let zoom = frame.zoom();
    ground(&mut canvas, inks, zoom);
    water(&mut canvas, inks, zoom);
    if zoom >= BUILT_ZOOM {
        let buildings = canvas.rings(Layer::Building, |_| true);
        canvas.fill(buildings, inks.built);
    }
    ways(&mut canvas, inks, zoom);
    borders(&mut canvas, inks, zoom);
    Some((
        canvas.pixmap.width(),
        canvas.pixmap.height(),
        canvas.pixmap.take_demultiplied(),
    ))
}

fn ground(canvas: &mut Canvas<'_>, inks: &Inks, zoom: f32) {
    // From far away the towns are a faint mark on the land.
    if zoom < 13.0 {
        let towns = canvas.rings(Layer::Landuse, |f| {
            matches!(f.class.as_str(), "residential" | "suburb" | "neighbourhood")
        });
        canvas.fill(towns, faint(inks.built, 0.7));
    }
    let green = canvas.rings(Layer::Landcover, |f| {
        matches!(f.class.as_str(), "wood" | "grass" | "wetland")
    });
    canvas.fill(green, inks.green);
    let grounds = canvas.rings(Layer::Landuse, |f| f.class == "cemetery");
    canvas.fill(grounds, inks.green);
    if zoom >= 8.0 {
        let parks = canvas.rings(Layer::Park, |f| {
            matches!(f.class.as_str(), "national_park" | "nature_reserve")
        });
        canvas.fill(parks, faint(inks.green, 0.6));
    }
}

fn water(canvas: &mut Canvas<'_>, inks: &Inks, zoom: f32) {
    let shown = |f: &Feature| !f.intermittent && f.brunnel != "tunnel";
    let bodies = canvas.rings(Layer::Water, |f| shown(f) && f.class != "swimming_pool");
    canvas.fill(bodies, inks.water);
    let rivers = canvas.lines(Layer::Waterway, |f| {
        shown(f) && matches!(f.class.as_str(), "river" | "canal")
    });
    let wide = grown(zoom, (5.0, 0.9), (15.0, 3.0));
    canvas.stroke(rivers, inks.water, wide, None);
    if zoom >= 13.0 {
        let streams = canvas.lines(Layer::Waterway, |f| shown(f) && f.class == "stream");
        canvas.stroke(streams, inks.water, 0.8, None);
    }
}

fn ways(canvas: &mut Canvas<'_>, inks: &Inks, zoom: f32) {
    let over = |f: &Feature| f.brunnel != "tunnel";
    if zoom >= 12.0 {
        let under = canvas.lines(Layer::Transportation, |f| {
            !over(f)
                && matches!(
                    f.class.as_str(),
                    "motorway" | "trunk" | "primary" | "secondary" | "tertiary" | "minor"
                )
        });
        let wide = grown(zoom, (12.0, 0.5), (16.0, 2.0));
        canvas.stroke(under, faint(inks.road, 0.5), wide, None);
    }
    if zoom >= 9.0 {
        let rail = canvas.tracks(|f| over(f) && !f.service && f.class == "rail");
        canvas.stroke(rail, faint(inks.rail, 0.65), 0.7, Some((4.0, 3.0)));
    }
    // A street given to walkers is a street; other paths are small ways.
    let street = |f: &Feature| f.class == "path" && f.subclass == "pedestrian";
    if canvas.frame.metres_per_point() < SMALL_WAYS {
        let paths = canvas.lines(Layer::Transportation, |f| {
            over(f) && f.class == "path" && !street(f)
        });
        canvas.stroke(paths, faint(inks.road, 0.55), 0.6, None);
        let service = canvas.lines(Layer::Transportation, |f| over(f) && f.class == "service");
        let wide = grown(zoom, (14.0, 0.5), (17.0, 1.2));
        canvas.stroke(service, inks.road, wide, None);
    }
    if zoom >= 12.0 {
        let minor = canvas.lines(Layer::Transportation, |f| {
            over(f) && (f.class == "minor" || street(f))
        });
        let wide = grown(zoom, (12.0, 0.4), (16.0, 1.6));
        canvas.stroke(minor, inks.road, wide, None);
    }
    if zoom >= 9.0 {
        let middle = canvas.lines(Layer::Transportation, |f| {
            over(f) && matches!(f.class.as_str(), "secondary" | "tertiary")
        });
        let wide = grown(zoom, (9.0, 0.5), (16.0, 2.8));
        canvas.stroke(middle, inks.road, wide, None);
    }
    let main = canvas.lines(Layer::Transportation, |f| {
        over(f)
            && (matches!(f.class.as_str(), "motorway")
                || zoom >= 7.0 && f.class == "trunk"
                || zoom >= 9.0 && f.class == "primary")
    });
    let wide = grown(zoom, (4.0, 0.5), (16.0, 5.0));
    // From far away the roads are only hinted at.
    let strength = grown(zoom, (5.0, 0.55), (9.0, 1.0));
    canvas.stroke(main, faint(inks.main_road, strength), wide, None);
}

fn borders(canvas: &mut Canvas<'_>, inks: &Inks, zoom: f32) {
    let land = |f: &Feature| !f.maritime;
    if (7.0..11.0).contains(&zoom) {
        let regions = canvas.lines(Layer::Boundary, |f| land(f) && f.admin_level == 4);
        canvas.stroke(regions, faint(inks.edge, 0.4), 0.6, None);
    }
    let countries = canvas.lines(Layer::Boundary, |f| land(f) && f.admin_level <= 2);
    canvas.stroke(countries, inks.edge, 0.9, None);
}
