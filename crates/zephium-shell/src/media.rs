//! Pictures and icons, decoded once and kept within byte budgets.

use indexmap::IndexMap;
use std::io::Cursor;
use std::sync::Arc;

use gpui::{App, RenderImage};
use image::{Frame, ImageReader, Limits, RgbaImage};

use crate::model::CardId;

/// Retained payload budget. Replacement goes to the back, reads don't change order.
pub(crate) struct Cache<K, V, const LIMIT: usize> {
    entries: IndexMap<K, (V, usize)>,
    bytes: usize,
}
impl<K, V, const LIMIT: usize> Default for Cache<K, V, LIMIT> {
    fn default() -> Self {
        Self {
            entries: IndexMap::new(),
            bytes: 0,
        }
    }
}
impl<K: Eq + std::hash::Hash, V, const LIMIT: usize> Cache<K, V, LIMIT> {
    pub fn get<Q: std::hash::Hash + indexmap::Equivalent<K> + ?Sized>(&self, id: &Q) -> Option<&V> {
        self.entries.get(id).map(|v| &v.0)
    }
    pub fn remove(&mut self, id: &K) -> Option<V> {
        let (old, size) = self.entries.shift_remove(id)?;
        self.bytes -= size;
        Some(old)
    }
    pub fn insert(&mut self, id: K, value: V, bytes: usize, release: impl FnMut(V)) {
        self.insert_beside(id, value, bytes, |_| false, release);
    }
    /// Lets nothing go that is `held`, even when that takes more than the limit.
    pub fn insert_beside(
        &mut self,
        id: K,
        value: V,
        bytes: usize,
        held: impl Fn(&K) -> bool,
        mut release: impl FnMut(V),
    ) {
        let size = bytes.saturating_add(size_of::<(K, V, usize)>());
        if let Some(old) = self.remove(&id) {
            release(old);
        }
        if size > LIMIT {
            release(value);
            return;
        }
        self.make_room(size, held, release);
        self.entries.insert(id, (value, size));
        self.bytes += size;
    }
    /// Return to budget when a frame stops using previously pinned images.
    pub fn trim(&mut self, held: impl Fn(&K) -> bool, release: impl FnMut(V)) {
        self.make_room(0, held, release);
    }
    fn make_room(&mut self, size: usize, held: impl Fn(&K) -> bool, mut release: impl FnMut(V)) {
        while self.bytes > LIMIT - size {
            let oldest = self.entries.keys().position(|k| !held(k));
            let Some((_, (old, used))) = oldest.and_then(|i| self.entries.shift_remove_index(i))
            else {
                break;
            };
            self.bytes -= used;
            release(old);
        }
    }
    fn retain(&mut self, keep: impl Fn(&K) -> bool, mut release: impl FnMut(V)) {
        for (_, (value, size)) in self.entries.extract_if(.., |key, _| !keep(key)) {
            self.bytes -= size;
            release(value);
        }
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &V> {
        self.entries.values().map(|v| &v.0)
    }
    pub fn drain(&mut self) -> impl Iterator<Item = V> + '_ {
        self.bytes = 0;
        self.entries.drain(..).map(|(_, (value, _))| value)
    }
}
pub(crate) const PICTURE_BYTES: usize = 24 << 20;
type Pictures<K, V> = Cache<K, V, PICTURE_BYTES>;

/// One step back, keyed by card so two answers cannot share private pixels.
/// Only the pictures drawn in the last viewport travel with the card.
pub(crate) type Previous<K, V> = Pictures<CardId, Pictures<K, V>>;

impl<K: Eq + std::hash::Hash, V> Previous<K, V> {
    pub fn leave(
        &mut self,
        card: CardId,
        ready: &mut Pictures<K, V>,
        shown: &std::collections::HashSet<K>,
        image: impl Fn(&V) -> Arc<RenderImage>,
        cx: &mut App,
    ) {
        let mut kept = Cache::default();
        for key in shown {
            if let Some((key, (value, size))) = ready.entries.swap_remove_entry(key) {
                ready.bytes -= size;
                cx.drop_image(image(&value), None);
                kept.entries.insert(key, (value, size));
                kept.bytes += size;
            }
        }
        let bytes = kept.bytes;
        if bytes != 0 {
            self.insert(card, kept, bytes, drop);
        }
    }

