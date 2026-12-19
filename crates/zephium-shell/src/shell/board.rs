//! How cards look on the canvas, and which pages are live on it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use super::CardId;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, point, px, quad, size, AnyElement, AnyView, App, AppContext as _, Bounds, Context,
    Corners, FontWeight, IntoElement, ObjectFit, ParentElement, Pixels, Render, SharedString,
    Styled, StyledImage as _, TransformationMatrix, Window,
};
use zephium_canvas::model::{Detail, Id, Rect};
use zephium_canvas::{CardFrame, Cards, PagePlacement};
use zephium_ui::look::{Elevation, Look};

use super::paint;
use crate::media::Media;
use crate::motion::Fade;
use crate::pages::{Live, Surfaces};

/// Corner radius of a card at unit zoom.
pub const RADIUS: f32 = 12.;
/// Height of the open card's top bar.
pub const TOP: f32 = 44.;
/// The smallest scale at which a page on the canvas is worth reading live.
pub const READABLE: f32 = 0.42;
/// The height of a page nobody sees, as a share of its width.
const NEEDED_HIGH: f32 = 0.7;

/// Paints the page that a run needs and no card shows.
pub fn unseen(board: Rc<RefCell<Board>>) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let page = board.borrow_mut().unseen.take();
            if let Some(mut page) = page {
                page.paint(window, cx);
            }
        },
    )
    .absolute()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Page,
    Note,
    Image,
    File { size: SharedString },
}

/// What a card shows, kept in step with the store by the shell.
#[derive(Clone, Debug)]
pub struct Face {
    pub kind: Kind,
    pub title: SharedString,
    pub site: Option<String>,
    pub url: Option<String>,
    pub body: Option<SharedString>,
}

pub struct Board {
    pub faces: HashMap<CardId, Face>,
    pub media: Media,
    pub look: Look,
    /// Width a page is laid out at: the open card's width.
    pub doc_width: f32,
    /// Centre of the canvas, in window pixels.
    pub center: gpui::Point<Pixels>,
    /// The card filling the view, once it has arrived.
    pub open: Option<CardId>,
    /// Live pages fading in over their picture.
    pub reveals: HashMap<CardId, Fade>,
    pub loading: HashSet<CardId>,
    pub crashed: HashSet<CardId>,
    pub notes: HashMap<CardId, AnyView>,
    /// Pages kept as pictures for now, such as one about to travel.
    pub hold: HashSet<CardId>,
    pub reduce_motion: bool,
    pub icons: super::icons::Icons,
    /// Cards a running workflow is using, with what it is doing there.
    pub runs: HashMap<CardId, (super::flow::RunState, gpui::SharedString)>,
    /// The page a run needs. It stays live wherever the view goes.
    pub needed: Option<CardId>,
    /// That page while no card shows it, to be painted at the window's corner.
    pub unseen: Option<AnyElement>,
}

impl Board {
    pub fn new(look: Look) -> Self {
        Self {
            faces: HashMap::new(),
            media: Media::default(),
            look,
            doc_width: 1000.,
            center: point(px(600.), px(400.)),
            open: None,
            reveals: HashMap::new(),
            loading: HashSet::new(),
            crashed: HashSet::new(),
            notes: HashMap::new(),
            hold: HashSet::new(),
            reduce_motion: false,
            icons: Default::default(),
            runs: HashMap::new(),
            needed: None,
            unseen: None,
        }
    }

    /// A card's icon, tuned to show on this appearance.
    pub fn icon(
        &self,
        id: CardId,
        site: Option<&str>,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let icon = self.media.icon(id, site)?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }

    /// A site's icon, tuned to show on this appearance.
    pub fn site_icon(&self, site: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let icon = self.media.site_icon(site)?;
        Some(self.icons.tune(icon, self.look.is_dark()))
    }
}

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub struct Painter {
    pub board: Rc<RefCell<Board>>,
    pub pages: Rc<RefCell<Surfaces>>,
    live: RefCell<HashMap<CardId, Vec<AnyElement>>>,
    entered: RefCell<Option<CardId>>,
    blank: Option<AnyView>,
}

