//! What the map reads by itself: the pages behind the results, for what they
//! say about themselves, and the pictures. Nothing here costs a search.

use super::*;
use std::future::Future;
use url::Url;
use zephium_search::{Picture, Pictures};

use crate::media::{bytes, Cache};

use gpui::Hsla;

/// Pages read at once, and pictures.
const PAGES: usize = 5;
const PICTURES: usize = 6;
/// A page that takes longer says nothing here.
const PAGE_TIME: Duration = Duration::from_secs(4);
const PICTURE_TIME: Duration = Duration::from_secs(8);
/// How large the mark of a site is read.
pub(in crate::shell) const ICON: u32 = 64;
const SMALLEST: i32 = 110;
/// Bytes of pictures kept ready to draw, and of the faces of earlier searches.
const KEPT: usize = crate::media::PICTURE_BYTES;
const FACES: usize = 10 << 20;

#[derive(Clone)]
struct Ready {
    revision: u64,
    image: Arc<RenderImage>,
    ground: Option<Hsla>,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Reads {
    pub reader: Option<Arc<Pictures>>,
    /// Optional reads of public pages and their artwork share the first map's deadline.
    pub(super) until: Option<Instant>,
    pub(super) pages: HashMap<Url, Task<()>>,
    /// Pictures on their way; dropping one stops the read.
    coming: HashMap<Url, Task<()>>,
    ready: Cache<Url, Ready, KEPT>,
    previous: crate::media::Previous<Url, Ready>,
    failed: HashSet<Url>,
    captured: HashSet<Url>,
    faces: Cache<u64, Arc<RenderImage>, FACES>,
    next_face: u64,
    /// One owner per photograph, even when it came from several results.
    assigned: HashMap<u64, Picture>,
    pub(super) credit: Option<(&'static str, String)>,
    /// Drawn in this frame, so never let go for another.
    used: HashSet<Url>,
}

/// What there is of a picture.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Seen {
    None,
    Coming,
    Ready(Url),
}

pub(super) fn shows_picture(topic: Topic) -> bool {
    !matches!(
        topic,
        Topic::News
            | Topic::Filings
            | Topic::Papers
            | Topic::Discussions
            | Topic::Figures
            | Topic::Money
            | Topic::Picks
            | Topic::Leaders
    )
}

/// Prepared on the search worker. Only the current map owns these images.
#[derive(Clone)]
pub(in crate::shell) struct Prepared {
    pub subject: Arc<Subject>,
    tiles: Vec<(Url, Ready)>,
}
impl Prepared {
    pub fn new(mut subject: Subject) -> Self {
        let tiles = subject
            .take_tiles()
            .into_iter()
            .filter_map(|tile| {
                let zephium_search::PageTile {
                    url,
                    width,
                    height,
                    rgba,
                } = Arc::unwrap_or_clone(tile);
                let image = Arc::new(crate::media::render(image::RgbaImage::from_raw(
                    width, height, rgba,
                )?));
                if crate::media::sparse(&image) {
                    return None;
                }
                let ground = ground(&image);
                let revision = zephium_core::home::picture_revision(image.as_bytes(0)?);
                Some((
                    url,
                    Ready {
                        image,
                        ground,
                        revision,
                        at: Instant::now(),
                    },
                ))
            })
            .collect();
        Self {
            subject: Arc::new(subject),
            tiles,
        }
    }
}
impl Reads {
    pub(in crate::shell) fn receive(
        &mut self,
        prepared: Prepared,
        cx: &mut Context<SearchLayer>,
    ) -> Arc<Subject> {
        for (url, ready) in prepared.tiles {
            if self.captured.contains(&url) && self.ready.get(&url).is_some() {
                continue;
            }
            let size = bytes(&ready.image);
            self.captured.insert(url.clone());
            self.failed.remove(&url);
            self.ready
                .insert(url, ready, size, |old| cx.drop_image(old.image, None));
        }
        prepared.subject
    }

    pub(super) fn captured(&self, url: &Url) -> bool {
        self.captured.contains(url)
    }

    pub(super) fn page_pictures(&mut self, subject: &Subject) {
        for url in subject.page_pictures() {
            self.captured.insert(url.clone());
            if self.ready.get(url).is_none() {
                self.failed.insert(url.clone());
            }
        }
    }

    #[cfg(feature = "check-app")]
    pub(super) fn drawn(&self, url: &Url) -> bool {
        self.used.contains(url)
    }

