//! Closed operations on a chosen Browse document or a short-lived, never presented view.
use super::{construction::NativeViewPurpose, page_reader, profiles, EngineHost, EventPermit};
use crate::{platform::page_recipe::PageRecipe, WebviewEngine};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use zephium_core::{
    geometry::Rect,
    ids::{ItemId, ProfileId},
    ports::engine::Partition,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub frames: Vec<String>,
    pub tag: String,
    pub id: String,
    pub label: String,
    pub heading: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Box<Evidence>>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub attr: String,
    pub role: String,
    pub landmark: String,
    pub column: String,
    pub item: String,
    pub link: String,
    pub words: String,
    pub context: String,
    pub top: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    Auto,
    Item,
    Top(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    DocumentChanged,
    NotReady,
    HttpError,
    SignIn,
    Challenge,
    PageError,
    Loading,
    Empty,
    NoData,
    VisitRefused,
    ActionFailed,
    Cancelled,
    SaveFailed,
    Field,
    Frame,
    Invisible,
    Covered,
    Unreachable,
    TooLarge,
    TimeLimit,
    NoEvidence,
    Ambiguous,
    ItemGone,
    Changed,
    ButtonChanged,
    RecordingEnded,
    EventLimit,
    PickerClosed,
    InvalidRequest,
    InvalidReply,
    CaptureFailed,
    PictureLimit,
    ValueChanged,
    InvalidTarget,
    PrivateWindow,
    DocumentUnavailable,
    ProfileMismatch,
    Timeout,
    SecretAddress,
    InvalidAddress,
    DuplicatePiece,
    PieceLimit,
    InvalidName,
}

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub anchor: Anchor,
    pub text: String,
    pub rows: Vec<Vec<String>>,
    rect: Clip,
    pub token: u32,
    #[serde(default)]
    pub parents: u8,
    tile: Tile,
    masks: Vec<Mask>,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tile {
    col: u8,
    row: u8,
    cols: u8,
    rows: u8,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mask {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub viewport: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
}

impl Clip {
    fn valid(self) -> bool {
        [
            self.x,
            self.y,
            self.width,
            self.height,
            self.viewport,
            self.scroll_x,
            self.scroll_y,
        ]
        .iter()
        .all(|n| n.is_finite() && n.abs() < 10_000_000.)
            && self.x >= 0.
            && self.y >= 0.
            && self.width >= 1.
            && self.height >= 1.
            && self.width.max(self.height) <= 4096.
            && self.x + self.width <= self.viewport + 0.01
    }
}

#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Ready,
    Record { session: String },
    Drain { session: String },
    Stop { session: String },
    Pick,
    Inspect { level: u8, follow: Follow },
    Keep { level: u8, follow: Follow },
    Poll { follow: Follow },
    Cancel,
    Point { x: u16, y: u16, follow: Follow },
    Find { anchor: Anchor },
    Button { anchor: Anchor, label: String },
    Named { id: String, quote: String },
    Check { token: u32 },
    Tile { token: u32, index: u8 },
    Restore { token: u32 },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Input,
    Button { anchor: Anchor, label: String },
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Ready,
    Events {
        events: Vec<Event>,
    },
    Pending,
    Preview {
        at: [f32; 4],
        text: String,
        list: Option<u8>,
    },
    Found {
        region: Box<Region>,
    },
    Stale {
        why: Reason,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct Document {
    pub tab: ItemId,
    pub epoch: u64,
    pub profile: ProfileId,
    pub url: String,
    hidden: bool,
}

pub struct Visit {
    engine: Arc<WebviewEngine>,
    id: ItemId,
    profile: ProfileId,
    active: Arc<AtomicBool>,
    installed: bool,
}

impl Visit {
    pub fn document(&self, done: impl FnOnce(Option<Document>) + Send + 'static) {
        self.engine
            .workflow_document(self.profile, self.id, true, done);
    }
}
impl Drop for Visit {
    fn drop(&mut self) {
        if !self.installed {
            return;
        }
        self.active.store(false, Ordering::Release);
        let id = self.id;
        let fatal = self.engine.fatal_security_failure.clone();
        if !self.engine.run(move || {
            if !super::try_with_close(id, move |host| host.close(id)) {
                fatal("workflow page cleanup refused");
            }
        }) {
            (self.engine.fatal_security_failure)("workflow page cleanup dispatch failed");
        }
    }
}

impl EngineHost {
    // Only the engine's anonymous card partition can read a public place.
    // An ordinary private window never qualifies.
    fn public_watch(&self, partition: Partition, url: &str) -> bool {
        #[cfg(all(windows, debug_assertions, feature = "check-app"))]
        if CHECK_READS.get() == Some(&partition) {
            return self.public_cards.contains(&partition.profile())
                && crate::page_reader::camera_page(url);
        }
        matches!(partition, Partition::Ephemeral(id) if self.public_cards.contains(&id))
            && crate::page_reader::public_target(url)
    }

    fn background_visit(&mut self, visit: &Visit, partition: Partition, url: &str) -> Option<()> {
        let id = visit.id;
        if self.views.contains_key(&id)
            || self.views.values().filter(|v| v.workflow).count() >= 4
            || self.erasure_tombstones.contains(&visit.profile)
            || !page_reader::admits(url)
            || !profiles::bind_profile_persistence_class(
                &mut self.profile_persistence_classes,
                partition,
            )
        {
            return None;
        }
        #[cfg(target_os = "windows")]
        {
            self.collect_pending_windows_cleanup_debts();
            if self.windows_view_admission_blocked(visit.profile) {
                return None;
            }
        }
        let view = self.build_view(
            Rc::new(Cell::new(id)),
            partition,
            url,
            Rect::new(0., 0., 1280., 900.),
            EventPermit::bound(&visit.active),
            NativeViewPurpose::Workflow,
        )?;
        if !view.event_permit.matches_token(&visit.active)
            || !crate::lock_retirement_gate(&visit.engine.retirement)
                .profile_is_active(visit.profile)
        {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            crate::platform::imp::set_background_suspension(&view.view, false);
            if !crate::platform::macos::passive_page::register(
                &crate::platform::imp::native_webview(&view.view),
            ) {
                return None;
            }
        }
        self.partitions.insert(id, partition);
        self.views.insert(id, view);
        Some(())
    }

    fn document(&self, profile: ProfileId, tab: ItemId, hidden: bool) -> Option<Document> {
        let partition = *self.partitions.get(&tab)?;
        let view = self.views.get(&tab)?;
        if partition.profile() != profile
            || view.workflow != hidden
            || self.erasure_tombstones.contains(&profile)
        {
            return None;
        }
        view.event_permit.active_token()?;
        let (epoch, url) = view.navigation.committed_snapshot()?;
        if !(workflow_allowed(partition, Some(&url))
            || hidden && self.public_watch(partition, &url))
            || view.navigation.shareable() != Some(epoch)
            || !page_reader::admits(&url)
        {
            return None;
        }
        Some(Document {
            profile,
            tab,
            epoch: epoch.presentation_id().into_raw(),
            url,
            hidden,
        })
    }
    fn current(&self, d: &Document) -> bool {
        self.document(d.profile, d.tab, d.hidden).as_ref() == Some(d)
    }
}

#[cfg(all(windows, debug_assertions, feature = "check-app"))]
static CHECK_READS: std::sync::OnceLock<Partition> = std::sync::OnceLock::new();
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
static CLOSED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub fn check_reads(partition: Partition, port: u16) -> bool {
    matches!(partition, Partition::Ephemeral(_))
        && port != 0
        && *crate::page_reader::CAMERA_REPLAY.get_or_init(|| port) == port
        && *CHECK_READS.get_or_init(|| partition) == partition
}

#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub(super) fn read_closed(profile: ProfileId) {
    if CHECK_READS.get() == Some(&Partition::Ephemeral(profile)) {
        CLOSED.fetch_add(1, Ordering::Release);
    }
}

#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub fn closed_reads() -> usize {
    CLOSED.load(Ordering::Acquire)
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub(super) static CHECK_PAGE: std::sync::OnceLock<(ProfileId, String)> = std::sync::OnceLock::new();

#[cfg(all(debug_assertions, feature = "check-app"))]
pub fn check_fixture(profile: ProfileId, port: u16) -> bool {
    port != 0
        && CHECK_PAGE
            .set((profile, format!("http://127.0.0.1:{port}/workflow")))
            .is_ok()
}

/// The app check's fixture page in its own throwaway profile. Any other page
/// or partition is refused, and so is everything in a shipping build.
pub(super) fn check_page(partition: Partition, url: &str) -> bool {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    if let Partition::Ephemeral(id) = partition {
        return CHECK_PAGE
            .get()
            .is_some_and(|(profile, page)| *profile == id && page == url);
    }
    let _ = (partition, url);
    false
}

pub fn workflow_allowed(partition: Partition, _url: Option<&str>) -> bool {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    if let Some((id, url)) = CHECK_PAGE.get()
        && partition.profile() == *id
    {
        return matches!(partition, Partition::Ephemeral(_)) && _url.is_none_or(|u| u == url);
    }
    !matches!(partition, Partition::Ephemeral(_))
}

impl WebviewEngine {
    pub fn workflow_visit(
        self: &Arc<Self>,
        partition: Partition,
        url: String,
        done: impl FnOnce(Option<Visit>) + Send + 'static,
    ) {
        let profile = partition.profile();
        if !zephium_core::product::valid_url(&url)
            || url == "about:blank"
            || !crate::lock_retirement_gate(&self.retirement).profile_is_active(profile)
        {
            return done(None);
        }
        let engine = self.clone();
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| {
                if !(workflow_allowed(partition, Some(&url)) || host.public_watch(partition, &url))
                    || !crate::lock_retirement_gate(&engine.retirement).profile_is_active(profile)
                {
                    return done(None);
                }
                let mut visit = Visit {
                    installed: false,
                    engine,
                    id: ItemId::generate(),
                    profile,
                    active: Arc::new(AtomicBool::new(true)),
                };
                visit.installed = host.background_visit(&visit, partition, &url).is_some();
                done(visit.installed.then_some(visit));
            },
        );
    }

    pub fn chosen_document(
        &self,
        profile: ProfileId,
        tab: ItemId,
        done: impl FnOnce(Option<Document>) + Send + 'static,
    ) {
        self.workflow_document(profile, tab, false, done);
    }
    fn workflow_document(
        &self,
        profile: ProfileId,
        tab: ItemId,
        hidden: bool,
        done: impl FnOnce(Option<Document>) + Send + 'static,
    ) {
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| done(host.document(profile, tab, hidden)),
        );
    }

    pub fn workflow_request(
        &self,
        d: Document,
        request: Request,
        done: impl FnOnce(Option<Reply>) + Send + 'static,
    ) {
        let Some(recipe) = PageRecipe::workflow(&d.url, &request) else {
            return done(Some(Reply::Stale {
                why: Reason::TooLarge,
            }));
        };
        let retirement = self.retirement.clone();
        self.answer_on_host(
            done,
            |done| done(None),
            move |host, done| {
                if !host.current(&d)
                    || !crate::lock_retirement_gate(&retirement).profile_is_active(d.profile)
                {
                    return done(None);
                }
                host.page_recipe(
                    d.tab,
                    d.epoch,
                    recipe,
                    Box::new(move |answer| {
                        let reply = answer.map(|data| {
                            serde_json::from_str(&data).unwrap_or(Reply::Stale {
                                why: Reason::InvalidReply,
                            })
                        });
                        super::try_with(move |host| {
                            done(reply.filter(|_| {
                                host.current(&d)
                                    && crate::lock_retirement_gate(&retirement)
                                        .profile_is_active(d.profile)
                            }));
                        });
                    }),
                );
            },
        );
    }

    /// The exact same element and geometry must bracket the native snapshot.
    pub fn workflow_picture(
        self: &Arc<Self>,
        d: Document,
        region: Region,
        done: impl FnOnce(Result<Snapshot, Reason>) + Send + 'static,
    ) {
        let engine = self.clone();
        self.answer_on_host(
            done,
            |done| done(Err(Reason::DocumentChanged)),
            move |host, done| {
                if !host.current(&d)
                    || !crate::lock_retirement_gate(&engine.retirement).profile_is_active(d.profile)
                {
                    return done(Err(Reason::DocumentChanged));
                }
                if !region.rect.valid() || !region.tile.valid() {
                    return done(Err(Reason::Unreachable));
                }
                let Some(view) = host.views.get(&d.tab) else {
                    return done(Err(Reason::DocumentChanged));
                };
                let check = Request::Check {
                    token: region.token,
                };
                let clip = region.rect;
                let captured = move |bytes: Option<Vec<u8>>| {
                    engine.workflow_request(d, check, move |reply| {
                        done(match reply {
                            Some(Reply::Found { region: again }) if *again == region => bytes
                                .map(|bytes| Snapshot { bytes, region })
                                .ok_or(Reason::CaptureFailed),
                            Some(Reply::Stale { why }) => Err(why),
                            _ => Err(Reason::Changed),
                        });
                    });
                };
                crate::platform::imp::tab_preview::capture_piece(
                    &view.view,
                    clip,
                    #[cfg(target_os = "windows")]
                    view.workflow,
                    #[cfg(all(windows, debug_assertions, feature = "measure"))]
                    &view.last_show,
                    Box::new(captured),
                );
            },
        );
    }
}

