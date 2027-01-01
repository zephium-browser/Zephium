//! What one sees of the pages of a canvas when the app starts: the picture
//! that was kept, how large it is, and when the page itself is there.
use super::*;

/// Everyday pages, each with much to read on it.
const PAGES: [&str; 3] = [
    "https://en.wikipedia.org/wiki/Krak%C3%B3w",
    "https://www.ikea.com/us/en/cat/desks-computer-desks-20649/",
    "https://www.apple.com/macbook-air/",
];

/// How a page stands there: how wide its picture is, whether its view lies
/// there, and whether it is seen in the place of its picture.
type Stands = (u32, bool, bool);

impl<H: Capture> Check<'_, H> {
    fn pages_stand(&mut self) -> Result<Vec<(CardId, Stands)>> {
        self.update(|s, _, _| {
            let pages = s.cards().iter();
            let pages = pages.filter(|card| matches!(card.kind, m::CardKind::Page(_)));
            let stands = |card: &m::Card| {
                let picture = s.board.borrow().media.picture(card.id);
                let wide = picture.map_or(0, |picture| picture.size(0).width.0 as u32);
                let seen = s.board.borrow().reveals.contains_key(&card.id);
                (wide, s.pages.borrow().presented(card.id), seen)
            };
            pages.map(|card| (card.id, stands(card))).collect()
        })
    }

    pub(super) async fn what_one_arrives_at(&mut self) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        if std::env::var("ZEPHIUM_CHECK_AGAIN").as_deref() == Ok("first") {
            for url in PAGES {
                let page = self.enter(url).await?;
                self.until(20, |s, _| {
                    s.page_state(page).is_some_and(|page| !page.loading)
                })
                .await;
                // The last of its pictures is taken a while after it loaded.
                self.pause(4500).await;
                self.back().await?;
                self.pause(1500).await;
            }
            return Ok(());
        }
        // From the moment the app was started.
        let began = std::env::var("ZEPHIUM_CHECK_BEGAN").ok();
        let began: u128 = began.and_then(|ms| ms.parse().ok()).unwrap_or_default();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let before = now.as_millis().saturating_sub(began);
        let start = Instant::now();
        let mut was = Vec::new();
        let mut looked = false;
        while start.elapsed() < Duration::from_secs(15) {
            let now = self.pages_stand()?;
            if now != was {
                for (n, (_, (wide, lies, seen))) in now.iter().enumerate() {
                    let at = before + start.elapsed().as_millis();
                    println!("SEEN at {at} page {n} picture {wide} lies {lies} seen {seen}");
                }
                was = now;
            }
            // One of which nothing was kept is its site's sign until then.
            let is_bare = |stands: &(CardId, Stands)| stands.1 .0 == 0 && !stands.1 .2;
            if !looked && was.iter().any(is_bare) {
                looked = true;
                self.picture("arrives-bare", None).await?;
            }
            self.pause(16).await;
        }
        record(
            "a page is there by itself",
            was.iter().any(|(_, (_, _, seen))| *seen),
        );
        self.picture("arrives-later", None).await
    }
}