impl Painter {
    pub fn new(board: Rc<RefCell<Board>>, pages: Rc<RefCell<Surfaces>>) -> Self {
        Self {
            board,
            pages,
            live: RefCell::default(),
            entered: RefCell::default(),
            blank: None,
        }
    }
}

fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(r.origin.x), px(r.origin.y)),
        size(px(r.size.x), px(r.size.y)),
    )
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How far a page sits inside its card's edge, so its square corners stay
/// within the card's rounded ones: the point where a corner meets the curve.
fn inset(frame: &CardFrame) -> f32 {
    RADIUS * frame.scale * (1. - std::f32::consts::FRAC_1_SQRT_2) * (1. - frame.opening)
        + 0.5 * (1. - frame.opening)
}

/// The part of a page card its page shows in, in window pixels.
fn page_slot(frame: &CardFrame) -> Rect {
    let b = frame.bounds;
    let strip = lerp(crate::model::sizes::STRIP * frame.scale, TOP, frame.opening);
    let i = inset(frame);
    Rect::new(
        b.origin.x + i,
        b.origin.y + strip,
        (b.size.x - i * 2.).max(1.),
        (b.size.y - strip - i).max(1.),
    )
}

impl Cards for Painter {
    fn label(&self, id: Id) -> SharedString {
        let id = CardId::from(id);
        self.board
            .borrow()
            .faces
            .get(&id)
            .map(|f| f.title.clone())
            .unwrap_or_default()
    }

    fn full(&mut self, id: Id, _: &mut Window, cx: &mut App) -> AnyView {
        let id = CardId::from(id);
        if let Some(note) = self.board.borrow().notes.get(&id) {
            return note.clone();
        }
        self.blank
            .get_or_insert_with(|| cx.new(|_| Blank).into())
            .clone()
    }

    fn page(&self, frame: &CardFrame) -> Option<Rect> {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let face = board.faces.get(&id)?;
        if face.kind != Kind::Page || board.hold.contains(&id) {
            return None;
        }
        if frame.entered {
            *self.entered.borrow_mut() = Some(id);
            return Some(page_slot(frame));
        }
        if frame.opening > 0. || frame.detail != Detail::Full {
            return None;
        }
        let slot = page_slot(frame);
        (slot.size.x / board.doc_width >= READABLE).then_some(slot)
    }

