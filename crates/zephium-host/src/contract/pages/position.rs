use super::*;
use std::sync::Mutex;
use tokio::sync::watch;
use zephium_core::product::PagePosition;

struct Entry {
    page: ItemId,
    latest: Arc<Mutex<Position>>,
}

// A read is eligible only until the shared deadline, including callbacks
// already in flight when quit began. Dropping the sender closes admission.
fn accepting(read: &watch::Receiver<Option<Instant>>, now: Instant) -> bool {
    read.has_changed().is_ok() && read.borrow().is_none_or(|until| now < until)
}

struct Position {
    kept: PagePosition,
    generation: u64,
    dirty: bool,
    moving: bool,
    reading: bool,
    zoom: u16,
}

impl Position {
    fn new(kept: PagePosition) -> Self {
        Self {
            kept,
            generation: 0,
            dirty: false,
            moving: false,
            reading: false,
            zoom: kept.zoom_percent,
        }
    }

    fn invalidate(&mut self, dirty: bool) {
        self.generation += 1;
        self.reading = false;
        self.dirty = dirty;
    }

    fn zoomed(&mut self, percent: u16) {
        if self.zoom != percent {
            self.zoom = percent;
            self.invalidate(true);
        }
    }

    fn scroll(&mut self, at: Option<PagePosition>) -> Option<PagePosition> {
        match at {
            None => {
                self.moving = true;
                self.invalidate(true);
                None
            }
            Some(at) if std::mem::take(&mut self.moving) => self.keep(at),
            Some(_) => None,
        }
    }

    fn navigated(&mut self, changed_address: bool) {
        self.invalidate(false);
        self.moving = false;
        if changed_address {
            self.kept.scroll = 0;
        }
        self.zoom = self.kept.zoom_percent;
    }

    fn begin(&mut self, quitting: bool) -> Option<u64> {
        if self.reading || (quitting && !self.dirty) {
            return None;
        }
        self.reading = true;
        self.generation += 1;
        Some(self.generation)
    }

    fn reply(&mut self, generation: u64, value: Option<PagePosition>) -> Option<PagePosition> {
        if !self.reading || self.generation != generation {
            return None;
        }
        self.reading = false;
        self.keep(value?)
    }

    fn keep(&mut self, at: PagePosition) -> Option<PagePosition> {
        self.invalidate(false);
        self.zoom = at.zoom_percent;
        (std::mem::replace(&mut self.kept, at) != at).then_some(at)
    }
}

#[derive(Default)]
pub(super) struct Positions {
    cards: HashMap<CardId, Entry>,
    // A receiver lives through each callback, even when its entry goes
    // away on a workspace switch. No samples or results are buffered.
    reads: Option<watch::Sender<Option<Instant>>>,
    writer: Option<crate::contract::Positions>,
    /// Pages about to open that go to where they were left before.
    expected: Option<(CardId, String, PagePosition)>,
}

impl Positions {
    pub(super) fn bind(&mut self, product: &Window) {
        if self.reads.as_ref().is_some_and(|r| r.borrow().is_some()) {
            return;
        }
        self.writer = Some(product.positions());
        let current = product.current().canvas.positions.as_ref();
        self.cards
            .retain(|id, entry| current.get(id).is_some_and(|(page, _)| entry.page == *page));
    }

    pub(super) fn transfer(&mut self, card: CardId, to: &mut Self) {
        // A delayed sample from the old stage must not overwrite a newer
        // scroll position after the document has changed windows.
        let Some(entry) = self.cards.remove(&card) else {
            return;
        };
        if let Ok(mut current) = entry.latest.lock() {
            let dirty = current.dirty;
            current.invalidate(dirty);
        }
        if to
            .writer
            .as_ref()
            .and_then(|w| w.pages.get(&card))
            .is_some_and(|(page, _)| *page == entry.page)
        {
            to.cards.insert(card, entry);
        }
    }

    pub(super) fn forget(&mut self, card: CardId) {
        self.cards.remove(&card);
    }

    fn entry(&mut self, id: CardId) -> Option<&mut Entry> {
        let &(page, at) = self.writer.as_ref()?.pages.get(&id)?;
        Some(self.cards.entry(id).or_insert_with(|| Entry {
            page,
            latest: Arc::new(Mutex::new(Position::new(at))),
        }))
    }

