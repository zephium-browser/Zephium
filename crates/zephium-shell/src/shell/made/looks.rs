//! The pictures of what stands in the blocks, read once at the size they are
//! drawn at and let go of when they are far away.

use super::*;
use crate::shell::answer::ground;
pub(super) use crate::shell::search::reads::beside;
use url::Url;
use zephium_search::{Picture, Pictures};
use zephium_ui::parts::found::Still;
use zephium_ui::tokens::motion;

const AT_ONCE: usize = 6;
const TIME: Duration = Duration::from_secs(9);
/// As large as one is ever drawn.
const SIDE: u32 = 560;
const SMALLEST: u32 = 90;

/// Where a picture is looked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum From {
    /// The picture itself.
    Picture(String),
    /// The one a page names as its own.
    Page(String),
}

struct Ready {
    image: Arc<RenderImage>,
    ground: Option<gpui::Hsla>,
    at: Instant,
}

/// A thing photographed on white is taken off it, and stands on a ground it
/// can be seen on. Anything else is shown as it is.
fn stood(pixels: image::RgbaImage, dark: bool) -> (Arc<RenderImage>, Option<gpui::Hsla>) {
    let Some(cut) = crate::media::cut(&pixels) else {
        let image = crate::media::render(pixels);
        let ground = ground(&image);
        return (Arc::new(image), ground);
    };
    let (white, black) = (gpui::white(), gpui::black());
    let on = match (dark, cut.light) {
        // The darker it is, the lighter it has to stand.
        (true, light) => black.blend(white.opacity(0.15 + 0.2 * (0.45 - light).max(0.))),
        (false, light) => white.blend(black.opacity(0.045 + 0.1 * (light - 0.7).max(0.))),
    };
    (Arc::new(crate::media::render(cut.image)), Some(on))
}

#[derive(Default)]
pub(super) struct Looks {
    reader: Option<Arc<Pictures>>,
    ready: HashMap<From, Ready>,
    coming: HashMap<From, gpui::Task<()>>,
    failed: HashSet<From>,
}

impl Looks {
    pub fn set_reader(&mut self, reader: Option<Arc<Pictures>>) {
        self.reader = reader;
    }

    pub fn arriving(&self) -> bool {
        let just = |r: &Ready| r.at.elapsed() < motion::open();
        self.ready.values().any(just)
    }

    pub fn drop_all(&mut self, cx: &mut Context<MadeView>) {
        self.coming.clear();
        for (_, old) in self.ready.drain() {
            cx.drop_image(old.image, None);
        }
    }

    fn still(&self, from: &From, reduce: bool) -> Option<Still> {
        if let Some(ready) = self.ready.get(from) {
            let passed = ready.at.elapsed().as_secs_f32() / motion::open().as_secs_f32();
            return Some(Still::Ready {
                image: ready.image.clone(),
                ground: ready.ground,
                seen: if reduce { 1. } else { passed.min(1.) },
            });
        }
        self.coming.contains_key(from).then_some(Still::Coming)
    }

    #[cfg(test)]
    pub fn show(&mut self, from: From, image: image::RgbaImage, dark: bool) {
        let (image, ground) = stood(image, dark);
        let at = Instant::now() - motion::open();
        self.ready.insert(from, Ready { image, ground, at });
    }
}

impl MadeView {
    /// The first of these that shows something. Those after it are only asked
    /// for when it does not.
    pub(super) fn look(&mut self, of: &[From], cx: &mut Context<Self>) -> Still {
        let reduce = cx.look().reduce_motion;
        for from in of {
            if let Some(still) = self.looks.still(from, reduce) {
                return still;
            }
            if self.looks.failed.contains(from) {
                continue;
            }
            return match self.fetch(from, cx) {
                true => Still::Coming,
                false => Still::None,
            };
        }
        match of.is_empty() {
            true => Still::None,
            false => Still::Away,
        }
    }

    fn fetch(&mut self, from: &From, cx: &mut Context<Self>) -> bool {
        let Some(reader) = self.looks.reader.clone() else {
            return false;
        };
        if self.looks.coming.len() >= AT_ONCE || !self.seen.near {
            // It is asked again when one of the others is there.
            return true;
        }
        let (From::Picture(url) | From::Page(url)) = from;
        let Ok(url) = Url::parse(url) else {
            self.looks.failed.insert(from.clone());
            return false;
        };
        let (key, page) = (from.clone(), matches!(from, From::Page(_)));
        let dark = cx.look().is_dark();
        let task = cx.spawn(async move |this, cx| {
            let found = beside(TIME, async move {
                let picture = match page {
                    true => reader.of_page(&url).await.ok()?,
                    false => Picture {
                        url,
                        width: None,
                        height: None,
                        shape: None,
                    },
                };
                let bytes = reader.fetch(&picture).await.ok()?.image().bytes;
                let read = tokio::task::spawn_blocking(move || {
                    let pixels = crate::media::pixels(&bytes, SIDE)?;
                    let small = pixels.width().min(pixels.height()) < SMALLEST;
                    (!small).then(|| stood(pixels, dark))
                });
                read.await.ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.looks.coming.remove(&key);
                match found {
                    Some((image, ground)) => {
                        let at = Instant::now();
                        this.looks.ready.insert(key, Ready { image, ground, at });
                    }
                    None => {
                        this.looks.failed.insert(key);
                    }
                }
                cx.notify();
            });
        });
        self.looks.coming.insert(from.clone(), task);
        true
    }
}