    pub fn restore(&mut self, id: CardId, ready: &mut Pictures<K, V>) {
        if let Some(kept) = self.remove(&id) {
            for (key, (value, size)) in kept.entries {
                if let indexmap::map::Entry::Vacant(entry) = ready.entries.entry(key) {
                    ready.bytes += size;
                    entry.insert((value, size));
                }
            }
        }
    }

    pub fn share_budget(&mut self, active: &Pictures<K, V>) {
        self.make_room(active.bytes.min(PICTURE_BYTES), |_| false, drop);
    }
}

pub(crate) fn bytes(image: &RenderImage) -> usize {
    image.as_bytes(0).map_or(0, <[u8]>::len)
}
/// Page captures have no file to read back. Keep a small, immediately
/// paintable copy for the switcher and distant cards after detail is evicted.
pub struct Snapshot {
    detail: Option<Arc<RenderImage>>,
    small: Thumbnail,
}

struct Thumbnail {
    image: Arc<RenderImage>,
    sparse: bool,
}

// A few words at the top of an otherwise empty page disappear in a crop.
// Sample a fixed grid during decode. Keep the actual capture for transitions.
pub(crate) fn sparse(image: &RenderImage) -> bool {
    let Some(bytes) = image.as_bytes(0) else {
        return true;
    };
    let size = image.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    if width == 0 || height == 0 || width.checked_mul(height) != Some(bytes.len() / 4) {
        return true;
    }
    let (pixels, _) = bytes.as_chunks::<4>();
    let mut tones = [0u16; 16];
    for y in 4..28 {
        for x in 4..28 {
            let [b, g, r, a] = pixels[y * height / 32 * width + x * width / 32];
            let tone = if a < 32 {
                15
            } else {
                (b as usize + g as usize + r as usize) / 48
            };
            tones[tone] += 1;
        }
    }
    tones.into_iter().any(|n| n >= 24 * 23)
}

impl Thumbnail {
    fn new(image: RgbaImage) -> Self {
        let image = Arc::new(render(image));
        Self {
            sparse: sparse(&image),
            image,
        }
    }
}

pub fn snapshot(bytes: &[u8]) -> Option<Snapshot> {
    let image = pixels(bytes, 960)?;
    let side = image.width().max(image.height());
    const SMALL: u32 = 192;
    if side <= SMALL {
        return Some(Snapshot {
            detail: None,
            small: Thumbnail::new(image),
        });
    }
    let scale = |n: u32| ((n * SMALL + side / 2) / side).max(1);
    let small = image::imageops::thumbnail(&image, scale(image.width()), scale(image.height()));
    Some(Snapshot {
        detail: Some(Arc::new(render(image))),
        small: Thumbnail::new(small),
    })
}

#[derive(Default)]
pub struct Media {
    pictures: Cache<CardId, Arc<RenderImage>, { 32 << 20 }>,
    snapshots: Cache<CardId, Arc<RenderImage>, { 2 << 20 }>,
    small: Cache<CardId, Thumbnail, { 6 << 20 }>,
    icons: Cache<CardId, Arc<RenderImage>, { 2 << 20 }>,
    sites: Cache<String, Arc<RenderImage>, { 1 << 20 }>,
}
impl Media {
    pub fn picture(&self, id: CardId) -> Option<Arc<RenderImage>> {
        self.pictures
            .get(&id)
            .or_else(|| self.snapshots.get(&id))
            .or_else(|| self.small.get(&id).map(|p| &p.image))
            .cloned()
    }

    /// Keep the original for live transitions and capture readiness.
    pub fn preview(&self, id: CardId) -> Option<Arc<RenderImage>> {
        if let Some(image) = self.pictures.get(&id) {
            return Some(image.clone());
        }
        let small = self.small.get(&id)?;
        (!small.sparse).then(|| self.snapshots.get(&id).unwrap_or(&small.image).clone())
    }

    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub fn picture_bytes(&self) -> (usize, usize) {
        (
            self.pictures.values().map(|p| bytes(p)).sum(),
            self.snapshots
                .values()
                .chain(self.small.values().map(|p| &p.image))
                .map(|p| bytes(p))
                .sum(),
        )
    }

