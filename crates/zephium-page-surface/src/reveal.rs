//! One receipt per requested document. Dropping or superseding it fails
//! the request even if GPUI still holds the previous frame callback.
use gpui::{canvas, prelude::*, App, Window};
use std::rc::Rc;
use zephium_core::{ids::ItemId, ports::engine::NavigationPresentationId};

pub struct Reveal {
    item: ItemId,
    navigation: NavigationPresentationId,
    address: String,
    revision: u64,
    ticket: Option<Rc<()>>,
    done: Option<Box<dyn FnOnce(bool) + Send>>,
}

pub struct Presented {
    ticket: Rc<()>,
    revision: u64,
}

#[derive(Default, Copy, Clone)]
struct Frame {
    draws: u64,
    presents: u64,
}

impl Frame {
    fn read(window: &Window) -> Self {
        let mut frame = Self::default();
        for bucket in window.frame_duration_snapshot().by_refresh_interval {
            frame.draws += bucket.frames_drawn;
            frame.presents += bucket.frames_on_time + bucket.frames_late + bucket.frames_unmeasured;
        }
        frame
    }

    fn presented_after(self, paint: Self) -> bool {
        self.draws.checked_sub(paint.draws) == Some(1)
            && self.presents.checked_sub(paint.presents) == Some(1)
    }
}

impl Reveal {
    /// Keep the PresentationChrome callback with the model, never in the
    /// paint closure. A lost window or a replaced page must settle it too.
    /// A direct engine embedder can consume the returned navigation instead.
    pub fn new(
        item: ItemId,
        navigation: NavigationPresentationId,
        address: String,
        revision: u64,
        done: Option<Box<dyn FnOnce(bool) + Send>>,
    ) -> Self {
        Self {
            item,
            navigation,
            address,
            revision,
            done,
            ticket: Some(Rc::new(())),
        }
    }

    /// Place inside the attributed tab/address/title row. The next frame
    /// alone is insufficient: GPUI can draw a scene and skip its submission.
    pub fn marker<F: FnOnce(Presented, &mut Window, &mut App) + 'static>(
        &self,
        item: ItemId,
        address: &str,
        revision: u64,
        acknowledge: F,
    ) -> Option<impl IntoElement + use<F>> {
        if item != self.item
            || address.is_empty()
            || address != self.address
            || revision < self.revision
        {
            return None;
        }
        let ticket = Rc::downgrade(self.ticket.as_ref()?);
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if !window.is_visible()
                        || bounds.intersect(&window.content_mask().bounds).is_empty()
                    {
                        return;
                    }
                    let paint = Frame::read(window);
                    window.on_next_frame(move |window, cx| {
                        let Some(ticket) = ticket.upgrade() else {
                            return;
                        };
                        if !window.is_visible() {
                            return;
                        }
                        if Frame::read(window).presented_after(paint) {
                            acknowledge(Presented { ticket, revision }, window, cx);
                        } else {
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    /// Revalidate against the current model, including same-address reloads.
    pub fn acknowledge(
        &mut self,
        frame: Presented,
        item: ItemId,
        address: &str,
        revision: u64,
    ) -> Option<NavigationPresentationId> {
        if !Rc::ptr_eq(self.ticket.as_ref()?, &frame.ticket)
            || frame.revision != revision
            || self.item != item
            || self.address != address
            || revision < self.revision
        {
            return None;
        }
        self.ticket = None;
        if let Some(done) = self.done.take() {
            done(true);
        }
        Some(self.navigation)
    }
}

impl Drop for Reveal {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn superseded_and_unpresented_frames_cannot_release_a_reload() {
        let item = ItemId::generate();
        let (send, receive) = std::sync::mpsc::channel();
        let request = |n| {
            let send = send.clone();
            Reveal::new(
                item,
                NavigationPresentationId::from_raw(n),
                "a".into(),
                5,
                Some(Box::new(move |ok| {
                    let _ = send.send((n, ok));
                })),
            )
        };
        let old = request(1);
        let receipt = |r: &Reveal| Presented {
            ticket: r.ticket.clone().unwrap(),
            revision: 5,
        };
        let stale = receipt(&old);
        drop(old);
        let mut current = request(2);
        assert!(current.acknowledge(stale, item, "a", 5).is_none());
        assert!(current
            .acknowledge(receipt(&current), item, "a", 6)
            .is_none());
        assert!(current
            .acknowledge(receipt(&current), item, "b", 5)
            .is_none());
        let paint = Frame {
            draws: 4,
            presents: 3,
        };
        assert!(!Frame {
            draws: 5,
            presents: 3
        }
        .presented_after(paint));
        assert!(!Frame {
            draws: 6,
            presents: 4
        }
        .presented_after(paint));
        assert!(Frame {
            draws: 5,
            presents: 4
        }
        .presented_after(paint));
        let duplicate = receipt(&current);
        assert!(current
            .acknowledge(receipt(&current), item, "a", 5)
            .is_some());
        assert!(current.acknowledge(duplicate, item, "a", 5).is_none());
        drop(current);
        assert_eq!(
            receive.try_iter().collect::<Vec<_>>(),
            [(1, false), (2, true)]
        );
    }
}