    fn pages(&mut self, placements: &[PagePlacement], window: &mut Window, cx: &mut App) {
        let entered = self.entered.borrow_mut().take();
        let mut live = self.live.borrow_mut();
        live.clear();
        let mut board = self.board.borrow_mut();
        let mut pages = self.pages.borrow_mut();

        let center = board.center;
        let distance = |p: &PagePlacement| {
            let c = p.bounds.center();
            (c.x - f32::from(center.x)).hypot(c.y - f32::from(center.y))
        };
        let mut chosen: Vec<&PagePlacement> = placements
            .iter()
            .filter(|p| Some(CardId::from(p.id)) != entered)
            .collect();
        let needed = board.needed.filter(|id| !board.hold.contains(id));
        let spare = |p: &PagePlacement| Some(CardId::from(p.id)) != needed;
        chosen.sort_by(|a, b| {
            let order = distance(a).total_cmp(&distance(b));
            spare(a).cmp(&spare(b)).then(order)
        });
        // A page nobody sees takes one of the places.
        let unseen = needed.filter(|_| placements.iter().all(spare));
        chosen.truncate(if unseen.is_some() { 1 } else { 2 });
        chosen.extend(
            placements
                .iter()
                .filter(|p| Some(CardId::from(p.id)) == entered),
        );

        let mut shown = HashSet::new();
        let wanted = chosen.iter().map(|p| CardId::from(p.id)).chain(unseen);
        pages.begin_place(wanted.collect(), window);
        board.unseen = unseen.and_then(|id| {
            // A page stays alive while a window shows a point of it. This one
            // lies in the window's round corner, out of sight and reach.
            let point = gpui::size(px(1.), px(1.)) / window.scale_factor();
            let end = window.viewport_size();
            let corner = gpui::point(end.width - point.width, end.height - point.height);
            let wide = px(board.doc_width);
            let place = Live {
                bounds: Bounds::new(corner, gpui::size(wide, wide * NEEDED_HIGH)),
                clip: Bounds::new(corner, point),
                radius: 0.,
                scale: 1.,
                order: 0,
            };
            let mut element = pages.place(id, place, window, cx)?;
            let space = window.viewport_size().into();
            element.prepaint_as_root(gpui::Point::default(), space, window, cx);
            Some(element)
        });
        for p in chosen {
            let id = CardId::from(p.id);
            let Some(face) = board.faces.get(&id).cloned() else {
                continue;
            };
            let open = Some(CardId::from(p.id)) == entered;
            let slot = bounds(p.bounds);
            let clip = bounds(p.clip);
            let place = Live {
                bounds: slot,
                clip,
                radius: 0.,
                scale: if open {
                    1.
                } else {
                    (p.bounds.size.x / board.doc_width).clamp(0.05, 1.)
                },
                order: p.order as i32,
            };
            let Some(mut element) = pages.place(id, place, window, cx) else {
                continue;
            };
            let origin = point(px(0.), px(0.));
            let space = window.viewport_size().into();
            element.prepaint_as_root(origin, space, window, cx);
            let mut layers = vec![element];
            shown.insert(id);
            let presented = pages.presented(id);
            let duration = if board.reduce_motion {
                Duration::ZERO
            } else {
                zephium_ui::motion::REVEAL
            };
            let now = cx.background_executor().now();
            let alpha = if presented {
                let fade = *board
                    .reveals
                    .entry(id)
                    .or_insert_with(|| Fade::start(now, duration));
                let (t, running) = fade.progress(now);
                if running {
                    window.request_animation_frame();
                }
                1. - t
            } else {
                board.reveals.remove(&id);
                1.
            };
            if alpha > 0. {
                let picture = board.media.picture(id);
                let look = board.look;
                let mut cover = div()
                    .absolute()
                    .left(clip.origin.x)
                    .top(clip.origin.y)
                    .w(clip.size.width)
                    .h(clip.size.height)
                    .overflow_hidden()
                    .opacity(alpha)
                    .child(
                        div()
                            .absolute()
                            .left(slot.origin.x - clip.origin.x)
                            .top(slot.origin.y - clip.origin.y)
                            .w(slot.size.width)
                            .h(slot.size.height)
                            .overflow_hidden()
                            .bg(look.palette.surface.content)
                            .map(|el| match picture {
                                Some(picture) => el.child(
                                    img(picture).w_full().h_full().object_fit(ObjectFit::Cover),
                                ),
                                None => el.child(plate(
                                    &look,
                                    board.icon(id, face.site.as_deref()),
                                    p.scale,
                                )),
                            }),
                    )
                    .into_any_element();
                cover.prepaint_as_root(origin, space, window, cx);
                layers.push(cover);
            }
            live.insert(id, layers);
        }
        pages.placed();
        board.reveals.retain(|id, _| shown.contains(id));
    }

    fn paint(&self, frame: &CardFrame, window: &mut Window, cx: &mut App) {
        let id = CardId::from(frame.id);
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&id) else {
            return;
        };
        let look = board.look;
        let p = look.palette;
        let z = frame.scale;
        let o = frame.opening;
        let b = bounds(frame.bounds);
        let r = px(RADIUS * z * (1. - o));
        let far = frame.detail == Detail::Far;
        let base = if face.kind == Kind::Page {
            paint::mix(p.surface.content, p.surface.canvas, o)
        } else {
            p.surface.content
        };

        if o < 1. {
            let mut depth = look.depth(Elevation::Flat);
            for s in &mut depth {
                s.color = s.color.opacity(s.color.a * (1. - o));
            }
            paint::shadows(window, b, r, &depth);
        }
        let edge = if look.is_dark() {
            p.separator.opacity(p.separator.a * 0.6)
        } else {
            p.separator
        };
        window.paint_quad(quad(
            b,
            r,
            base,
            px(if o < 1. { 1. } else { 0. }),
            edge,
            Default::default(),
        ));

