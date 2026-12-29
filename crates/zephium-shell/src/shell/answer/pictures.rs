//! What the pages behind an answer look like, read from the pages
//! themselves, as the search map reads them.

use url::Url;
use zephium_search::Pictures;
use zephium_ui::parts::found::Still;
use zephium_ui::tokens::motion;

use super::layer::AnswerLayer;
use super::*;
use crate::shell::search::reads::{beside, ICON};

/// Pages read at once, and kept.
const AT_ONCE: usize = 4;
const KEPT: usize = 32;
const TIME: Duration = Duration::from_secs(9);
/// As large as a picture is ever drawn.
const SIDE: u32 = 960;
const SMALLEST: i32 = 110;
/// How high the top of a whole page is kept, to its width.
const TOP: f32 = 1.7;

/// The picture as it is kept: a whole page as wide as any other, and only its
/// top, for no more of it is ever seen.
fn decoded(bytes: &[u8]) -> Option<RenderImage> {
    let picture = crate::media::pixels(bytes, SIDE)?;
    let (wide, high) = picture.dimensions();
    let top = |wide: u32| (wide as f32 * TOP) as u32;
    if high <= top(wide) {
        return Some(crate::media::render(picture));
    }
    let side = (SIDE * high / wide.max(1)).min(SIDE * 6);
    let page = crate::media::pixels(bytes, side)?;
    let wide = page.width();
    let page = image::imageops::crop_imm(&page, 0, 0, wide, page.height().min(top(wide)));
    Some(crate::media::render(page.to_image()))
}

struct Ready {
    image: Arc<RenderImage>,
    ground: Option<gpui::Hsla>,
    /// Which photograph it is, if it is one.
    photo: Option<u64>,
    at: Instant,
}

/// What a page has to show of what it is about.
pub(super) enum Shot {
    Photo(Still, u64),
    /// Not known yet.
    Waits,
    None,
}

// Keep the same decoded budget as the map. A visible picture stays pinned
// until it leaves the frame, even when the answer has many illustrations.
#[derive(Default)]
pub(super) struct Looks {
    reader: Option<Arc<Pictures>>,
    coming: HashMap<String, gpui::Task<()>>,
    failed: HashSet<String>,
    /// Pages whose picture shows nothing of what they are about.
    plain: HashSet<String>,
    ready: crate::media::Cache<String, Ready, { crate::media::PICTURE_BYTES }>,
    used: HashSet<String>,
    previous: crate::media::Previous<String, Ready>,
}

impl Looks {
    pub fn reading(&self) -> bool {
        !self.coming.is_empty()
    }
    pub fn arriving(&self) -> bool {
        self.ready.values().any(|r| r.at.elapsed() < motion::open())
    }
    /// All of it for a layer of its own. What comes next begins anew.
    pub fn hand_over(&mut self) -> Self {
        let mut next = Self::default();
        next.share_reader(self);
        std::mem::replace(self, next)
    }
    pub fn share_reader(&mut self, of: &Self) {
        self.reader = of.reader.clone();
    }
    pub fn reads_with(&self) -> Option<Arc<Pictures>> {
        self.reader.clone()
    }
    pub fn read_with(&mut self, reader: Option<Arc<Pictures>>) {
        self.reader = reader;
    }
    pub fn frame(&mut self) {
        self.used.clear();
    }
    pub fn trim(&mut self, cx: &mut Context<AnswerLayer>) {
        self.ready.trim(
            |url| self.used.contains(url),
            |old| cx.drop_image(old.image, None),
        );
        self.previous.share_budget(&self.ready);
    }
    pub fn change(
        &mut self,
        old: Option<CardId>,
        next: Option<CardId>,
        cx: &mut Context<AnswerLayer>,
    ) {
        if let Some(id) = old {
            self.previous
                .leave(id, &mut self.ready, &self.used, |v| v.image.clone(), cx);
        }
        // What was seen while the pages were read is what the answer shows.
        if old.is_some() || next.is_none() {
            self.used.clear();
            self.coming.clear();
            self.failed.clear();
            self.plain.clear();
            for old in self.ready.drain() {
                cx.drop_image(old.image, None);
            }
        }
        if let Some(id) = next {
            self.previous.restore(id, &mut self.ready);
        }
    }
}

