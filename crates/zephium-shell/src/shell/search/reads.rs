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
const KEPT: usize = 24 << 20;
const FACES: usize = 10 << 20;

struct Ready {
    image: Arc<RenderImage>,
    ground: Option<Hsla>,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Reads {
    pub reader: Option<Arc<Pictures>>,
    pages: HashMap<Url, Task<()>>,
    /// Pictures on their way; dropping one stops the read.
    coming: HashMap<Url, Task<()>>,
    ready: Cache<Url, Ready, KEPT>,
    failed: HashSet<Url>,
    faces: Cache<u64, Arc<RenderImage>, FACES>,
    next_face: u64,
    /// What each thing on the map shows, so a better picture that is found
    /// later does not take the place of one already seen.
    shown: HashMap<u64, Url>,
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

impl Reads {
    pub fn clear(&mut self, except: Option<&Arc<RenderImage>>, cx: &mut Context<SearchLayer>) {
        for Ready { image, .. } in self.ready.drain() {
            if except.is_none_or(|e| !Arc::ptr_eq(e, &image)) {
                cx.drop_image(image, None);
            }
        }
        self.coming.clear();
        self.failed.clear();
        self.pages.clear();
        self.shown.clear();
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

    /// The first of `candidates` that is there, or may still come.
    pub fn look(&self, key: u64, candidates: &[Picture], waiting: bool) -> Seen {
        if let Some(url) = self.shown.get(&key)
            && self.ready.get(url).is_some()
        {
            return Seen::Ready(url.clone());
        }
        for picture in candidates {
            if self.ready.get(&picture.url).is_some() {
                return Seen::Ready(picture.url.clone());
            }
            if self.reader.is_some() && !self.failed(picture) {
                return Seen::Coming;
            }
        }
        if waiting && self.reader.is_some() {
            Seen::Coming
        } else {
            Seen::None
        }
    }

    pub fn ready(&self, url: &Url) -> Option<(&Arc<RenderImage>, Option<Hsla>, Instant)> {
        let Ready { image, ground, at } = self.ready.get(url)?;
        Some((image, *ground, *at))
    }

    pub fn failed(&self, picture: &Picture) -> bool {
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

    pub fn show(&mut self, key: u64, url: &Url) {
        self.used.insert(url.clone());
        self.shown.entry(key).or_insert_with(|| url.clone());
    }
}

/// Runs `work` beside the interface and stops it when nobody waits for it.
pub(in crate::shell) async fn beside<T: Send + 'static>(
    time: Duration,
    work: impl Future<Output = Option<T>> + Send + 'static,
) -> Option<T> {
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
            let (reader, page) = (reader.clone(), url.clone());
            let task = cx.spawn(async move |this, cx| {
                let read = page.clone();
                let detail =
                    beside(PAGE_TIME, async move { reader.detail(&read).await.ok() }).await;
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
        if engine {
            cx.notify();
        } else {
            self.tell(cx);
        }
    }

    /// Loads the first of `candidates` that can be had, `side` pixels large.
    pub(super) fn load(&mut self, candidates: &[Picture], side: u32, cx: &mut Context<Self>) {
        let Some(reader) = self.reads.reader.clone() else {
            return;
        };
        let Some(picture) = candidates.iter().find(|p| !self.reads.failed(p)) else {
            return;
        };
        let url = &picture.url;
        if self.reads.coming.len() >= PICTURES
            || self.reads.coming.contains_key(url)
            || self.reads.ready.get(url).is_some()
        {
            return;
        }
        let wanted = picture.clone();
        let url = picture.url.clone();
        let task = cx.spawn(async move |this, cx| {
            let image = beside(PICTURE_TIME, async move {
                let bytes = reader.fetch(&wanted).await.ok()?.image().bytes;
                tokio::task::spawn_blocking(move || {
                    let image = crate::media::decode(&bytes, side)?;
                    let size = image.size(0);
                    // An icon where a picture should be would only be blown up.
                    if side > ICON && size.width.0.min(size.height.0) < SMALLEST {
                        return None;
                    }
                    let ground = ground(&image);
                    Some((Arc::new(image), ground))
                })
                .await
                .ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let reads = &mut this.reads;
                reads.coming.remove(&url);
                match image {
                    Some((image, ground)) => {
                        let size = bytes(&image);
                        let at = Instant::now();
                        let ready = Ready { image, ground, at };
                        let used = &reads.used;
                        let held = |url: &Url| used.contains(url);
                        reads.ready.insert_beside(url, ready, size, held, |old| {
                            cx.drop_image(old.image, None);
                        });
                    }
                    None => {
                        reads.failed.insert(url);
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