        let icon = board.icon(id, face.site.as_deref());
        match &face.kind {
            Kind::Page if far => {
                // The name sits on the card under the picture, never over it.
                let (pic, strip) = title_strip(b);
                let top = Corners {
                    top_left: r,
                    top_right: r,
                    bottom_left: px(0.),
                    bottom_right: px(0.),
                };
                match board.media.picture(id) {
                    Some(picture) => paint::cover(window, pic, top, picture),
                    None => paint_plate(window, cx, pic, top, &look, (icon.clone(), None), z),
                }
                if let Some(strip) = strip {
                    far_title(window, cx, strip, &look, &face.title, icon);
                }
            }
            Kind::Page => {
                let strip = lerp(crate::model::sizes::STRIP * z, TOP, o);
                let head = Bounds::new(b.origin, size(b.size.width, px(strip)));
                window.paint_quad(quad(
                    Bounds::new(
                        point(b.origin.x, b.origin.y + px(strip) - px(1.)),
                        size(b.size.width, px(1.)),
                    ),
                    px(0.),
                    edge.opacity(edge.a * (1. - o)),
                    px(0.),
                    edge,
                    Default::default(),
                ));
                // The name keeps its reading size however near the view is.
                let ui = (13. * z).clamp(11., 13.);
                let fade = 1. - o;
                if fade > 0. && strip >= 14. {
                    let inset = 12. * z.max(0.7);
                    let mut x = f32::from(head.origin.x) + inset;
                    let mid = f32::from(head.origin.y) + strip / 2.;
                    let glyph = (14. * z).clamp(11., 18.);
                    if let Some(icon) = icon.clone() {
                        let g = Bounds::new(
                            point(px(x), px(mid - glyph / 2.)),
                            size(px(glyph), px(glyph)),
                        );
                        let _ = window.paint_image(
                            g,
                            g,
                            Corners::all(px(glyph * 0.22)),
                            icon,
                            0,
                            false,
                        );
                        x += glyph + 8. * z.max(0.7);
                    }
                    let room = f32::from(head.origin.x + head.size.width) - x - inset;
                    // A bare address says nothing a person can use.
                    let site = if board.crashed.contains(&id) {
                        Some("Page stopped".to_owned())
                    } else if board.loading.contains(&id) {
                        Some("Loading…".to_string())
                    } else {
                        face.site
                            .clone()
                            .filter(|s| s.chars().any(char::is_alphabetic))
                    };
                    let site_w = site.as_ref().map_or(0., |s| {
                        (s.chars().count() as f32 * ui * 0.55).min(room * 0.4)
                    });
                    let title_room = room - if site_w > 0. { site_w + 12. } else { 0. };
                    paint::line(
                        window,
                        cx,
                        &face.title,
                        point(px(x), px(mid - ui * 0.65)),
                        paint::Text {
                            size: ui,
                            weight: FontWeight::MEDIUM,
                            color: p.text.primary.opacity(fade),
                            max: title_room,
                        },
                    );
                    // The site, unless the name is still only the site.
                    if let Some(site) = site.filter(|s| face.title.as_ref() != s.as_str())
                        && site_w > 24.
                    {
                        let right = f32::from(head.origin.x + head.size.width) - inset - site_w;
                        paint::line(
                            window,
                            cx,
                            &site,
                            point(px(right), px(mid - ui * 0.65)),
                            paint::Text {
                                size: ui - 1.,
                                weight: FontWeight::NORMAL,
                                color: p.text.tertiary.opacity(fade),
                                max: site_w + 2.,
                            },
                        );
                    }
                }
                let slot = bounds(page_slot(frame));
                let radii = Corners::all(px(0.));
                if let Some(layers) = self.live.borrow_mut().remove(&id) {
                    for mut layer in layers {
                        layer.paint(window, cx);
                    }
                } else {
                    match board.media.picture(id) {
                        Some(picture) => paint::cover(window, slot, radii, picture),
                        None => paint_plate(
                            window,
                            cx,
                            slot,
                            Corners::all(px(0.)),
                            &look,
                            (icon, None),
                            z,
                        ),
                    }
                }
            }
            Kind::Note => {
                if frame.detail != Detail::Full || o > 0. && !board.notes.contains_key(&id) {
                    {
                        // The note's own words at their true size while they
                        // can be read; the title alone holds a readable size.
                        let pad = (16. * z).max(6.);
                        let size_px = (15. * z).max(if far { 10.5 } else { 11. });
                        let mut y = f32::from(b.origin.y) + pad;
                        let w = f32::from(b.size.width) - pad * 2.;
                        paint::line(
                            window,
                            cx,
                            &face.title,
                            point(b.origin.x + px(pad), px(y)),
                            paint::Text {
                                size: size_px,
                                weight: FontWeight::SEMIBOLD,
                                color: p.text.primary,
                                max: w,
                            },
                        );
                        y += size_px * 1.6;
                        if let Some(body) = &face.body {
                            for l in body
                                .lines()
                                .skip(1)
                                .filter(|l| !l.trim().is_empty())
                                .take(4)
                            {
                                let body_px = 13.5 * z;
                                if y + body_px > f32::from(b.origin.y + b.size.height) - pad {
                                    break;
                                }
                                if body_px >= 6.5 {
                                    paint::line(
                                        window,
                                        cx,
                                        l,
                                        point(b.origin.x + px(pad), px(y)),
                                        paint::Text {
                                            size: body_px,
                                            weight: FontWeight::NORMAL,
                                            color: p.text.secondary,
                                            max: w,
                                        },
                                    );
                                } else {
                                    let len = (l.chars().count() as f32 * body_px * 0.5).min(w);
                                    window.paint_quad(quad(
                                        Bounds::new(
                                            point(b.origin.x + px(pad), px(y + body_px * 0.3)),
                                            size(px(len), px(body_px * 0.6)),
                                        ),
                                        px(body_px * 0.3),
                                        p.text.tertiary.opacity(0.35),
                                        0.,
                                        p.separator,
                                        Default::default(),
                                    ));
                                }
                                y += (body_px * 1.45).max(4.);
                            }
                        }
                    }
                }
            }
            Kind::Image => {
                if let Some(picture) = board.media.picture(id) {
                    if o > 0. {
                        window.paint_quad(quad(
                            b,
                            r,
                            paint::mix(p.surface.content, p.surface.canvas, o),
                            0.,
                            p.separator,
                            Default::default(),
                        ));
                        let inset = px(16. * o);
                        let area = Bounds::new(
                            point(b.origin.x + inset, b.origin.y + px(TOP * o) + inset),
                            size(
                                b.size.width - inset * 2.,
                                b.size.height - px(TOP * o) - inset * 2.,
                            ),
                        );
                        paint::contain(window, area, px(RADIUS * (1. - o) * z), picture);
                    } else {
                        paint::cover(window, b, Corners::all(r), picture);
                    }
                }
                if far {
                    let (_, strip) = title_strip(b);
                    if let Some(strip) = strip {
                        window.paint_quad(quad(
                            strip,
                            Corners {
                                top_left: px(0.),
                                top_right: px(0.),
                                bottom_left: r,
                                bottom_right: r,
                            },
                            p.surface.content,
                            0.,
                            p.separator,
                            Default::default(),
                        ));
                        far_title(window, cx, strip, &look, &face.title, None);
                    }
                }
            }
            Kind::File { size: bytes } => {
                if far {
                    far_title(window, cx, b, &look, &face.title, None);
                } else {
                    let tile = 44. * z;
                    let pad = 16. * z;
                    let t = Bounds::new(
                        point(
                            b.origin.x + px(pad),
                            b.origin.y + (b.size.height - px(tile)) / 2.,
                        ),
                        size(px(tile), px(tile)),
                    );
                    window.paint_quad(quad(
                        t,
                        px(10. * z),
                        p.control.fill,
                        0.,
                        p.separator,
                        Default::default(),
                    ));
                    let g = 20. * z;
                    let _ = window.paint_svg(
                        Bounds::new(
                            point(
                                t.origin.x + px((tile - g) / 2.),
                                t.origin.y + px((tile - g) / 2.),
                            ),
                            size(px(g), px(g)),
                        ),
                        zephium_ui::IconName::File.path().into(),
                        None,
                        TransformationMatrix::unit(),
                        p.text.secondary,
                        cx,
                    );
                    let x = t.origin.x + px(tile + 12. * z);
                    let room = f32::from(b.origin.x + b.size.width - x) - pad;
                    let ui = (14. * z).max(10.);
                    let mid = f32::from(b.origin.y + b.size.height / 2.);
                    paint::line(
                        window,
                        cx,
                        &face.title,
                        point(x, px(mid - ui * 1.25)),
                        paint::Text {
                            size: ui,
                            weight: FontWeight::MEDIUM,
                            color: p.text.primary,
                            max: room,
                        },
                    );
                    paint::line(
                        window,
                        cx,
                        bytes,
                        point(x, px(mid + ui * 0.1)),
                        paint::Text {
                            size: ui * 0.86,
                            weight: FontWeight::NORMAL,
                            color: p.text.tertiary,
                            max: room,
                        },
                    );
                }
            }
        }
        if o < 1.
            && let Some(run) = board.runs.get(&id)
        {
            run_mark(window, cx, b, r, &look, run, 1. - o);
        }
    }
}

