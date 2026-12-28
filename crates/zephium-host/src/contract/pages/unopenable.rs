//! The viewer draws nothing at all for a damaged file, and says nothing. The
//! person is told only when what it shows stays empty and the system has no
//! picture of the file either. Neither takes the file apart in this process.
use super::*;
use zephium_core::ports::engine::Engine;

const APART: std::time::Duration = std::time::Duration::from_millis(800);
/// Enough for the page to come on screen. After that nothing is claimed.
const LOOKS: usize = 20;

/// Ends with its page, and when a newer one starts.
pub(super) struct Look(tokio::task::AbortHandle);
impl Drop for Look {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl MainThread {
    pub(super) fn look_for_nothing(&mut self, id: CardId) {
        let Some(page) = self.pages.get_mut(&id).filter(|p| !p.state.loading) else {
            return;
        };
        let (Some(file), Some(navigation)) = (&page.document, page.presented) else {
            return;
        };
        let path = file.path.clone();
        let engine = Arc::downgrade(&self.engine);
        let target = TabPreviewTarget {
            scroll_y: 0,
            window: page.stage,
            id: page.item,
            url: page.url.clone(),
            navigation: Some(navigation),
            timing: TabPreviewTiming::BeforeLayout,
        };
        let tx = self.pictures.clone();
        let look = tokio::spawn(async move {
            let mut empty = 0;
            for _ in 0..LOOKS {
                tokio::time::sleep(APART).await;
                let (send, picture) = tokio::sync::oneshot::channel();
                let Some(engine) = engine.upgrade() else {
                    return;
                };
                engine.capture_tab_preview(
                    target.clone(),
                    Box::new(move |bytes| {
                        let _ = send.send(bytes);
                    }),
                );
                drop(engine);
                match picture.await {
                    Ok(Some(bytes)) if one_colour(&bytes) => empty += 1,
                    Ok(Some(_)) => return,
                    // It isn't on screen, so there is nothing to judge.
                    _ => empty = 0,
                }
                if empty == 2 {
                    break;
                }
            }
            if empty == 2
                && tokio::task::spawn_blocking(move || only_an_icon(&path))
                    .await
                    .unwrap_or(false)
            {
                let _ = tx.send(PageEvent::Unopenable { id, navigation }).await;
            }
        });
        page.look = Some(Look(look.abort_handle()));
    }
}

/// A page, a password question and a form are each more than one colour.
fn one_colour(picture: &[u8]) -> bool {
    image::load_from_memory(picture).is_ok_and(|picture| {
        let picture = picture.into_rgb8();
        let first = picture.pixels().next().map_or([0; 3], |p| p.0);
        picture
            .pixels()
            .all(|p| p.0.iter().zip(first).all(|(&a, b)| a.abs_diff(b) <= 3))
    })
}

/// The system opens the file, in a process of its own. It has no picture of a
/// damaged one. No answer in time is not a no.
fn only_an_icon(path: &std::path::Path) -> bool {
    use crate::downloads::files::{draw, Face};
    matches!(draw(path, 128), Some(Face::Icon(_)))
}