    pub(super) fn restore(&mut self, id: CardId, url: &str) -> Option<(String, PagePosition)> {
        if let Some((_, expected, at)) = self.expected.take_if(|e| e.0 == id)
            && expected == url
        {
            return Some((expected, at));
        }
        let entry = self.entry(id)?;
        let mut current = entry.latest.lock().ok()?;
        current.navigated(false);
        let at = current.kept;
        (at.scroll > 0 || at.zoom_percent != 100).then(|| (url.to_owned(), at))
    }

    pub(super) fn navigated(&mut self, id: CardId, changed_address: bool) {
        if let Some(entry) = self.cards.get(&id)
            && let Ok(mut current) = entry.latest.lock()
        {
            current.navigated(changed_address);
        }
    }

    pub(super) fn zoomed(&mut self, id: CardId, scale: f64) {
        if let Some(entry) = self.entry(id)
            && let Ok(mut current) = entry.latest.lock()
        {
            current.zoomed(zephium_core::zoom::percent(scale));
        }
    }

    pub(super) fn scroll(&mut self, id: CardId, url: &str, at: Option<PagePosition>) {
        let Some(writer) = self.writer.clone() else {
            return;
        };
        if let Some(entry) = self.entry(id)
            && let Ok(mut current) = entry.latest.lock()
            && let Some(at) = current.scroll(at)
        {
            writer.save(entry.page, url.to_owned(), at);
        }
    }

    pub(super) fn sample(&mut self, engine: &WebviewEngine, id: CardId, p: &Page, quitting: bool) {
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
        let Some(generation) = latest.lock().ok().and_then(|mut s| s.begin(quitting)) else {
            return;
        };
        let page = entry.page;
        let url = p.url.clone();
        let saved_url = if p.document.is_some() {
            "about:blank".to_owned()
        } else {
            url.clone()
        };
        let read = self
            .reads
            .get_or_insert_with(|| watch::channel(None).0)
            .subscribe();
        engine.read_position(
            TabPreviewTarget {
                window: p.stage,
                id: p.item,
                url,
                navigation: Some(navigation),
                scroll_y: 0,
                timing: TabPreviewTiming::Background,
            },
            Box::new(move |value| {
                if let Ok(mut current) = latest.lock()
                    && accepting(&read, Instant::now())
                    && let Some(position) = current.reply(generation, value)
                {
                    writer.save(page, saved_url, position);
                }
            }),
        );
    }

    async fn finish(self) -> usize {
        if let Some(reads) = self.reads {
            let until = *reads.borrow();
            if let Some(until) = until.filter(|time| Instant::now() < *time) {
                let _ = tokio::time::timeout_at(until.into(), reads.closed()).await;
            }
        }
        self.cards
            .values()
            .filter(|entry| entry.latest.lock().is_ok_and(|s| s.dirty))
            .count()
    }
}