/// A run working on a card: a ring in the run's colour and a tag at the
/// card's foot saying, in words, what it does there.
fn run_mark(
    window: &mut Window,
    cx: &mut App,
    b: Bounds<Pixels>,
    r: Pixels,
    look: &Look,
    (state, label): &(super::flow::RunState, SharedString),
    alpha: f32,
) {
    use super::flow::RunState;
    let state = *state;
    let p = look.palette;
    let tone = super::flow::run_tone(state, look);
    let ring = if state == RunState::Waiting { 1. } else { 2. };
    // Cards are drawn clipped to themselves, so the ring sits just inside.
    window.paint_quad(quad(
        b,
        r,
        gpui::transparent_black(),
        px(ring),
        tone.opacity(tone.a * alpha * if state == RunState::Waiting { 0.5 } else { 1. }),
        Default::default(),
    ));
    let ui = 12.;
    let h = 24.;
    let dot = 7.;
    let text_w = (label.chars().count() as f32 * ui * 0.56).min(f32::from(b.size.width) - 44.);
    let w = 10. + dot + 7. + text_w + 12.;
    // Above the title strip when the card is small enough to show one.
    let (pic, _) = title_strip(b);
    let x = f32::from(b.origin.x) + 12.;
    let y = f32::from(pic.origin.y + pic.size.height) - h - 10.;
    let pill = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    paint::shadows(window, pill, px(h / 2.), &look.depth(Elevation::Flat));
    window.paint_quad(quad(
        pill,
        px(h / 2.),
        if look.is_dark() {
            p.surface.overlay
        } else {
            p.surface.content
        },
        px(1.),
        tone.opacity(0.5 * alpha),
        Default::default(),
    ));
    window.paint_quad(quad(
        Bounds::new(
            point(px(x + 10.), px(y + (h - dot) / 2.)),
            size(px(dot), px(dot)),
        ),
        px(dot / 2.),
        tone.opacity(alpha),
        px(0.),
        tone,
        Default::default(),
    ));
    paint::line(
        window,
        cx,
        label,
        point(px(x + 10. + dot + 7.), px(y + (h - ui * 1.3) / 2.)),
        paint::Text {
            size: ui,
            weight: FontWeight::MEDIUM,
            color: p.text.primary.opacity(alpha),
            max: text_w + 4.,
        },
    );
}

