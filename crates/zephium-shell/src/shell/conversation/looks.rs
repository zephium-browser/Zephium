//! What the things spoken of look like: the picture each of their pages
//! names, no larger than it is shown here, and only so many of them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, RenderImage, Task};
use zephium_search::Pictures;
use zephium_ui::parts::found::Still;
use zephium_ui::tokens::{motion, ActiveLook as _};

use super::dialogue::Dialogue;
use crate::shell::answer::{ground, photograph};
use crate::shell::search::reads::beside;

const AT_ONCE: usize = 3;
/// Pages that have none are asked once.
const FAILED: usize = 200;
const TIME: Duration = Duration::from_secs(9);
/// As large as one is drawn here, on a fine screen.
const SIDE: u32 = 272;
const SMALLEST: i32 = 64;
const BYTES: usize = 6 << 20;

struct Ready {
    image: Arc<RenderImage>,
    ground: Option<gpui::Hsla>,
    at: Instant,
}

#[derive(Default)]
pub(super) struct Looks {
    reader: Option<Arc<Pictures>>,
    ready: crate::media::Cache<String, Ready, BYTES>,
    coming: HashMap<String, Task<()>>,
    failed: HashSet<String>,
    used: HashSet<String>,
}

impl Looks {
    pub fn set_reader(&mut self, reader: Option<Pictures>) {
        self.reader = reader.map(Arc::new);
    }

    /// Whether one is still fading in.
    pub fn arriving(&self) -> bool {
        self.ready.values().any(|r| r.at.elapsed() < motion::open())
    }

    /// A new frame begins. What the last one did not show may go.
    pub fn frame(&mut self, cx: &mut Context<Dialogue>) {
        let used = std::mem::take(&mut self.used);
        self.ready.trim(
            |url| used.contains(url),
            |old| cx.drop_image(old.image, None),
        );
    }

    /// The place is closed, and what it showed goes.
    pub fn clear(&mut self, cx: &mut Context<Dialogue>) {
        self.coming.clear();
        for old in self.ready.drain() {
            cx.drop_image(old.image, None);
        }
    }

    /// What is known of the page already, without asking for it.
    pub fn known(&mut self, url: &str) -> Option<Arc<RenderImage>> {
        let image = self.ready.get(url)?.image.clone();
        self.used.insert(url.to_owned());
        Some(image)
    }

    pub fn of(&mut self, url: &str, cx: &mut Context<Dialogue>) -> Still {
        if let Some(ready) = self.ready.get(url) {
            self.used.insert(url.to_owned());
            let part = ready.at.elapsed().as_secs_f32() / motion::open().as_secs_f32();
            return Still::Ready {
                image: ready.image.clone(),
                ground: ready.ground,
                seen: match cx.look().reduce_motion {
                    true => 1.,
                    false => part.min(1.),
                },
            };
        }
        if self.failed.contains(url) {
            return Still::None;
        }
        if self.coming.contains_key(url) || self.coming.len() >= AT_ONCE {
            return Still::Coming;
        }
        let (Some(reader), Ok(page)) = (self.reader.clone(), url::Url::parse(url)) else {
            return Still::None;
        };
        let key = url.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let found = beside(TIME, async move {
                let picture = reader.of_page(&page).await.ok()?;
                let bytes = reader.fetch(&picture).await.ok()?.image().bytes;
                tokio::task::spawn_blocking(move || {
                    let image = crate::media::render(crate::media::pixels(&bytes, SIDE)?);
                    let size = image.size(0);
                    let large = size.width.0.min(size.height.0) >= SMALLEST;
                    // A page's mark or a drawing of words is no picture of a
                    // thing.
                    (large && photograph(&image).is_some())
                        .then(|| (ground(&image), Arc::new(image)))
                })
                .await
                .ok()?
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.looks.coming.remove(&key);
                match found {
                    Some((ground, image)) => this.looks.put(key, image, ground, cx),
                    None => {
                        if this.looks.failed.len() >= FAILED {
                            this.looks.failed.clear();
                        }
                        this.looks.failed.insert(key);
                    }
                }
                cx.notify();
            });
        });
        self.coming.insert(url.to_owned(), task);
        Still::Coming
    }

    fn put(
        &mut self,
        url: String,
        image: Arc<RenderImage>,
        ground: Option<gpui::Hsla>,
        cx: &mut Context<Dialogue>,
    ) {
        let bytes = crate::media::bytes(&image);
        let at = Instant::now();
        let ready = Ready { image, ground, at };
        let used = &self.used;
        self.ready.insert_beside(
            url,
            ready,
            bytes,
            |url| used.contains(url),
            |old| cx.drop_image(old.image, None),
        );
    }

    /// What pages look like, where nothing can read them.
    #[cfg(test)]
    pub fn show(&mut self, url: &str, image: Arc<RenderImage>, cx: &mut Context<Dialogue>) {
        let ground = ground(&image);
        self.put(url.to_owned(), image, ground, cx);
    }
}
