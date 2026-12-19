//! What the pages behind an answer look like, read from the pages
//! themselves, as the search map reads them.

use url::Url;
use zephium_search::Pictures;
use zephium_ui::parts::found::Still;

use super::layer::AnswerLayer;
use super::*;
use crate::shell::search::reads::{beside, ground, ICON};

/// Pages read at once, and kept.
const AT_ONCE: usize = 4;
const KEPT: usize = 32;
const TIME: Duration = Duration::from_secs(9);
/// As large as a picture is ever drawn.
const SIDE: u32 = 960;
const SMALLEST: i32 = 110;
const COMES: Duration = Duration::from_millis(260);

enum Load {
    Coming(#[allow(dead_code, reason = "dropping it stops the read")] gpui::Task<()>),
    Ready {
        image: Arc<RenderImage>,
        ground: Option<gpui::Hsla>,
        at: Instant,
    },
    Nothing,
}

#[derive(Default)]
pub(super) struct Looks {
    reader: Option<Arc<Pictures>>,
    pages: HashMap<String, Load>,
}

impl Looks {
    pub fn reading(&self) -> bool {
        self.pages.values().any(|l| matches!(l, Load::Coming(_)))
    }
    /// Whether a picture still comes in.
    pub fn arriving(&self) -> bool {
        let new = |l: &Load| matches!(l, Load::Ready { at, .. } if at.elapsed() < COMES);
        self.pages.values().any(new)
    }
    pub fn clear(&mut self, cx: &mut Context<AnswerLayer>) {
        for (_, load) in self.pages.drain() {
            if let Load::Ready { image, .. } = load {
                cx.drop_image(image, None);
            }
        }
    }
}

impl AnswerLayer {
    /// What reads the pages behind an answer.
    pub fn set_reader(&mut self, reader: Option<Pictures>) {
        self.looks.reader = reader.map(Arc::new);
    }

    /// Whether a page is still being looked at.
    pub fn reading(&self) -> bool {
        self.looks.reading()
    }

    /// What the page at `url` looks like, asking for it the first time.
    pub(super) fn look_of(&mut self, url: &str, cx: &mut Context<Self>) -> Still {
        match self.looks.pages.get(url) {
            Some(Load::Ready { image, ground, at }) => Still::Ready {
                image: image.clone(),
                ground: *ground,
                seen: if cx.look().reduce_motion {
                    1.
                } else {
                    (at.elapsed().as_secs_f32() / COMES.as_secs_f32()).min(1.)
                },
            },
            Some(Load::Coming(_)) => Still::Coming,
            Some(Load::Nothing) => Still::None,
            None => {
                self.read_look(url, cx);
                if self.looks.pages.contains_key(url) {
                    Still::Coming
                } else {
                    Still::None
                }
            }
        }
    }

    fn read_look(&mut self, url: &str, cx: &mut Context<Self>) {
        let (Some(reader), Ok(page)) = (self.looks.reader.clone(), Url::parse(url)) else {
            return;
        };
        let coming = |l: &&Load| matches!(l, Load::Coming(_));
        if self.looks.pages.len() >= KEPT
            || self.looks.pages.values().filter(coming).count() >= AT_ONCE
        {
            return;
        }
        let key = url.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let found = beside(TIME, async move {
                let picture = reader.detail(&page).await.ok()?.picture?;
                let bytes = reader.fetch(&picture).await.ok()?.image().bytes;
                tokio::task::spawn_blocking(move || {
                    let image = crate::media::decode(&bytes, SIDE)?;
                    let size = image.size(0);
                    if size.width.0.min(size.height.0) < SMALLEST.max(ICON as i32) {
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
                let load = match found {
                    Some((image, ground)) => Load::Ready {
                        image,
                        ground,
                        at: Instant::now(),
                    },
                    None => Load::Nothing,
                };
                this.looks.pages.insert(key, load);
                cx.notify();
            });
        });
        self.looks.pages.insert(url.to_owned(), Load::Coming(task));
    }
}
