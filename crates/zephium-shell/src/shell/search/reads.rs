//! What the map reads by itself: the pages behind the results, for what they
//! say about themselves, and the pictures. Nothing here costs a search.

use super::*;
use std::future::Future;
use url::Url;
use zephium_search::{Picture, Pictures};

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
/// Pictures kept ready to draw.
const KEPT: usize = 72;

enum Load {
    Coming(#[allow(dead_code, reason = "dropping it stops the read")] Task<()>),
    Ready {
        image: Arc<RenderImage>,
        ground: Option<Hsla>,
        at: Instant,
    },
    Failed,
}

#[derive(Default)]
pub(super) struct Reads {
    pub reader: Option<Arc<Pictures>>,
    pages: HashMap<Url, Task<()>>,
    pictures: HashMap<Url, Load>,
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
        for (_, load) in self.pictures.drain() {
            if let Load::Ready { image, .. } = load
                && except.is_none_or(|e| !Arc::ptr_eq(e, &image))
            {
                cx.drop_image(image, None);
            }
        }
        self.pages.clear();
        self.shown.clear();
        self.used.clear();
    }

    /// The first of `candidates` that is there, or may still come.
    pub fn look(&self, key: u64, candidates: &[Picture], waiting: bool) -> Seen {
        if let Some(url) = self.shown.get(&key)
            && matches!(self.pictures.get(url), Some(Load::Ready { .. }))
        {
            return Seen::Ready(url.clone());
        }
        for picture in candidates {
            match self.pictures.get(&picture.url) {
                Some(Load::Failed) => {}
                Some(Load::Ready { .. }) => return Seen::Ready(picture.url.clone()),
                Some(Load::Coming(_)) | None if self.reader.is_some() => return Seen::Coming,
                _ => {}
            }
        }
        if waiting && self.reader.is_some() {
            Seen::Coming
        } else {
            Seen::None
        }
    }

    pub fn ready(&self, url: &Url) -> Option<(&Arc<RenderImage>, Option<Hsla>, Instant)> {
        match self.pictures.get(url)? {
            Load::Ready { image, ground, at } => Some((image, *ground, *at)),
            _ => None,
        }
    }

    pub fn failed(&self, picture: &Picture) -> bool {
        matches!(self.pictures.get(&picture.url), Some(Load::Failed))
    }

    /// Whether any page or picture is still on its way.
    pub fn reading(&self) -> bool {
        !self.pages.is_empty() || self.pictures.values().any(|l| matches!(l, Load::Coming(_)))
    }

    /// Whether a picture still comes in.
    pub fn arriving(&self, takes: Duration) -> bool {
        self.pictures
            .values()
            .any(|l| matches!(l, Load::Ready { at, .. } if at.elapsed() < takes))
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
    pub(super) fn read_on(&mut self, cx: &mut Context<Self>) {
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
            let (reader, page) = (reader.clone(), url.clone());
            let task = cx.spawn(async move |this, cx| {
                let read = page.clone();
                let detail =
                    beside(PAGE_TIME, async move { reader.detail(&read).await.ok() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.reads.pages.remove(&page);
                    if let Some(now) = &mut this.now {
                        now.details.insert(page, detail);
                    }
                    this.tell(cx);
                });
            });
            self.reads.pages.insert(url.clone(), task);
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
        let coming = |l: &&Load| matches!(l, Load::Coming(_));
        if self.reads.pictures.contains_key(&picture.url)
            || self.reads.pictures.values().filter(coming).count() >= PICTURES
        {
            return;
        }
        if self.reads.pictures.len() >= KEPT {
            let used = &self.reads.used;
            let idle = self.reads.pictures.iter().find_map(|(url, load)| {
                (matches!(load, Load::Ready { .. }) && !used.contains(url)).then(|| url.clone())
            });
            let Some(idle) = idle else { return };
            if let Some(Load::Ready { image, .. }) = self.reads.pictures.remove(&idle) {
                cx.drop_image(image, None);
            }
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
                let load = match image {
                    Some((image, ground)) => Load::Ready {
                        image,
                        ground,
                        at: Instant::now(),
                    },
                    None => Load::Failed,
                };
                let gone = matches!(load, Load::Failed);
                this.reads.pictures.insert(url, load);
                // Whatever kept a place for it closes up.
                if gone {
                    this.lay(cx);
                }
                cx.notify();
            });
        });
        self.reads
            .pictures
            .insert(picture.url.clone(), Load::Coming(task));
    }
}
