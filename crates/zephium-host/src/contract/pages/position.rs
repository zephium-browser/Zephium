use super::*;
use std::sync::Mutex;
use tokio::sync::oneshot;
use zephium_core::product::PagePosition;

struct Entry {
    page: ItemId,
    latest: Arc<Mutex<(u64, PagePosition)>>,
    read: Option<oneshot::Receiver<bool>>,
}

#[derive(Default)]
pub(super) struct Positions {
    cards: HashMap<CardId, Entry>,
    writer: Option<crate::contract::Positions>,
    /// Pages about to open that go to where they were left before.
    expected: Option<(CardId, String, PagePosition)>,
}

impl Positions {
    pub(super) fn bind(&mut self, product: &Window) {
        self.writer = Some(product.positions());
        let current = product.current().canvas.positions.as_ref();
        self.cards
            .retain(|id, entry| current.get(id).is_some_and(|(page, _)| entry.page == *page));
    }

    pub(super) fn transferred(&mut self, card: CardId) {
        // A delayed sample from the old stage must not overwrite a newer
        // scroll position after the document has changed windows.
        if let Some(entry) = self.cards.remove(&card)
            && let Ok(mut current) = entry.latest.lock()
        {
            current.0 += 1;
        }
    }

    pub(super) fn forget(&mut self, card: CardId) {
        self.cards.remove(&card);
    }

    fn entry(&mut self, id: CardId) -> Option<&mut Entry> {
        let &(page, at) = self.writer.as_ref()?.pages.get(&id)?;
        Some(self.cards.entry(id).or_insert_with(|| Entry {
            page,
            latest: Arc::new(Mutex::new((0, at))),
            read: None,
        }))
    }

    pub(super) fn restore(&mut self, id: CardId, url: &str) -> Option<(String, PagePosition)> {
        if let Some((_, expected, at)) = self.expected.take_if(|e| e.0 == id)
            && expected == url
        {
            return Some((expected, at));
        }
        let entry = self.entry(id)?;
        entry.read = None;
        let mut current = entry.latest.lock().ok()?;
        current.0 += 1;
        (current.1.scroll > 0 || current.1.zoom_percent != 100).then(|| (url.to_owned(), current.1))
    }

    pub(super) fn sample(&mut self, engine: &WebviewEngine, id: CardId, p: &Page) {
        let Some(writer) = self.writer.clone() else {
            return;
        };
        let Some(entry) = self.entry(id) else {
            return;
        };
        let Some(navigation) = p
            .presented
            .filter(|_| p.pending.is_none() && !p.url.is_empty())
        else {
            return;
        };
        let latest = entry.latest.clone();
        let generation = {
            let Ok(mut current) = latest.lock() else {
                return;
            };
            current.0 += 1;
            current.0
        };
        let page = entry.page;
        let url = p.url.clone();
        let (send, read) = oneshot::channel();
        entry.read = Some(read);
        engine.read_position(
            TabPreviewTarget {
                window: p.stage,
                id: p.item,
                url: url.clone(),
                navigation: Some(navigation),
                scroll_y: 0,
                timing: TabPreviewTiming::Background,
            },
            Box::new(move |value| {
                // Leaving a workspace can drop the waiter before the native
                // reply. The document and generation still own the write.
                if let Some(position) = value
                    && let Ok(mut current) = latest.lock()
                    && generation == current.0
                {
                    current.1 = position;
                    writer.save(page, url, position);
                    let _ = send.send(true);
                }
            }),
        );
    }
}

impl MainThread {
    #[cfg(windows)]
    pub fn leave_checks(&self) -> Vec<oneshot::Receiver<bool>> {
        self.pages
            .values()
            .map(|p| {
                let (send, read) = oneshot::channel();
                self.engine.check_leaving(
                    TabPreviewTarget {
                        window: p.stage,
                        id: p.item,
                        url: p.url.clone(),
                        navigation: p.presented,
                        scroll_y: 0,
                        timing: TabPreviewTiming::Background,
                    },
                    Box::new(move |ask| {
                        let _ = send.send(ask);
                    }),
                );
                read
            })
            .collect()
    }

    /// The page goes to where it was left once this address is shown in it.
    /// Asked before it opens, or right after it was sent there.
    pub fn return_to(&mut self, id: CardId, url: String, at: PagePosition) {
        match self.pages.get_mut(&id) {
            Some(page) => page.restore = Some((url, at)),
            None => self.positions.expected = Some((id, url, at)),
        }
    }

    pub fn sample(&mut self, id: CardId) {
        if let Some(page) = self.pages.get(&id) {
            self.positions.sample(&self.engine, id, page);
        }
    }

    pub fn final_positions(&mut self) -> Vec<oneshot::Receiver<bool>> {
        self.save_positions();
        self.positions
            .cards
            .values_mut()
            .filter_map(|entry| entry.read.take())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Done, Outcome};
    use crate::ProfileDirectory;
    use zephium_core::product::{Open, Origin};

    async fn done(link: &mut Window, ask: Ask) -> Done {
        let Outcome::Done(done) = link.ask(ask).settled.await.unwrap() else {
            panic!("write failed")
        };
        link.advance();
        done
    }

    #[tokio::test]
    async fn closed_pages_release_positions_even_after_repeated_restore() {
        let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
        let profile = crate::cards::Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        let mut ids = Vec::new();
        for n in 0..64 {
            let open = Ask::Edit(Intent::Open {
                content: Open::Page {
                    url: format!("https://example.org/{n}"),
                    title: "Page".into(),
                },
                origin: Origin::Field,
            });
            ids.push(done(&mut link, open).await.card.unwrap());
        }
        let mut positions = Positions::default();
        for _ in 0..3 {
            positions.bind(&link);
            assert!(positions.cards.is_empty());
            for &id in &ids {
                positions.restore(id, &link.current().canvas.addresses[&id]);
                let held = Arc::downgrade(&positions.cards[&id].latest);
                positions.forget(id);
                assert!(held.upgrade().is_none());
                positions.restore(id, &link.current().canvas.addresses[&id]);
            }
            done(&mut link, Ask::Remove(ids.clone())).await;
            positions.bind(&link);
            assert!(positions.cards.is_empty());
            let canvas = &link.current().canvas;
            assert!(
                ids.iter()
                    .all(|id| !canvas.positions.contains_key(id)
                        && !canvas.addresses.contains_key(id))
            );
            done(&mut link, Ask::Undo).await;
        }
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn a_page_opened_again_returns_to_its_saved_place() {
        let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
        let profile = crate::cards::Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        let home = link.current().canvas.workspace.id;
        let url = "https://example.org/".to_owned();
        let open = Ask::Edit(Intent::Open {
            content: Open::Page {
                url: url.clone(),
                title: "Page".into(),
            },
            origin: Origin::Field,
        });
        let card = done(&mut link, open).await.card.unwrap();
        let page = link.current().canvas.positions[&card].0;
        let at = PagePosition {
            scroll: 900,
            zoom_percent: 125,
        };
        let mut positions = Positions::default();
        positions.bind(&link);
        assert_eq!(positions.restore(card, &url), None);
        link.positions().save(page, url.clone(), at);

        // Elsewhere nothing of the page is held, so only the store has it.
        done(
            &mut link,
            Ask::Edit(Intent::CreateWorkspace("Other".into())),
        )
        .await;
        positions.bind(&link);
        assert_eq!(positions.restore(card, &url), None);
        done(&mut link, Ask::Enter(home)).await;
        positions.bind(&link);
        assert_eq!(positions.restore(card, &url), Some((url, at)));
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
}