impl Tile {
    fn valid(self) -> bool {
        self.col < self.cols
            && self.row < self.rows
            && u16::from(self.cols) * u16::from(self.rows) <= 32
    }
}

/// Unredacted pixels never leave the engine's private snapshot.
pub struct Snapshot {
    bytes: Vec<u8>,
    region: Region,
}

#[derive(Default)]
pub struct Picture {
    canvas: Option<image::RgbaImage>,
    next: u8,
}

pub enum Progress {
    More(Picture, Request),
    Done(Vec<u8>),
}

impl Picture {
    /// Called on a blocking worker, after both document and geometry checks.
    pub fn append(mut self, first: &Region, snapshot: Snapshot) -> Result<Progress, Reason> {
        use image::{GenericImage, ImageFormat, ImageReader, Rgba};
        use std::io::Cursor;
        let Snapshot { bytes, region } = snapshot;
        let t = region.tile;
        let clip = region.rect;
        if !t.valid()
            || !clip.valid()
            || t.cols != first.tile.cols
            || t.rows != first.tile.rows
            || t.row * t.cols + t.col != self.next
            || first.token != region.token
            || first.anchor != region.anchor
            || first.text != region.text
            || first.rows != region.rows
            || first.rect.width != clip.width
            || first.rect.height != clip.height
        {
            return Err(Reason::Changed);
        }
        let reader = || ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
        let (w, h) = reader()
            .into_dimensions()
            .map_err(|_| Reason::CaptureFailed)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 16_000_000 / u64::from(t.cols * t.rows)
        {
            return Err(Reason::PictureLimit);
        }
        if t.cols * t.rows == 1 && region.masks.is_empty() {
            return Ok(Progress::Done(bytes));
        }
        let mut pixels = reader()
            .decode()
            .map_err(|_| Reason::CaptureFailed)?
            .into_rgba8();
        let sx = f64::from(w) / clip.width;
        let sy = f64::from(h) / clip.height;
        for mask in region.masks {
            if ![mask.x, mask.y, mask.width, mask.height]
                .iter()
                .all(|n| n.is_finite())
                || mask.width <= 0.
                || mask.height <= 0.
            {
                return Err(Reason::Changed);
            }
            // Round outward and pad for fractional layout and native pixel snapping.
            let left = ((mask.x - 2.) * sx).floor() as u32;
            let top = ((mask.y - 2.) * sy).floor() as u32;
            let right = ((mask.x + mask.width + 2.) * sx).ceil() as u32;
            let bottom = ((mask.y + mask.height + 2.) * sy).ceil() as u32;
            for y in top..bottom.min(h) {
                for x in left..right.min(w) {
                    pixels.put_pixel(x, y, Rgba([40, 40, 40, 255]));
                }
            }
        }
        let size = (w * u32::from(t.cols), h * u32::from(t.rows));
        let canvas = self
            .canvas
            .get_or_insert_with(|| image::RgbaImage::new(size.0, size.1));
        if canvas.dimensions() != size {
            return Err(Reason::Changed);
        }
        canvas
            .copy_from(&pixels, w * u32::from(t.col), h * u32::from(t.row))
            .map_err(|_| Reason::Changed)?;
        self.next += 1;
        if self.next < t.cols * t.rows {
            let request = Request::Tile {
                token: region.token,
                index: self.next,
            };
            return Ok(Progress::More(self, request));
        }
        let mut png = Cursor::new(Vec::new());
        canvas
            .write_to(&mut png, ImageFormat::Png)
            .map_err(|_| Reason::CaptureFailed)?;
        Ok(Progress::Done(png.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn workflow_tiles_mask_at_device_scale_and_reject_a_changed_reading() {
        let first: Region = serde_json::from_value(serde_json::json!({
            "anchor":{"frames":[],"tag":"li","id":"row","label":"","heading":"","path":"li.0"},
            "text":"Item", "rows":[], "token":9,
            "tile":{"row":0,"col":0,"rows":1,"cols":2},
            "masks":[{"x":4.5,"y":1.5,"width":3.5,"height":3}],
            "rect":{"x":5,"y":20,"width":12,"height":8,"viewport":100,"scroll_x":0,"scroll_y":0}
        }))
        .unwrap();
        let tile = |region, color| {
            let mut png = Cursor::new(Vec::new());
            RgbaImage::from_pixel(24, 16, Rgba(color))
                .write_to(&mut png, ImageFormat::Png)
                .unwrap();
            Snapshot {
                bytes: png.into_inner(),
                region,
            }
        };
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let start = || {
            let Progress::More(partial, Request::Tile { token: 9, index: 1 }) = Picture::default()
                .append(&first, tile(first.clone(), red))
                .unwrap()
            else {
                panic!()
            };
            partial
        };
        let mut next = first.clone();
        next.tile.col = 1;
        next.masks.clear();
        let Progress::Done(bytes) = start().append(&first, tile(next.clone(), blue)).unwrap()
        else {
            panic!()
        };
        let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(result.dimensions(), (48, 16));
        assert_eq!(result.get_pixel(0, 0).0, red);
        assert_eq!(result.get_pixel(9, 3).0, [40, 40, 40, 255]);
        assert_eq!(result.get_pixel(16, 9).0, [40, 40, 40, 255]);
        assert_eq!(result.get_pixel(24, 0).0, blue);
        next.text = "Other".into();
        assert!(matches!(
            start().append(&first, tile(next, blue)),
            Err(Reason::Changed)
        ));
        assert!(matches!(
            start().append(&first, tile(first.clone(), red)),
            Err(Reason::Changed)
        ));
        assert!(serde_json::from_str::<Reply>(r#"{"state":"stale"}"#).is_err());
    }
}