impl AnswerLayer {
    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub(in crate::shell) fn picture_bytes(&self) -> usize {
        self.looks
            .ready
            .values()
            .chain(self.looks.previous.values().flat_map(|card| card.values()))
            .map(|r| crate::media::bytes(&r.image))
            .sum()
    }

    /// What a page looks like, to be drawn again later.
    #[cfg(feature = "check-app")]
    pub(in crate::shell) fn look_now(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.looks.ready.get(url).map(|ready| ready.image.clone())
    }

    /// What pages look like, where nothing can read them.
    #[cfg(test)]
    pub(in crate::shell) fn show_looks(&mut self, looks: Vec<(String, Arc<RenderImage>)>) {
        for (url, image) in looks {
            let bytes = crate::media::bytes(&image);
            let ready = Ready {
                ground: super::parts::ground(&image),
                photo: super::parts::photograph(&image),
                image,
                at: Instant::now(),
            };
            self.looks
                .ready
                .insert_beside(url, ready, bytes, |_| false, |_| {});
        }
    }

    /// What reads the pages behind an answer.
    pub fn set_reader(&mut self, reader: Option<Pictures>) {
        self.looks.reader = reader.map(Arc::new);
    }

    /// Whether a page is still being looked at.
    pub fn reading(&self) -> bool {
        self.looks.reading()
    }

    /// The photograph the page at `url` has of what it is about.
    pub(super) fn shot_of(&mut self, url: &str, cx: &mut Context<Self>) -> Shot {
        if self.looks.plain.contains(url) {
            return Shot::None;
        }
        let which = self.looks.ready.get(url).map(|ready| ready.photo);
        if which == Some(None) {
            self.looks.plain.insert(url.to_owned());
            return Shot::None;
        }
        match self.look_of(url, cx) {
            Still::Coming => Shot::Waits,
            Still::None if !self.looks.failed.contains(url) => Shot::Waits,
            Still::None => Shot::None,
            still => which
                .flatten()
                .map_or(Shot::Waits, |n| Shot::Photo(still, n)),
        }
    }

    /// What the page at `url` looks like, asking for it the first time.
    pub(super) fn look_of(&mut self, url: &str, cx: &mut Context<Self>) -> Still {
        if let Some(ready) = self.looks.ready.get(url) {
            self.looks.used.insert(url.to_owned());
            return Still::Ready {
                image: ready.image.clone(),
                ground: ready.ground,
                seen: if cx.look().reduce_motion {
                    1.
                } else {
                    (ready.at.elapsed().as_secs_f32() / motion::open().as_secs_f32()).min(1.)
                },
            };
        }
        if self.looks.coming.contains_key(url) {
            return Still::Coming;
        }
        let looks = &self.looks;
        if looks.failed.contains(url)
            || looks.coming.len() >= AT_ONCE
            || looks.ready.values().len() + looks.coming.len() + looks.failed.len() >= KEPT
        {
            return Still::None;
        }
        let (Some(reader), Ok(page)) = (looks.reader.clone(), Url::parse(url)) else {
            return Still::None;
        };
        let key = url.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let found = beside(TIME, async move {
                let picture = reader.of_page(&page).await.ok()?;
                let bytes = reader.fetch(&picture).await.ok()?.image().bytes;
                tokio::task::spawn_blocking(move || {
                    let image = decoded(&bytes)?;
                    let size = image.size(0);
                    if size.width.0.min(size.height.0) < SMALLEST.max(ICON as i32) {
                        return None;
                    }
                    let ground = super::parts::ground(&image);
                    let photo = super::parts::photograph(&image);
                    Some((Arc::new(image), ground, photo))
                })
                .await
                .ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let looks = &mut this.looks;
                looks.coming.remove(&key);
                if let Some((image, ground, photo)) = found {
                    let bytes = crate::media::bytes(&image);
                    let ready = Ready {
                        image,
                        ground,
                        photo,
                        at: Instant::now(),
                    };
                    looks.ready.insert_beside(
                        key,
                        ready,
                        bytes,
                        |url| looks.used.contains(url),
                        |old| cx.drop_image(old.image, None),
                    );
                } else {
                    looks.failed.insert(key);
                }
                cx.notify();
            });
        });
        self.looks.coming.insert(url.to_owned(), task);
        Still::Coming
    }
}