    pub(super) fn leave(&mut self, card: Option<CardId>, cx: &mut Context<SearchLayer>) {
        if let Some(id) = card {
            self.previous
                .leave(id, &mut self.ready, &self.used, |v| v.image.clone(), cx);
        }
    }

    pub(super) fn restore(&mut self, id: CardId) {
        self.previous.restore(id, &mut self.ready);
    }

    pub fn clear(&mut self, except: Option<&Arc<RenderImage>>, cx: &mut Context<SearchLayer>) {
        for Ready { image, .. } in self.ready.drain() {
            if except.is_none_or(|e| !Arc::ptr_eq(e, &image)) {
                cx.drop_image(image, None);
            }
        }
        self.until = None;
        self.coming.clear();
        self.failed.clear();
        self.captured.clear();
        self.pages.clear();
        self.assigned.clear();
        self.credit = None;
        self.used.clear();
    }

    /// Keeps what an earlier search is known by.
    pub fn keep_face(&mut self, face: Arc<RenderImage>, cx: &mut Context<SearchLayer>) -> u64 {
        self.next_face += 1;
        let size = bytes(&face);
        self.faces
            .insert(self.next_face, face, size, |old| cx.drop_image(old, None));
        self.next_face
    }

    pub fn face(&self, id: u64) -> Option<&Arc<RenderImage>> {
        self.faces.get(&id)
    }

    pub fn drop_face(&mut self, id: u64, cx: &mut Context<SearchLayer>) {
        if let Some(face) = self.faces.remove(&id) {
            cx.drop_image(face, None);
        }
    }

    #[cfg(test)]
    pub(super) fn prime(&mut self, url: Url, sample: u8) {
        let tile = image::RgbaImage::from_pixel(4, 4, image::Rgba([sample, 0, 0, 255]));
        let image = Arc::new(crate::media::render(tile));
        let revision = zephium_core::home::picture_revision(image.as_bytes(0).unwrap());
        self.ready.insert(
            url,
            Ready {
                revision,
                image,
                ground: None,
                at: Instant::now(),
            },
            64,
            |_| {},
        );
    }

    // Reserve only the chosen candidate. The subject has first choice,
    // followed by articles and then the mosaic. Failed choices release it.
    pub fn assign(&mut self, story: &Story) {
        let mut used = HashSet::new();
        let mut pixels = HashSet::new();
        let mut assigned = HashMap::new();
        let mut reserve = |id, pictures: &[Picture], video: Option<&zephium_search::Entry>| {
            let shown = self.assigned.get(&id).filter(|p| {
                self.ready.get(&p.url).is_some()
                    && pictures.iter().any(|candidate| candidate.url == p.url)
            });
            if let Some(p) = shown.into_iter().chain(pictures).find(|p| {
                !self.failed.contains(&p.url)
                    && used.insert(p.url.clone())
                    && (!self.captured(&p.url)
                        || self
                            .ready
                            .get(&p.url)
                            .is_none_or(|r| pixels.insert(r.revision)))
            }) {
                assigned.insert(id, p.clone());
            } else if let Some(still) = video.and_then(zephium_search::Entry::video_still)
                && !self.failed(&still)
                && used.insert(still.url.clone())
            {
                assigned.insert(id, still);
            }
        };
        reserve(key("subject"), &story.about.pictures, None);
        for b in &story.branches {
            if shows_picture(b.topic) {
                for entry in &b.entries {
                    reserve(
                        key(&entry.id),
                        &entry.pictures,
                        (b.topic == Topic::Videos).then_some(entry),
                    );
                }
            }
        }
        // Reuse the review photo or the same video tile, including a
        // captured frame. No second request or duplicate decoded image.
        self.credit = None;
        let subject = key("subject");
        if story.about.model && !assigned.contains_key(&subject) {
            for (topic, entry) in story.model_media() {
                let id = key(&entry.id);
                let Some(picture) = assigned.get(&id).cloned() else {
                    continue;
                };
                let Some(site) = entry.url.as_ref().and_then(Url::host_str) else {
                    continue;
                };
                let label = if topic == Topic::Videos {
                    "Video still"
                } else {
                    assigned.remove(&id);
                    "Photo"
                };
                assigned.insert(subject, picture);
                self.credit = Some((label, site.trim_start_matches("www.").to_owned()));
                break;
            }
        }
        self.assigned = assigned;
    }