    pub fn set_snapshot(&mut self, id: CardId, image: Snapshot, visible: &[CardId], cx: &mut App) {
        let size = bytes(&image.small.image);
        self.small.insert_beside(
            id,
            image.small,
            size,
            |key| visible.contains(key),
            |old| cx.drop_image(old.image, None),
        );
        if let Some(detail) = image.detail {
            let size = bytes(&detail);
            self.snapshots.insert_beside(
                id,
                detail,
                size,
                |key| visible.contains(key),
                |old| cx.drop_image(old, None),
            );
        } else if let Some(old) = self.snapshots.remove(&id) {
            cx.drop_image(old, None);
        }
    }

    pub fn trim_snapshots(&mut self, visible: &[CardId], cx: &mut App) {
        self.small.trim(
            |key| visible.contains(key),
            |old| cx.drop_image(old.image, None),
        );
        self.snapshots
            .trim(|key| visible.contains(key), |old| cx.drop_image(old, None));
    }

    /// Keep the last viewport and the incoming workspace. The renderer
    /// can upload from those pixels on first paint without another read.
    pub fn leave(&mut self, keep: impl Fn(&CardId) -> bool, cx: &mut App) {
        self.pictures.retain(&keep, |old| cx.drop_image(old, None));
        self.snapshots.retain(keep, |old| cx.drop_image(old, None));
        self.trim_snapshots(&[], cx);
        for image in self
            .pictures
            .values()
            .chain(self.snapshots.values())
            .chain(self.small.values().map(|p| &p.image))
        {
            cx.drop_image(image.clone(), None);
        }
    }
    pub fn icon(&self, id: CardId, site: Option<&str>) -> Option<Arc<RenderImage>> {
        self.icons
            .get(&id)
            .or_else(|| site.and_then(|s| self.sites.get(s)))
            .cloned()
    }
    pub fn set_picture(&mut self, id: CardId, picture: Arc<RenderImage>, cx: &mut App) {
        let size = bytes(&picture);
        self.pictures
            .insert(id, picture, size, |old| cx.drop_image(old, None));
    }
    pub fn set_icon(
        &mut self,
        id: CardId,
        site: Option<String>,
        icon: Arc<RenderImage>,
        cx: &mut App,
    ) {
        if let Some(site) = site {
            self.set_site_icon(site, icon.clone(), cx);
        }
        let size = bytes(&icon);
        self.icons
            .insert(id, icon, size, |old| cx.drop_image(old, None));
    }
    pub fn site_icon(&self, site: &str) -> Option<Arc<RenderImage>> {
        self.sites.get(site).cloned()
    }
    pub fn set_site_icon(&mut self, site: String, icon: Arc<RenderImage>, cx: &mut App) {
        let size = bytes(&icon) + site.capacity();
        self.sites
            .insert(site, icon, size, |old| cx.drop_image(old, None));
    }
    pub fn forget(&mut self, id: CardId, cx: &mut App) {
        if let Some(old) = self.pictures.remove(&id) {
            cx.drop_image(old, None);
        }
        if let Some(old) = self.snapshots.remove(&id) {
            cx.drop_image(old, None);
        }
        if let Some(old) = self.small.remove(&id) {
            cx.drop_image(old.image, None);
        }
        if let Some(old) = self.icons.remove(&id) {
            cx.drop_image(old, None);
        }
    }
}

/// The marks Zephium carries for well-known sites, so an app has its own
/// icon from the first start, before its page has ever been opened.
pub fn bundled_mark(site: &str) -> Option<RenderImage> {
    macro_rules! mark {
        ($file:literal) => {
            include_bytes!(concat!("../../../assets/kept-sites/", $file))
        };
    }
    // These small marks are used in groups on the very first frame.
    macro_rules! small {
        ($file:literal) => {
            return Some(render(RgbaImage::from_raw(32, 32, mark!($file).to_vec())?))
        };
    }
    let bytes: &[u8] = match site {
        "google.com" => mark!("google.png"),
        "apple.com" => mark!("apple.png"),
        "youtube.com" | "m.youtube.com" => mark!("youtube.png"),
        "github.com" => mark!("github.png"),
        "x.com" | "twitter.com" => small!("x-twitter.rgba"),
        "instagram.com" => small!("instagram.rgba"),
        "linkedin.com" => small!("linkedin.rgba"),
        "reddit.com" => small!("reddit.rgba"),
        "discord.com" | "discord.gg" => small!("discord.rgba"),
        "facebook.com" => small!("facebook.rgba"),
        "tiktok.com" => small!("tiktok.rgba"),
        "t.me" | "telegram.org" => small!("telegram.rgba"),
        "mail.google.com" => mark!("gmail.png"),
        "calendar.google.com" => mark!("google-calendar.png"),
        "wikipedia.org" | "en.wikipedia.org" => small!("wikipedia.rgba"),
        "app.slack.com" | "slack.com" => mark!("slack.png"),
        "notion.so" | "notion.com" => mark!("notion.png"),
        "linear.app" => mark!("linear.png"),
        "figma.com" => mark!("figma.png"),
        "chatgpt.com" => mark!("chatgpt.png"),
        "claude.ai" => mark!("claude.png"),
        "open.spotify.com" => mark!("spotify.png"),
        "web.whatsapp.com" => mark!("whatsapp.png"),
        _ => return None,
    };
    decode(bytes, 96)
}

