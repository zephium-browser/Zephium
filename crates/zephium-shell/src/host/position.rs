use super::*;
use std::sync::Mutex;
use tokio::sync::oneshot;
use zephium_core::product::PagePosition;
use zephium_shell::model::{Product, Saves, Scope};

struct Entry {
    page: ItemId,
    latest: Arc<Mutex<(u64, PagePosition)>>,
    read: Option<oneshot::Receiver<bool>>,
}

#[derive(Default)]
pub(super) struct Positions {
    cards: HashMap<CardId, Entry>,
    writer: Option<(Scope, Saves)>,
}

impl Positions {
    pub(super) fn bind(&mut self, product: &Product) {
        self.writer = Some((product.window_scope(), product.saves()));
        let current = product.positions();
        self.cards
            .retain(|id, entry| current.get(id).is_some_and(|(page, _)| entry.page == *page));
        for (&id, &(page, at)) in current {
            self.cards.entry(id).or_insert_with(|| Entry {
                page,
                latest: Arc::new(Mutex::new((0, at))),
                read: None,
            });
        }
    }

    pub(super) fn restore(&mut self, id: CardId, url: &str) -> Option<(String, PagePosition)> {
        let entry = self.cards.get_mut(&id)?;
        entry.read = None;
        let mut current = entry.latest.lock().ok()?;
        current.0 += 1;
        (current.1.scroll > 0 || current.1.zoom_percent != 100).then(|| (url.to_owned(), current.1))
    }

    pub(super) fn sample(&mut self, engine: &WebviewEngine, id: CardId, p: &Page) {
        let Some((scope, writer)) = self.writer.clone() else {
            return;
        };
        let Some(entry) = self.cards.get_mut(&id) else {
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
                    writer.position(scope, page, url, position);
                    let _ = send.send(true);
                }
            }),
        );
    }
}

impl Host {
    pub(super) fn sample(&mut self, id: CardId) {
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