    pub fn look(&self, key: u64, waiting: bool) -> Seen {
        let picture = self.assigned.get(&key);
        if let Some(p) = picture
            && self.ready.get(&p.url).is_some()
        {
            Seen::Ready(p.url.clone())
        } else if (waiting || picture.is_some()) && self.reader.is_some() {
            Seen::Coming
        } else {
            Seen::None
        }
    }

    pub fn picture(&self, key: u64) -> Option<&Picture> {
        self.assigned.get(&key)
    }

    pub fn ready(&self, url: &Url) -> Option<(&Arc<RenderImage>, Option<Hsla>, Instant)> {
        let Ready {
            image, ground, at, ..
        } = self.ready.get(url)?;
        Some((image, *ground, *at))
    }

    fn failed(&self, picture: &Picture) -> bool {
        self.failed.contains(&picture.url)
    }

    /// Whether any page or picture is still on its way.
    pub fn reading(&self) -> bool {
        !self.pages.is_empty() || !self.coming.is_empty()
    }

    /// Whether a picture still comes in.
    pub fn arriving(&self, takes: Duration) -> bool {
        self.ready.values().any(|r| r.at.elapsed() < takes)
    }

    pub fn frame(&mut self) {
        self.used.clear();
    }

    pub fn trim(&mut self, cx: &mut Context<SearchLayer>) {
        self.ready.trim(
            |url| self.used.contains(url) || self.captured.contains(url),
            |old| cx.drop_image(old.image, None),
        );
        self.previous.share_budget(&self.ready);
    }

    pub fn show(&mut self, url: &Url) {
        self.used.insert(url.clone());
    }
}

/// Runs `work` beside the interface and stops it when nobody waits for it.
pub(in crate::shell) async fn beside<T: Send + 'static>(
    time: Duration,
    work: impl Future<Output = Option<T>> + Send + 'static,
) -> Option<T> {
    if time.is_zero() {
        return None;
    }
    let mut set = tokio::task::JoinSet::new();
    set.spawn(async move { tokio::time::timeout(time, work).await.ok().flatten() });
    set.join_next().await?.ok()?
}

/// The tone around a thing photographed alone, when its whole rim has one.
/// A mark without a ground gets the one it can be seen on.
pub(in crate::shell) fn ground(image: &RenderImage) -> Option<Hsla> {
    let size = image.size(0);
    let (w, h) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
    let bytes = image.as_bytes(0)?;
    if w < 8 || h < 8 || bytes.len() < w * h * 4 {
        return None;
    }
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        [bytes[i + 2], bytes[i + 1], bytes[i], bytes[i + 3]]
    };
    let (right, bottom) = (w - 1, h - 1);
    let rim: Vec<[u8; 4]> = (0..=8)
        .flat_map(|i| {
            let (x, y) = (right * i / 8, bottom * i / 8);
            [at(x, 0), at(x, bottom), at(0, y), at(right, y)]
        })
        .collect();
    let clear = rim.iter().filter(|p| p[3] < 32).count();
    if clear * 3 > rim.len() {
        let mut light = (0f32, 0f32);
        for p in bytes[..w * h * 4].as_chunks::<4>().0.iter().step_by(7) {
            let a = f32::from(p[3]);
            light.0 += (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])) / 3. * a;
            light.1 += a;
        }
        let dark = light.1 > 0. && light.0 / light.1 < 150.;
        return Some(zephium_ui::parts::found::ground_for(dark));
    }
    let first = rim[0];
    let near = |p: &[u8; 4]| (0..3).all(|i| p[i].abs_diff(first[i]) <= 7) && p[3] > 250;
    rim.iter().all(near).then(|| {
        gpui::Rgba {
            r: f32::from(first[0]) / 255.,
            g: f32::from(first[1]) / 255.,
            b: f32::from(first[2]) / 255.,
            a: 1.,
        }
        .into()
    })
}

impl SearchLayer {
    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub(in crate::shell) fn picture_bytes(&self) -> usize {
        self.reads
            .ready
            .values()
            .chain(self.reads.previous.values().flat_map(|card| card.values()))
            .map(|r| bytes(&r.image))
            .sum::<usize>()
            + self.reads.faces.values().map(|r| bytes(r)).sum::<usize>()
    }

    fn read_time(&self, fallback: Duration) -> Duration {
        if let Some(until) = self.reads.until
            && self.subject().is_some_and(|s| s.engine().is_some())
        {
            return until
                .saturating_duration_since(Instant::now())
                .min(fallback);
        }
        fallback
    }