/// The site part of an address, for icons and quiet labels.
pub fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// What a person calls the site at `url`: a known name, else its address
/// without the scheme, port or path. Never the raw address.
pub fn site_name(url: &str) -> Option<String> {
    site(url).map(|s| zephium_host::product::site_name(&s))
}

/// Decodes a picture, at most `side` pixels on its longer edge.
pub fn decode(bytes: &[u8], side: u32) -> Option<RenderImage> {
    pixels(bytes, side.min(1600)).map(render)
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub fn screen_page(bytes: &[u8]) -> Option<RenderImage> {
    pixels(bytes, u32::MAX).map(render)
}

fn pixels(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    if bytes.len() > 48 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let rgba = if decoded.width().max(decoded.height()) > side {
        decoded.thumbnail(side, side).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    Some(rgba)
}

/// Wraps straight RGBA pixels for painting.
pub(crate) fn extension_mark(
    icon: &zephium_core::extensions::ExtensionActionIcon,
) -> Option<Arc<RenderImage>> {
    use zephium_core::extensions::{EXTENSION_ACTION_ICON_HEIGHT, EXTENSION_ACTION_ICON_WIDTH};
    let data = RgbaImage::from_raw(
        EXTENSION_ACTION_ICON_WIDTH as u32,
        EXTENSION_ACTION_ICON_HEIGHT as u32,
        icon.rgba().to_vec(),
    )?;
    Some(Arc::new(render(data)))
}

pub fn render(mut rgba: RgbaImage) -> RenderImage {
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    RenderImage::new(vec![Frame::new(rgba)])
}

/// Width over height of a picture.
pub fn aspect(image: &RenderImage) -> f32 {
    let s = image.size(0);
    if s.height.0 > 0 {
        s.width.0 as f32 / s.height.0 as f32
    } else {
        1.
    }
}

#[test]
fn closing_and_reopening_cards_releases_images_and_evicts_oldest_first() {
    const LIMIT: usize = 64 * 1024;
    let mut cache = Cache::<CardId, Arc<RenderImage>, LIMIT>::default();
    let cards: Vec<_> = (0..1000).map(|_| CardId::generate()).collect();
    let mut peak = 0;
    for _ in 0..3 {
        for &id in &cards {
            let image = Arc::new(render(RgbaImage::new(32, 32)));
            let size = bytes(&image);
            cache.insert(id, image, size, drop);
            assert!(cache.bytes <= LIMIT);
            peak = peak.max(cache.bytes);
        }
        assert!(cache.get(&cards[0]).is_none());
        let last = Arc::downgrade(cache.get(cards.last().unwrap()).unwrap());
        for id in &cards {
            cache.remove(id);
        }
        assert!(last.upgrade().is_none());
        assert_eq!(cache.bytes, 0);
    }
    eprintln!("3000 card opens, peak {peak} of {LIMIT} bytes, 0 after close");
}

#[test]
fn what_is_held_stays_while_the_oldest_beside_it_goes() {
    let mut cache = Cache::<u8, (), 1000>::default();
    for id in 0..2 {
        cache.insert_beside(id, (), 400, |_| false, drop);
    }
    let mut gone = 0;
    cache.insert_beside(2, (), 400, |id| *id == 0, |()| gone += 1);
    assert!(cache.get(&0).is_some() && cache.get(&1).is_none() && gone == 1);
    // With everything on screen it keeps more than the limit.
    cache.insert_beside(3, (), 400, |_| true, |()| gone += 1);
    assert!(cache.get(&0).is_some() && cache.get(&3).is_some() && gone == 1);
    cache.trim(|id| *id == 3, |()| gone += 1);
    assert!(cache.bytes <= 1000 && cache.get(&3).is_some() && gone == 2);
}
