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
    /// The streets around a place nobody has a picture of.
    Around { at: [String; 2], dark: bool },
}

impl From {
    pub fn of(sight: &blocks::Sight) -> Self {
        match sight {
            blocks::Sight::Picture(url) => Self::Picture(url.clone()),
            blocks::Sight::On { page } => Self::Page(page.clone()),
        }
    }
}

pub(super) struct Ready {
    image: Arc<RenderImage>,
    ground: Option<gpui::Hsla>,
    /// All of a thing is there, and nothing else.
    whole: bool,
    at: Instant,
}

/// A thing photographed on white is taken off it, and stands on a ground it
/// can be seen on. Anything else is shown as it is.
fn stood(pixels: image::RgbaImage, dark: bool) -> Ready {
    let (image, ground, whole) = match crate::media::cut(&pixels) {
        Some(cut) => {
            let on = crate::media::stand(cut.light, dark);
            (crate::media::render(cut.image), Some(on), cut.whole)
        }
        None => {
            let image = crate::media::render(pixels);
            let ground = ground(&image);
            (image, ground, ground.is_some())
        }
    };
    Ready {
        image: Arc::new(image),
        ground,
        whole,
        at: Instant::now(),
    }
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
    pub fn stand(&mut self, from: From, ready: Option<Ready>) {
        if let Some(mut ready) = ready {
            ready.at = Instant::now() - motion::open();
            self.ready.insert(from, ready);
        }
    }

    #[cfg(test)]
    pub fn show(&mut self, from: From, image: image::RgbaImage, dark: bool) {
        let mut ready = stood(image, dark);
        ready.at = Instant::now() - motion::open();
        self.ready.insert(from, ready);
    }
}

/// What was drawn here is shown as it is.
pub(super) fn drawn(image: Arc<RenderImage>) -> Ready {
    Ready {
        image,
        ground: None,
        whole: false,
        at: Instant::now(),
    }
}

impl MadeView {
    /// Whether one of these shows something, or may still.
    pub(super) fn may_show(&self, of: &[From]) -> bool {
        let Looks { ready, failed, .. } = &self.looks;
        let may_come = |from: &From| {
            let can = match from {
                From::Around { .. } => self.has_maps(),
                _ => self.looks.reader.is_some(),
            };
            can && !failed.contains(from)
        };
        of.iter()
            .any(|from| ready.contains_key(from) || may_come(from))
    }

    /// The first of these that shows something. Those after it are only asked
    /// for when it does not. What is sold is shown whole, so of the first few
    /// the one that is seen alone on its ground comes before a part of it.
    pub(super) fn look(&mut self, of: &[From], whole: bool, cx: &mut Context<Self>) -> Still {
        /// So many are looked at before one of them is good enough.
        const FEW: usize = 3;
        let reduce = cx.look().reduce_motion;
        if whole && of.len() > 1 {
            let few = &of[..of.len().min(FEW)];
            for from in few {
                if self.looks.still(from, reduce).is_none() && !self.looks.failed.contains(from) {
                    self.fetch(from, cx);
                }
            }
            let ready = |from: &From| self.looks.ready.get(from);
            let whole = |from: &&From| ready(from).is_some_and(|r| r.whole);
            let alone = |from: &&From| ready(from).is_some_and(|r| r.ground.is_some());
            let best = few.iter().find(whole);
            if best.is_none() && few.iter().any(|from| self.looks.coming.contains_key(from)) {
                return Still::Coming;
            }
            let best = best.or_else(|| few.iter().find(alone));
            if let Some(still) = best.and_then(|from| self.looks.still(from, reduce)) {
                return still;
            }
        }
        for from in of {
            if let Some(still) = self.looks.still(from, reduce) {
                return still;
            }
            if self.looks.failed.contains(from) {
                continue;
            }
            if self.fetch(from, cx) {
                return Still::Coming;
            }
        }
        Still::None
    }

    fn fetch(&mut self, from: &From, cx: &mut Context<Self>) -> bool {
        if let From::Around { at, .. } = from {
            let drawn = self.around(at, cx);
            return drawn.is_some_and(|drawn| self.take_in(from, drawn, cx));
        }
        let Some(reader) = self.looks.reader.clone() else {
            return false;
        };
        if self.looks.coming.len() >= AT_ONCE || !self.seen.near {
            // It is asked again when one of the others is there.
            return true;
        }
        let url = match from {
            From::Picture(url) | From::Page(url) => Url::parse(url).ok(),
            From::Around { .. } => None,
        };
        let Some(url) = url else {
            self.looks.failed.insert(from.clone());
            return false;
        };
        let page = matches!(from, From::Page(_));
        let dark = cx.look().is_dark();
        let found = beside(TIME, async move {
            let picture = match page {
                true => {
                    let named = reader.of_page(&url).await.ok()?;
                    (!blocks::is_sign(named.url.as_str())).then_some(named)?
                }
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
        });
        self.take_in(from, found, cx)
    }

    /// Shows a picture as soon as it is there.
    fn take_in(
        &mut self,
        from: &From,
        found: impl Future<Output = Option<Ready>> + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = from.clone();
        let task = cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                this.looks.coming.remove(&key);
                match found {
                    Some(mut ready) => {
                        ready.at = Instant::now();
                        this.looks.ready.insert(key, ready);
                    }
                    None => {
                        this.looks.failed.insert(key);
                        // Nothing keeps a place for what never came.
                        this.laid = this.places(cx);
                    }
                }
                cx.notify();
            });
        });
        self.looks.coming.insert(from.clone(), task);
        true
    }
}