impl MainThread {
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
            self.positions.sample(&self.engine, id, page, false);
        }
    }

    pub fn final_positions(&mut self, until: Instant) {
        self.positions
            .reads
            .get_or_insert_with(|| watch::channel(None).0)
            .send_replace(Some(until));
        for (&id, page) in &self.pages {
            if Instant::now() >= until {
                break;
            }
            if self.positions.cards.contains_key(&id) {
                self.positions.sample(&self.engine, id, page, true);
            }
        }
        self.positions.writer = None;
    }

    /// Seal and await the samples already requested before the windows hid.
    pub fn finish_positions(&mut self) -> impl Future<Output = usize> + use<> {
        std::mem::take(&mut self.positions).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Done, Outcome};
    use crate::ProfileDirectory;
    use zephium_core::product::{Open, Origin};

    fn at(scroll: i32) -> PagePosition {
        PagePosition {
            scroll,
            zoom_percent: 100,
        }
    }

    #[test]
    fn a_burst_writes_once_at_rest_and_a_still_page_skips_quit() {
        let mut page = Position::new(at(0));
        assert_eq!(page.begin(true), None);
        for _ in 0..100 {
            assert_eq!(page.scroll(None), None);
        }
        assert_eq!(page.scroll(Some(at(340))), Some(at(340)));
        for _ in 0..100 {
            assert_eq!(page.scroll(Some(at(350))), None);
        }
        assert_eq!(page.begin(true), None);
        page.scroll(None);
        assert_eq!(page.scroll(Some(at(340))), None);
        assert_eq!(page.begin(true), None);
    }

    #[test]
    fn quit_asks_once_for_motion_or_a_changed_zoom_and_joins_a_leave_read() {
        let mut page = Position::new(at(0));
        page.scroll(None);
        let read = page.begin(true).unwrap();
        assert_eq!(page.begin(true), None);
        assert_eq!(page.reply(read, Some(at(32))), Some(at(32)));
        page.zoomed(100);
        assert_eq!(page.begin(true), None);
        page.zoomed(125);
        let leave = page.begin(false).unwrap();
        assert_eq!(page.begin(true), None);
        let zoomed = PagePosition {
            zoom_percent: 125,
            ..at(32)
        };
        assert_eq!(page.reply(leave, Some(zoomed)), Some(zoomed));
        assert_eq!(page.begin(true), None);
        page.zoomed(150);
        assert!(page.begin(true).is_some());
    }

    #[test]
    fn navigation_and_more_recent_motion_retire_late_replies() {
        let mut page = Position::new(at(20));
        for changed_address in [false, true] {
            page.scroll(None);
            let old = page.begin(false).unwrap();
            page.navigated(changed_address);
            assert_eq!(page.reply(old, Some(at(400))), None);
            assert_eq!(page.scroll(Some(at(500))), None);
            assert_eq!(page.begin(true), None);
        }
        let leaving = page.begin(false).unwrap();
        page.scroll(None);
        assert_eq!(page.scroll(Some(at(76))), Some(at(76)));
        assert_eq!(page.reply(leaving, Some(at(65))), None);
        assert_eq!(page.kept, at(76));
    }

    #[tokio::test]
    async fn a_stalled_read_expires_at_the_shared_cutoff_and_cannot_reach_the_writer() {
        let (reads, pending) = watch::channel(None);
        let until = Instant::now();
        assert!(accepting(&pending, until));
        reads.send_replace(Some(until));
        assert!(!accepting(&pending, until));
        let mut page = Position::new(at(0));
        page.zoomed(125);
        assert!(page.begin(true).is_some());
        let positions = Positions {
            reads: Some(reads),
            cards: HashMap::from([(
                CardId::generate(),
                Entry {
                    page: ItemId::generate(),
                    latest: Arc::new(Mutex::new(page)),
                },
            )]),
            ..Default::default()
        };
        assert_eq!(positions.finish().await, 1);
        assert!(!accepting(&pending, until));
    }

    #[tokio::test]
    async fn missed_positions_count_pages_even_when_the_callback_returned_no_value() {
        let mut positions = Positions::default();
        for result in [Some(at(64)), None] {
            let mut page = Position::new(at(0));
            page.scroll(None);
            let read = page.begin(true).unwrap();
            page.reply(read, result);
            positions.cards.insert(
                CardId::generate(),
                Entry {
                    page: ItemId::generate(),
                    latest: Arc::new(Mutex::new(page)),
                },
            );
        }
        assert_eq!(positions.finish().await, 1);
    }

    async fn done(link: &mut Window, ask: Ask) -> Done {
        let Outcome::Done(done) = link.ask(ask).settled.await.unwrap() else {
            panic!("write failed")
        };
        link.advance();
        done
    }

    #[tokio::test]
    async fn only_the_resting_offset_reaches_the_page_and_navigation_clears_it() {
        let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
        let profile = crate::cards::Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        let url = "https://example.org/";
        let card = done(
            &mut link,
            Ask::Edit(Intent::Open {
                content: Open::Page {
                    url: url.into(),
                    title: "Page".into(),
                },
                origin: Origin::Field,
            }),
        )
        .await
        .card
        .unwrap();
        let mut positions = Positions::default();
        positions.bind(&link);
        positions.scroll(card, url, None);
        positions.scroll(card, url, Some(at(420)));
        positions.scroll(card, url, Some(at(880)));
        done(
            &mut link,
            Ask::Edit(Intent::PageChanged {
                card,
                url: url.into(),
                title: "Later".into(),
            }),
        )
        .await;
        assert_eq!(link.current().canvas.positions[&card].1, at(420));
        done(
            &mut link,
            Ask::Edit(Intent::PageChanged {
                card,
                url: "https://example.org/next".into(),
                title: "Next".into(),
            }),
        )
        .await;
        assert_eq!(link.current().canvas.positions[&card].1, at(0));
        assert!(writer.finish().await);
        assert!(profile.close().await);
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