/// What a page shows before it has a picture: its icon on a quiet plate.
fn paint_plate(
    window: &mut Window,
    cx: &mut App,
    b: Bounds<Pixels>,
    r: Corners<Pixels>,
    look: &Look,
    (icon, site): (Option<std::sync::Arc<gpui::RenderImage>>, Option<&str>),
    z: f32,
) {
    // A page on its way: a quiet surface, the site's mark on a raised tile
    // and its name, never a dark box.
    let p = look.palette;
    let ground = paint::mix(
        p.surface.content,
        p.control.fill,
        if look.is_dark() { 0.35 } else { 0.5 },
    );
    window.paint_quad(quad(b, r, ground, 0., p.separator, Default::default()));
    let g = (28. * z).clamp(12., 32.);
    let tile = g * 1.75;
    let c = b.center();
    let label = site.filter(|_| f32::from(b.size.height) > tile * 2.4);
    let lift = if label.is_some() { tile * 0.3 } else { 0. };
    let tb = Bounds::new(
        point(c.x - px(tile / 2.), c.y - px(tile / 2. + lift)),
        size(px(tile), px(tile)),
    );
    let tr = px(tile * 0.26);
    paint::shadows(window, tb, tr, &look.depth(Elevation::Flat));
    window.paint_quad(quad(
        tb,
        tr,
        if look.is_dark() {
            p.surface.overlay
        } else {
            p.surface.content
        },
        px(1.),
        p.separator,
        Default::default(),
    ));
    let gb = Bounds::new(
        point(tb.center().x - px(g / 2.), tb.center().y - px(g / 2.)),
        size(px(g), px(g)),
    );
    match icon {
        Some(icon) => {
            let _ = window.paint_image(gb, gb, Corners::all(px(g * 0.22)), icon, 0, false);
        }
        None => {
            let _ = window.paint_svg(
                gb,
                zephium_ui::IconName::Globe.path().into(),
                None,
                TransformationMatrix::unit(),
                p.text.tertiary,
                cx,
            );
        }
    }
    if let Some(site) = label {
        let size_px = (13. * z).clamp(11., 13.);
        let w = site.chars().count() as f32 * size_px * 0.56;
        paint::line(
            window,
            cx,
            site,
            point(c.x - px(w / 2.), tb.origin.y + px(tile + 12.)),
            paint::Text {
                size: size_px,
                weight: FontWeight::MEDIUM,
                color: p.text.tertiary,
                max: f32::from(b.size.width) - 24.,
            },
        );
    }
}

