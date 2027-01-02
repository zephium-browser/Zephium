//! Pictures and icons, decoded once and kept within byte budgets.

mod cut;
pub use cut::{cut, Cut};

use indexmap::IndexMap;
use std::sync::Arc;

use gpui::{App, RenderImage};
use image::{Frame, RgbaImage};

use zephium_host::contract::PAGE_WIDE;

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
    pub(crate) fn retain(&mut self, keep: impl Fn(&K) -> bool, mut release: impl FnMut(V)) {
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
// Divide one window's working set between the two reading surfaces,
// full cards, page stills and the small fallback shared by both card kinds.
// The active viewport takes precedence until the next trim.
const WINDOW_PIXELS: usize = 64 << 20;
pub(crate) const PICTURE_BYTES: usize = WINDOW_PIXELS / 4;
const SMALL_BYTES: usize = 12 << 20;
const PAGE_BYTES: usize = 4 << 20;
const LINE_BYTES: usize = 6 << 20;
const CARD_BYTES: usize = WINDOW_PIXELS - 2 * PICTURE_BYTES - SMALL_BYTES - PAGE_BYTES - LINE_BYTES;
pub(crate) const PREVIEW: u32 = 160;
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

/// The ground a thing can be seen on that was taken off its own. The darker it
/// is, the lighter it has to stand.
pub(crate) fn stand(light: f32, dark: bool) -> gpui::Hsla {
    let (white, black) = (gpui::white(), gpui::black());
    match dark {
        true => black.blend(white.opacity(0.15 + 0.2 * (0.45 - light).max(0.))),
        false => white.blend(black.opacity(0.045 + 0.1 * (light - 0.7).max(0.))),
    }
}

pub(crate) fn bytes(image: &RenderImage) -> usize {
    image.as_bytes(0).map_or(0, <[u8]>::len)
}
/// Page captures have no file to read back. Keep a small, immediately
/// paintable copy for the switcher and distant cards after detail is evicted.
pub struct Snapshot {
    detail: Option<Arc<RenderImage>>,
    small: Arc<RenderImage>,
    /// How much of a page had something drawn on it.
    drawn: f32,
}

impl Snapshot {
    /// The larger of the two, or the only one.
    pub fn sharpest(&self) -> Arc<RenderImage> {
        self.detail.as_ref().unwrap_or(&self.small).clone()
    }

    /// One that was kept, and has no larger version.
    pub fn small(image: RgbaImage) -> Self {
        Self {
            detail: None,
            small: Arc::new(render(image)),
            drawn: 0.,
        }
    }
}

/// What a page looked like. The small one is all that stays of it once its
/// workspace is left, and is still a picture where it is shown there.
pub fn snapshot(bytes: &[u8]) -> Option<Snapshot> {
    two_sizes(bytes, 960, 336)
}

/// So much of a page's width is seen around a line at least, and so much
/// higher than wide what is seen of it is.
const AROUND: f32 = 0.5;
const SHAPE: f32 = 0.66;
/// As wide as it is ever drawn.
const AT_LINE: u32 = 760;

/// What to show of a page as large as `size`, so that the line at `place`
/// stands in the middle of it: left, top, width and height.
fn around_line((wide, high): (u32, u32), place: [u32; 6]) -> [u32; 4] {
    let [seen, _, left, top, right, bottom] = place.map(|n| n as f32);
    let by = wide as f32 / seen.max(1.);
    let (wide, high) = (wide as f32, high as f32);
    // One that runs further is seen from its first word.
    let long = (right.min(seen) - left) * by;
    let across = (long * 1.16).clamp(wide * AROUND, wide).min(high / SHAPE);
    let down = across * SHAPE;
    let left = match long > across {
        true => left * by - across * 0.06,
        false => (left * by + long / 2.) - across / 2.,
    };
    let middle = (top + bottom) / 2. * by;
    [
        left.clamp(0., wide - across),
        (middle - down / 2.).clamp(0., (high - down).max(0.)),
        across,
        down.min(high),
    ]
    .map(|n| n as u32)
}

/// A page at the line that was taken from it.
pub fn at_line(bytes: &[u8], place: [u32; 6]) -> Option<RenderImage> {
    let page = pixels(bytes, u32::MAX)?;
    if blank(&page) {
        return None;
    }
    let [left, top, wide, high] = around_line(page.dimensions(), place);
    let part = image::imageops::crop_imm(&page, left, top, wide.max(1), high.max(1)).to_image();
    let part = match wide > AT_LINE {
        true => image::imageops::thumbnail(&part, AT_LINE, (high * AT_LINE / wide).max(1)),
        false => part,
    };
    Some(render(part))
}

#[test]
fn a_line_stands_in_the_middle_of_what_is_shown_of_its_page() {
    // Twice as many points as the page is wide, as on most screens here.
    let size = (2560, 1720);
    let [left, top, wide, high] = around_line(size, [1280, 860, 100, 400, 500, 424]);
    assert_eq!((wide, high), (1280, 844));
    assert_eq!(left, 0);
    assert!((top + high / 2).abs_diff(824) < 2);
    // Near an edge of the page nothing beyond it is shown.
    let [left, top, wide, high] = around_line(size, [1280, 860, 1100, 830, 1270, 856]);
    assert_eq!(left + wide, 2560);
    assert!((top + high).abs_diff(1720) < 2);
    // A line that runs all across is seen whole.
    let [left, _, wide, _] = around_line(size, [1280, 860, 20, 400, 1260, 424]);
    assert_eq!((left, wide), (0, 2560));
}

/// The same of a capture just taken, unless the page had drawn nothing yet.
pub fn page_snapshot(bytes: &[u8]) -> Option<Snapshot> {
    let image = pixels(bytes, PAGE_WIDE)?;
    page_sizes(image)
}

/// As it is drawn close by, and as it is from further away. Nothing for one on
/// which nothing is to be seen.
pub fn page_sizes(image: RgbaImage) -> Option<Snapshot> {
    let drawn = drawn(&image);
    (drawn >= BLANK).then(|| Snapshot {
        drawn,
        ..sized(image, 336)
    })
}

/// A page shows less than this of anything before it has drawn.
const BLANK: f32 = 1. / 200.;
/// One that shows so much less than it did is still drawing.
const LESS: f32 = 0.6;

/// Whether a picture of a page shows its ground and next to nothing else, as
/// one taken before the page had drawn does. It is neither shown nor kept: the
/// site's mark says more.
pub fn blank(image: &RgbaImage) -> bool {
    drawn(image) < BLANK
}

/// The part of it that is not its ground.
fn drawn(image: &RgbaImage) -> f32 {
    // The ground is the colour most points have, give or take how a picture
    // is stored.
    let mut counts = vec![0u32; 1 << 12];
    let near = |p: &image::Rgba<u8>| {
        usize::from(p[0] >> 4) << 8 | usize::from(p[1] >> 4) << 4 | usize::from(p[2] >> 4)
    };
    for pixel in image.pixels() {
        counts[near(pixel)] += 1;
    }
    let most = counts.iter().enumerate().max_by_key(|(_, n)| **n);
    let Some((ground, _)) = most else {
        return 0.;
    };
    let ground = [ground >> 8, ground >> 4 & 15, ground & 15].map(|c| (c * 16 + 8) as u8);
    let drawn = image
        .pixels()
        .filter(|p| (0..3).any(|c| p[c].abs_diff(ground[c]) > 20))
        .count();
    drawn as f32 / (image.len() as f32 / 4.).max(1.)
}

pub fn card_image(bytes: &[u8], side: u32) -> Option<Snapshot> {
    two_sizes(bytes, side, PREVIEW)
}

fn two_sizes(bytes: &[u8], side: u32, least: u32) -> Option<Snapshot> {
    Some(sized(pixels(bytes, side)?, least))
}

pub(crate) fn sized(image: RgbaImage, least: u32) -> Snapshot {
    let side = image.width().max(image.height());
    if side <= least {
        return Snapshot::small(image);
    }
    let scale = |n: u32| ((n * least + side / 2) / side).max(1);
    let small = image::imageops::thumbnail(&image, scale(image.width()), scale(image.height()));
    Snapshot {
        detail: Some(Arc::new(render(image))),
        small: Arc::new(render(small)),
        drawn: 0.,
    }
}

#[derive(Default)]
pub struct Media {
    // A missing thumbnail provider must not cause another shell lookup on
    // every visit. Forget failures with the picture on reload or replacement.
    #[cfg(windows)]
    cover_failures: Cache<CardId, u8, { 64 << 10 }>,
    pictures: Cache<CardId, (Arc<RenderImage>, u32), CARD_BYTES>,
    snapshots: Cache<CardId, Arc<RenderImage>, PAGE_BYTES>,
    small: Cache<CardId, Arc<RenderImage>, SMALL_BYTES>,
    icons: Cache<CardId, Arc<RenderImage>, { 2 << 20 }>,
    sites: Cache<String, Arc<RenderImage>, { 1 << 20 }>,
    /// Pages at the line a run took from them, by their address.
    lines: Cache<String, Arc<RenderImage>, LINE_BYTES>,
    /// How much was drawn of the pages these are of.
    drawn: std::collections::HashMap<CardId, f32>,
    /// Pages whose last picture shows them and not a question of their site.
    clear: std::collections::HashSet<CardId>,
}
impl Media {
    pub fn set_clear(&mut self, id: CardId, clear: bool) {
        if clear {
            self.clear.insert(id);
        } else {
            self.clear.remove(&id);
        }
    }
    /// The small picture of a page, when nothing lay over it.
    pub fn clear_picture(&self, id: CardId) -> Option<Arc<RenderImage>> {
        let clear = self.clear.contains(&id);
        self.small.get(&id).filter(|_| clear).cloned()
    }
    /// A picture, or what was seen of a page when nothing lay over it.
    pub fn plain_picture(&self, id: CardId) -> Option<Arc<RenderImage>> {
        let image = self.pictures.get(&id).map(|(image, _)| image.clone());
        let clear = self.clear.contains(&id);
        image.or_else(|| self.picture(id).filter(|_| clear))
    }
    pub fn picture(&self, id: CardId) -> Option<Arc<RenderImage>> {
        self.pictures
            .get(&id)
            .map(|(image, _)| image)
            .or_else(|| self.snapshots.get(&id))
            .or_else(|| self.small.get(&id))
            .cloned()
    }

    /// The page at the line that was taken from it, with that line marked.
    pub fn at_line(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.lines.get(url).cloned()
    }

    pub fn set_at_line(&mut self, url: String, image: Arc<RenderImage>, cx: &mut App) {
        let size = bytes(&image);
        self.lines
            .insert(url, image, size, |old| cx.drop_image(old, None));
    }

    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub fn picture_bytes(&self) -> (usize, usize) {
        (
            self.pictures.values().map(|(p, _)| bytes(p)).sum(),
            self.snapshots
                .values()
                .chain(self.small.values())
                .map(|p| bytes(p))
                .sum(),
        )
    }

    /// Something that could be seen of it before is missing now.
    pub fn shows_less(&self, id: CardId, now: &Snapshot) -> bool {
        let was = self.drawn.get(&id);
        was.is_some_and(|was| now.drawn < was * LESS)
    }

    pub fn set_snapshot(&mut self, id: CardId, image: Snapshot, visible: &[CardId], cx: &mut App) {
        self.drawn.insert(id, image.drawn);
        let size = bytes(&image.small);
        self.small.insert_beside(
            id,
            image.small,
            size,
            |key| visible.contains(key),
            |old| cx.drop_image(old, None),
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
        self.small
            .trim(|key| visible.contains(key), |old| cx.drop_image(old, None));
        self.snapshots
            .trim(|key| visible.contains(key), |old| cx.drop_image(old, None));
    }

    /// Keep the last viewport and the incoming workspace. The renderer
    /// can upload from those pixels on first paint without another read.
    pub fn leave(&mut self, keep: impl Fn(&CardId) -> bool, cx: &mut App) {
        self.pictures
            .retain(&keep, |(old, _)| cx.drop_image(old, None));
        self.snapshots.retain(keep, |old| cx.drop_image(old, None));
        self.trim_snapshots(&[], cx);
        for image in self
            .pictures
            .values()
            .map(|(image, _)| image)
            .chain(self.snapshots.values())
            .chain(self.small.values())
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
    pub fn needs_picture(&self, id: CardId, side: u32) -> bool {
        match self.pictures.get(&id) {
            Some((_, requested)) => *requested != side,
            None => side > PREVIEW || self.small.get(&id).is_none(),
        }
    }

    pub fn needs_cover(&self, id: CardId, side: u32) -> bool {
        #[cfg(windows)]
        if self.cover_failures.get(&id).copied().unwrap_or_default() >= 2 {
            return false;
        }
        self.needs_picture(id, side)
    }

    #[cfg(windows)]
    pub fn cover_failed(&mut self, id: CardId) {
        let misses = self.cover_failures.get(&id).copied().unwrap_or_default();
        self.cover_failures
            .insert(id, misses.saturating_add(1), 0, |_| {});
    }

    pub fn card_ready(&mut self, id: CardId, image: Snapshot, side: u32, cx: &mut App) {
        #[cfg(windows)]
        self.cover_failures.remove(&id);
        let size = bytes(&image.small);
        self.small
            .insert(id, image.small, size, |old| cx.drop_image(old, None));
        if let Some(detail) = image.detail {
            let size = bytes(&detail);
            self.pictures.insert(id, (detail, side), size, |(old, _)| {
                cx.drop_image(old, None)
            });
        } else if let Some((old, _)) = self.pictures.remove(&id) {
            cx.drop_image(old, None);
        }
    }

    pub fn out_of_view(&mut self, id: CardId, window: &mut gpui::Window, cx: &mut App) {
        // Only a reloadable card can let go of all its detail now.
        if let Some((image, _)) = self.pictures.remove(&id) {
            cx.drop_image(image, Some(window));
        }
        if let Some(image) = self.picture(id) {
            cx.drop_image(image, Some(window));
        }
    }

    pub fn set_picture(&mut self, id: CardId, picture: Arc<RenderImage>, cx: &mut App) {
        let size = bytes(&picture);
        self.small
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
        #[cfg(windows)]
        self.cover_failures.remove(&id);
        self.clear.remove(&id);
        self.drawn.remove(&id);
        if let Some((old, _)) = self.pictures.remove(&id) {
            cx.drop_image(old, None);
        }
        if let Some(old) = self.snapshots.remove(&id) {
            cx.drop_image(old, None);
        }
        if let Some(old) = self.small.remove(&id) {
            cx.drop_image(old, None);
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
        "amazon.com" => mark!("amazon.png"),
        "wiki.archlinux.org" => mark!("archwiki.png"),
        "bing.com" => mark!("bing.png"),
        "search.brave.com" => mark!("brave.png"),
        "docs.rs" => mark!("docs-rs.png"),
        "duckduckgo.com" => mark!("duckduckgo.png"),
        "ebay.com" => mark!("ebay.png"),
        "images.google.com" => mark!("google-images.png"),
        "maps.google.com" => mark!("google-maps.png"),
        "news.ycombinator.com" => mark!("hackernews.png"),
        "archive.org" => mark!("internet-archive.png"),
        "kagi.com" => mark!("kagi.png"),
        "developer.mozilla.org" => mark!("mdn.png"),
        "perplexity.ai" => mark!("perplexity.png"),
        "stackoverflow.com" => mark!("stackoverflow.png"),
        "startpage.com" => mark!("startpage.png"),
        "translate.google.com" => mark!("translate.png"),
        "twitch.tv" => mark!("twitch.png"),
        "wolframalpha.com" => mark!("wolframalpha.png"),
        "tv.apple.com" => small!("appletv.rgba"),
        "max.com" | "hbomax.com" => small!("hbomax.rgba"),
        "disneyplus.com" => small!("disneyplus.rgba"),
        "netflix.com" => small!("netflix.rgba"),
        "skyshowtime.com" => small!("skyshowtime.rgba"),
        "paramountplus.com" => small!("paramountplus.rgba"),
        "canalplus.com" => small!("canalplus.rgba"),
        "play.google.com" => small!("google-play.rgba"),
        "music.apple.com" => small!("apple-music.rgba"),
        "deezer.com" => small!("deezer.rgba"),
        "soundcloud.com" => small!("soundcloud.rgba"),
        "bandcamp.com" => small!("bandcamp.rgba"),
        "store.steampowered.com" => small!("steam.rgba"),
        "playstation.com" => small!("playstation.rgba"),
        "xbox.com" => small!("xbox.rgba"),
        "gog.com" => small!("gog.rgba"),
        "vimeo.com" => small!("vimeo.rgba"),
        "rottentomatoes.com" => small!("rottentomatoes.rgba"),
        "metacritic.com" => small!("metacritic.rgba"),
        "filmweb.pl" => small!("filmweb.rgba"),
        "goodreads.com" => small!("goodreads.rgba"),
        "apps.microsoft.com" => small!("microsoft-store.rgba"),
        "primevideo.com" => small!("primevideo.rgba"),
        "imdb.com" => small!("imdb.rgba"),
        "nintendo.com" => small!("nintendo.rgba"),
        "tripadvisor.com" => small!("tripadvisor.rgba"),
        "crunchyroll.com" => small!("crunchyroll.rgba"),
        "letterboxd.com" => small!("letterboxd.rgba"),
        "tidal.com" => small!("tidal.rgba"),
        "businessinsider.com" => small!("businessinsider.rgba"),
        _ => return None,
    };
    decode(bytes, 96)
}

/// The site part of an address, for icons and quiet labels.
pub fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    // Every one of them, as what keeps a list of sites expects.
    Some(host.trim_start_matches("www.").to_owned())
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

/// A picture made small enough to be kept in what one writes, as a JPEG.
pub fn small_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    const MOST: usize = 384 * 1024;
    let mut picture = pixels(bytes, 1600)?;
    // What was clear is paper.
    for pixel in picture.pixels_mut() {
        let a = u32::from(pixel[3]);
        for c in 0..3 {
            pixel[c] = ((u32::from(pixel[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
        pixel[3] = 255;
    }
    let picture = image::DynamicImage::ImageRgba8(picture).into_rgb8();
    [85, 70, 50].into_iter().find_map(|quality| {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&picture)
            .ok()?;
        (out.len() <= MOST).then_some(out)
    })
}

pub(crate) fn pixels(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    zephium_canvas::thumbnail(bytes, side, 16384, 256 << 20)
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

/// A site's icon as it is kept.
pub fn site_mark(rgba: Vec<u8>) -> Option<RenderImage> {
    zephium_core::icon::validated_rgba32(&rgba)?;
    RgbaImage::from_raw(32, 32, rgba).map(render)
}

/// The top of a page, in the shape of a tile.
pub fn glance(page: &RgbaImage) -> RenderImage {
    let (wide, high) = page.dimensions();
    let high = high.min(wide * 5 / 8).max(1);
    render(image::imageops::crop_imm(page, 0, 0, wide, high).to_image())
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

/// Whether two pictures of a page show the same under a point, so that a press
/// on the one may be given to the page the other was just taken of. `at` is in
/// shares of the page's width and height, `high` its height over its width.
pub fn same_spot(seen: &RenderImage, now: &RenderImage, at: (f32, f32), high: f32) -> bool {
    let (Some(seen), Some(now)) = (spot(seen, at, high), spot(now, at, high)) else {
        return false;
    };
    let apart = seen
        .iter()
        .zip(&now)
        .map(|(a, b)| u32::from(a.abs_diff(*b)));
    let (mut all, mut far) = (0, 0);
    for d in apart {
        all += d;
        far += usize::from(d > 40);
    }
    // Room for how two pictures of the same thing differ, none for a sheet
    // over it or for words that have moved.
    all <= 6 * seen.len() as u32 && far <= seen.len() / 32
}

/// How light the page is around a point, in small squares.
fn spot(image: &RenderImage, at: (f32, f32), high: f32) -> Option<Vec<u8>> {
    const CELLS: usize = 12;
    /// The side of what is compared, in widths of the page.
    const SIDE: f32 = 0.12;
    let size = image.size(0);
    let (width, height) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
    let bytes = image.as_bytes(0)?;
    if width == 0 || height == 0 || bytes.len() < width * height * 4 {
        return None;
    }
    // A picture lies over its page from the top left and covers it.
    let per = (1. / width as f32).max(high / height as f32);
    let (x, y) = (at.0 - SIDE / 2., at.1 * high - SIDE / 2.);
    let step = SIDE / CELLS as f32;
    // The pixels a square lies on and how much of each, so that pictures of
    // two sizes are weighed alike.
    let under = |from: f32, most: usize| {
        let (low, up) = (
            (from / per).clamp(0., most as f32),
            ((from + step) / per).clamp(0., most as f32),
        );
        let (first, last) = (
            (low as usize).min(most - 1),
            (up.ceil() as usize).clamp(1, most),
        );
        (first..last.max(first + 1)).map(move |i| {
            let part = up.min(i as f32 + 1.) - low.max(i as f32);
            (i, part.max(0.001))
        })
    };
    let mut cells = Vec::with_capacity(CELLS * CELLS);
    for row in 0..CELLS {
        for column in 0..CELLS {
            let (mut sum, mut all) = (0., 0.);
            for (line, high) in under(y + row as f32 * step, height) {
                for (at, wide) in under(x + column as f32 * step, width) {
                    let pixel = &bytes[(line * width + at) * 4..][..3];
                    let [b, g, r] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
                    sum += (b * 0.11 + g * 0.59 + r * 0.3) * high * wide;
                    all += high * wide;
                }
            }
            cells.push((sum / all) as u8);
        }
    }
    Some(cells)
}

#[test]
fn a_press_goes_on_only_to_a_page_that_looks_as_it_did() {
    // Stripes as of lines of words, at either of the sizes pictures are kept.
    // Short lines, each a little further in than the last.
    let page = |shift: u32, shade: u8| {
        RgbaImage::from_fn(960, 720, |x, y| {
            let line = y / 20 + shift;
            let ink = line.is_multiple_of(2) && (x + line * 37) % 240 < 150;
            image::Rgba([if ink { 40 } else { 230 }.min(shade); 4])
        })
    };
    let small = |page: RgbaImage| render(image::imageops::thumbnail(&page, 336, 252));
    let at = (0.5, 0.4);
    let seen = render(page(0, 255));
    assert!(same_spot(&seen, &render(page(0, 255)), at, 0.75));
    assert!(same_spot(&seen, &small(page(0, 255)), at, 0.75));
    assert!(same_spot(&small(page(0, 255)), &seen, at, 0.75));
    // Scrolled on by a line, or dimmed behind a sheet.
    assert!(!same_spot(&seen, &render(page(1, 255)), at, 0.75));
    assert!(!same_spot(&seen, &small(page(1, 255)), at, 0.75));
    assert!(!same_spot(&seen, &render(page(0, 120)), at, 0.75));
}

#[test]
fn a_picture_of_a_page_that_had_drawn_nothing_is_not_taken() {
    use image::codecs::jpeg::JpegEncoder;
    let taken = |page: &image::RgbImage| {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 60)
            .encode_image(page)
            .unwrap();
        page_snapshot(&bytes).is_some()
    };
    let flat = |shade| image::RgbImage::from_pixel(478, 300, image::Rgb([shade; 3]));
    assert!(!taken(&flat(255)));
    assert!(!taken(&flat(18)));
    // A spinner alone is not a page yet.
    let mut page = flat(255);
    let dot = |page: &mut image::RgbImage, x: u32, y: u32, wide: u32, high: u32| {
        for (x, y) in (x..x + wide).flat_map(|x| (y..y + high).map(move |y| (x, y))) {
            page.put_pixel(x, y, image::Rgb([30, 30, 30]));
        }
    };
    dot(&mut page, 232, 144, 14, 14);
    assert!(!taken(&page));
    // A heading and two lines on an empty ground are one.
    dot(&mut page, 40, 60, 150, 14);
    for row in [96, 118] {
        for word in 0..9 {
            dot(&mut page, 40 + word * 30, row, 22, 7);
        }
    }
    assert!(taken(&page));
}

#[cfg(windows)]
#[test]
fn failed_pdf_covers_retry_once_across_sizes_without_blocking_other_cards() {
    let mut media = Media::default();
    let id = CardId::generate();
    let other = CardId::generate();
    let mut attempts = 0;
    for side in [512, 768, 1024, 512, 768] {
        if media.needs_cover(id, side) {
            attempts += 1;
            media.cover_failed(id);
        }
        assert!(media.needs_cover(other, side));
        assert!(media.needs_picture(id, side));
    }
    assert_eq!(attempts, 2);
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

#[cfg(test)]
impl Media {
    /// A page that was seen, as it looked.
    pub(crate) fn pretend_seen(&mut self, id: CardId, image: RenderImage) {
        let image = Arc::new(image);
        self.small
            .insert_beside(id, image.clone(), bytes(&image), |_| true, drop);
        self.clear.insert(id);
    }
}

#[test]
fn a_page_with_a_hole_where_its_picture_was_is_still_drawing() {
    let page = |high: u32| {
        let ink = |_, y| image::Rgba([if y < high { 60 } else { 255 }; 4]);
        page_sizes(RgbaImage::from_fn(600, 400, ink)).expect("something is drawn")
    };
    let id = CardId::generate();
    let mut media = Media::default();
    assert!(!media.shows_less(id, &page(40)));
    media.drawn.insert(id, page(180).drawn);
    assert!(media.shows_less(id, &page(40)));
    // A little less is another day on the same page.
    assert!(!media.shows_less(id, &page(140)));
}

#[test]
fn a_site_is_written_as_the_lists_of_sites_keep_it() {
    use zephium_core::preferences::value_allowed;
    let site = site("https://www.www.example.com/watch").expect("a site");
    assert_eq!(site, "example.com");
    assert!(value_allowed("performance.exceptions", &site));
}