    /// Reads the pages the story would be better with.
    pub(super) fn read_on(&mut self, seen: Rect, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone() else {
            return;
        };
        let Some(now) = &self.now else { return };
        for url in &now.story.wants {
            if self.reads.pages.len() >= PAGES {
                break;
            }
            if now.details.answered(url) || self.reads.pages.contains_key(url) {
                continue;
            }
            if now.subject.as_ref().is_some_and(|s| s.engine().is_some()) {
                let visible = |rect| seen.overlaps(self.world(rect));
                let subject =
                    now.story.about.url.as_ref() == Some(url) && visible(self.laid.map.subject);
                let result = self.laid.map.arms.iter().enumerate().any(|(a, arm)| {
                    arm.cells.iter().enumerate().any(|(i, r)| {
                        visible(*r) && self.entry(a, i).and_then(|e| e.url.as_ref()) == Some(url)
                    })
                });
                if !subject && !result {
                    continue;
                }
            }
            let time = self.read_time(PAGE_TIME);
            let (reader, page) = (reader.clone(), url.clone());
            let task = cx.spawn(async move |this, cx| {
                let read = page.clone();
                let detail = beside(time, async move { reader.detail(&read).await.ok() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.receive_detail(page, detail, cx);
                });
            });
            self.reads.pages.insert(url.clone(), task);
        }
    }

    pub(in crate::shell) fn receive_detail(
        &mut self,
        page: Url,
        detail: Option<zephium_search::Detail>,
        cx: &mut Context<Self>,
    ) {
        self.reads.pages.remove(&page);
        let Some(now) = &mut self.now else { return };
        let engine = now.subject.as_ref().is_some_and(|s| s.engine().is_some());
        if engine {
            now.story.fill_page(&page, detail.as_ref());
        }
        now.details.insert(page, detail);
        if let Some(subject) = now.subject.as_ref().filter(|_| engine) {
            now.story.select_pictures(subject, &now.details);
            self.reads.assign(&now.story);
            now.remeasure = true;
            cx.notify();
        } else {
            self.tell(cx);
        }
    }

    /// Load the chosen picture only once it is in view.
    pub(super) fn load(&mut self, picture: &Picture, side: u32, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone() else {
            return;
        };
        if self.reads.captured(&picture.url) || self.reads.failed(picture) {
            return;
        }
        let url = &picture.url;
        if self.reads.coming.len() >= PICTURES
            || self.reads.coming.contains_key(url)
            || self.reads.ready.get(url).is_some()
        {
            return;
        }
        let time = self.read_time(PICTURE_TIME);
        let wanted = picture.clone();
        let url = picture.url.clone();
        let task = cx.spawn(async move |this, cx| {
            let image = beside(time, async move {
                let fetched = reader.fetch(&wanted).await.ok()?.image();
                tokio::task::spawn_blocking(move || {
                    let image = crate::media::decode(&fetched.bytes, side)?;
                    let size = image.size(0);
                    // An icon where a picture should be would only be blown up.
                    if side > ICON
                        && (size.width.0.min(size.height.0) < SMALLEST
                            || crate::media::sparse(&image))
                    {
                        return None;
                    }
                    let ground = ground(&image);
                    Some((Arc::new(image), ground, fetched.key))
                })
                .await
                .ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let reads = &mut this.reads;
                reads.coming.remove(&url);
                let image = image.filter(|(_, _, revision)| {
                    side == ICON || !reads.ready.values().any(|r| r.revision == *revision)
                });
                match image {
                    Some((image, ground, revision)) => {
                        let size = bytes(&image);
                        let at = Instant::now();
                        let ready = Ready {
                            image,
                            ground,
                            at,
                            revision,
                        };
                        let used = &reads.used;
                        let held = |url: &Url| used.contains(url) || reads.captured.contains(url);
                        reads.ready.insert_beside(url, ready, size, held, |old| {
                            cx.drop_image(old.image, None);
                        });
                    }
                    None => {
                        reads.failed.insert(url);
                        if let Some(now) = &mut this.now {
                            reads.assign(&now.story);
                            now.remeasure = true;
                        }
                        if !this.subject().is_some_and(|s| s.engine().is_some()) {
                            this.lay(cx);
                        }
                    }
                }
                cx.notify();
            });
        });
        self.reads.coming.insert(picture.url.clone(), task);
    }
}