fn plate(look: &Look, icon: Option<std::sync::Arc<gpui::RenderImage>>, z: f32) -> AnyElement {
    let p = look.palette;
    let g = (32. * z).clamp(14., 48.);
    div()
        .size_full()
        .bg(p.control.fill)
        .flex()
        .items_center()
        .justify_center()
        .child(match icon {
            Some(icon) => img(icon)
                .size(px(g))
                .rounded(px(g * 0.22))
                .into_any_element(),
            None => zephium_ui::Icon::new(zephium_ui::IconName::Globe)
                .size(px(g))
                .color(p.text.tertiary)
                .into_any_element(),
        })
        .into_any_element()
}

/// Splits a far card into its picture and the strip under it for the name,
/// which keeps a readable size however far out the view is.
fn title_strip(b: Bounds<Pixels>) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    let h = 20.;
    if f32::from(b.size.height) < h * 2.6 || f32::from(b.size.width) < 64. {
        return (b, None);
    }
    let pic = Bounds::new(b.origin, size(b.size.width, b.size.height - px(h)));
    let strip = Bounds::new(
        point(b.origin.x, b.origin.y + b.size.height - px(h)),
        size(b.size.width, px(h)),
    );
    (pic, Some(strip))
}

/// A card's name at a constant size, with its icon, inside `strip`.
fn far_title(
    window: &mut Window,
    cx: &mut App,
    strip: Bounds<Pixels>,
    look: &Look,
    title: &str,
    icon: Option<std::sync::Arc<gpui::RenderImage>>,
) {
    let p = look.palette;
    let w = f32::from(strip.size.width);
    if w < 48. {
        return;
    }
    let size_px = 11.;
    let mid = f32::from(strip.origin.y + strip.size.height / 2.);
    let mut x = f32::from(strip.origin.x) + 7.;
    if let Some(icon) = icon {
        let g = 11.;
        let gb = Bounds::new(point(px(x), px(mid - g / 2.)), size(px(g), px(g)));
        let _ = window.paint_image(gb, gb, Corners::all(px(2.5)), icon, 0, false);
        x += g + 5.;
    }
    paint::line(
        window,
        cx,
        title,
        point(px(x), px(mid - size_px * 0.66)),
        paint::Text {
            size: size_px,
            weight: FontWeight::MEDIUM,
            color: p.text.secondary,
            max: f32::from(strip.origin.x) + w - x - 6.,
        },
    );
}
