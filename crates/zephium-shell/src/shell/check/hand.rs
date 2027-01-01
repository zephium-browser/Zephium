//! A hand over the pages of the canvas: the wheel before and after a press,
//! and what is pulled out of them. AppKit's own events go the way they come
//! from the system, so that this says what a test of ours can't.
use super::*;
use gpui::{point, px, Pixels, Point};
use zephium_page_surface::{pulled, Fingers, Hand, Pulled};

/// Where things lie in the page of the check, as shares of it on a card. They
/// hang on its width, also where it fills the window.
const CARD: f64 = 0.726;
const PICTURE: (f64, f64) = (0.3, 0.3);
const LINK: (f64, f64) = (0.14, 0.64);
const WORDS: (f64, f64) = (0.11, 0.79);

/// Everything of the canvas a person could tell apart.
fn there(s: &Shell) -> Vec<String> {
    let cards = s.cards().iter();
    let cards = cards.map(|c| format!("{:?} {:?} {:?}", c.id, c.group, c.bounds));
    let lines = s.connections();
    let lines = lines.iter().map(|(from, to)| format!("{from} to {to}"));
    let mut all: Vec<String> = cards.chain(lines).collect();
    all.sort();
    all
}

impl<H: Capture> Check<'_, H> {
    pub(super) async fn hand_does(
        &mut self,
        page: CardId,
        hand: Hand,
        at: Point<Pixels>,
    ) -> Result<()> {
        let sent = self.host()?.borrow().page(page)?.hand(hand, at)?;
        sent.send();
        self.pause(30).await;
        Ok(())
    }

    fn point_in(&self, page: CardId, at: (f64, f64)) -> Result<Point<Pixels>> {
        let host = self.host()?;
        let host = host.borrow();
        let page = host.page(page)?;
        let size = page.point_of(1., 1.)? - page.point_of(0., 0.)?;
        let shape = f64::from(f32::from(size.x)) / f64::from(f32::from(size.y));
        page.point_of(at.0, at.1 * CARD * shape)
    }

    async fn turns_wheel(&mut self, page: CardId, at: (f64, f64)) -> Result<(f32, i32)> {
        let over = self.point_in(page, at)?;
        let seen = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            s.canvas.read(cx).camera().center.y
        };
        let (before, read) = (self.update(seen)?, self.read_to(page).await?);
        let way = [
            Fingers::Begin,
            Fingers::Go(-40),
            Fingers::Go(-40),
            Fingers::Leave,
        ];
        for fingers in way {
            let turned = self.host()?.borrow().page(page)?.wheel(fingers, over)?;
            turned.send();
            self.pause(40).await;
        }
        self.pause(500).await;
        let went = self.update(seen)? - before;
        let read = self.read_to(page).await? - read;
        let heard = self.heard(page)?;
        println!("SEEN wheel canvas={went} page={read}, the page heard {heard}");
        Ok((went, read))
    }

    /// The page writes it into its name.
    fn heard(&mut self, page: CardId) -> Result<String> {
        self.update(|s, _, _| {
            s.page_state(page)
                .map_or_else(String::new, |p| p.title.clone())
        })
    }

    async fn read_to(&self, page: CardId) -> Result<i32> {
        let at = self.host()?.borrow().position(page)?;
        let at = tokio::time::timeout(Duration::from_secs(3), at).await??;
        Ok(at.map_or(0, |at| at.scroll))
    }

    /// Where that is once the canvas has stopped.
    pub(super) async fn rests_at(&mut self, page: CardId, at: (f64, f64)) -> Result<Point<Pixels>> {
        let mut was = None;
        for _ in 0..50 {
            self.pause(120).await;
            // It is only there again once the view has come to it.
            match (self.point_in(page, at).ok(), was) {
                (Some(now), Some(before)) if now == before => return Ok(now),
                (now, _) => was = now,
            }
        }
        self.point_in(page, at)
    }

    /// Presses there, holds on for a moment as a person does, and takes it
    /// along until the page lets go of it.
    async fn pulls(&mut self, page: CardId, from: (f64, f64)) -> Result<Pulled> {
        let start = self.rests_at(page, from).await?;
        self.hand_does(page, Hand::Press, start).await?;
        self.pause(300).await;
        for step in 1..=20 {
            let at = start + point(px(step as f32 * 6.), px(step as f32 * 3.));
            self.hand_does(page, Hand::Move, at).await?;
            if let Some(pulled) = pulled() {
                let (count, kinds) = pulled.kinds();
                println!("SEEN pull after {step} steps, change {count}, kinds {kinds:?}");
                return Ok(pulled);
            }
        }
        self.hand_does(page, Hand::Release, start).await?;
        self.pause(600).await;
        let heard = self.heard(page)?;
        anyhow::bail!("the page lets nothing go, and heard {heard}")
    }

    /// Lets it go there, and waits for the card that comes of it.
    async fn comes(
        &mut self,
        label: &str,
        pulled: Pulled,
        at: Point<Pixels>,
        of: impl Fn(&CardKind) -> bool,
    ) -> Result<CardId> {
        let before: Vec<_> = self.update(|s, _, _| s.cards().iter().map(|c| c.id).collect())?;
        let taken = self.update(|s, _, _| s.let_go_here(pulled, at))??;
        ensure!(taken, "nothing takes it");
        let fresh = |s: &Shell| {
            let mut cards = s.cards().iter().filter(|c| !before.contains(&c.id));
            cards.next().cloned()
        };
        self.wait(&format!("{label} lies there"), |s| fresh(s).is_some())
            .await?;
        self.pause(600).await;
        let card = self.update(|s, _, _| fresh(s))?.context("nothing came")?;
        let kind = match &card.kind {
            CardKind::Page(_) => "page",
            CardKind::Image(_) => "picture",
            CardKind::Note(_) => "note",
            _ => "other",
        };
        println!(
            "SEEN {label} came as {kind} from {:?}",
            card.origin.parent()
        );
        record(&format!("{label} is what it was"), of(&card.kind));
        Ok(card.id)
    }

    fn lies(&mut self, id: CardId) -> Result<(zephium_canvas::model::Rect, bool)> {
        self.update(|s, _, cx| {
            let at = s.rows.laid.things.get(&canvas_id(id)).copied();
            let at = at.context("it stands nowhere")?;
            let camera = s.canvas.read(cx).heading();
            Ok((at, camera::shows(camera, at, s.area())))
        })?
    }

    /// Brings both pages into view, and nobody is in one of them.
    fn brings_near(&mut self, pages: [CardId; 2]) -> Result<()> {
        self.update(|s, w, cx| {
            s.use_here(None, w, cx);
            let all = pages.map(|id| s.card(id).map(|c| c.bounds.rect()));
            let all = all
                .into_iter()
                .flatten()
                .reduce(zephium_canvas::model::Rect::union);
            if let Some(all) = all {
                let to = camera::fit(
                    all.expand(zephium_canvas::model::Point::new(40., 80.)),
                    s.area(),
                    0.3,
                    1.,
                );
                s.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
            }
        })
    }

    /// In a fresh window behind every other, and again after hours of use in
    /// one that they type in, which is where a person does it.
    pub(super) async fn hand_at_length(&mut self) -> Result<()> {
        self.hand().await?;
        self.brings_back().await?;
        let page = self.update(|s, _, _| {
            let mut cards = s.cards().iter().map(|card| card.id);
            cards.find(|id| s.pages.borrow().presented(*id))
        })?;
        let page = page.context("no page")?;
        self.host()?.borrow().page(page)?.feel_front()?;
        self.walk_front(false).await?;
        self.back().await?;
        self.hand().await
    }

    /// Goes back to how the canvas was before much was done to it, by the press
    /// a person makes for it, and comes back from there with one ⌘Z.
    async fn brings_back(&mut self) -> Result<()> {
        self.pause(600).await;
        let then = self.all_there()?;
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let at = at.as_millis() as i64;
        self.pause(60).await;
        let notes: Vec<CardId> = self.update(|s, _, _| {
            let notes = s.cards().iter();
            let notes = notes.filter(|card| !matches!(card.kind, CardKind::Page(_)));
            notes.map(|card| card.id).collect()
        })?;
        let (Some(moves), Some(goes)) = (notes.first().copied(), notes.last().copied()) else {
            anyhow::bail!("nothing lies there");
        };
        self.update(|s, w, cx| {
            let bounds = s.card(moves).map(|card| card.bounds);
            if let Some(bounds) = bounds {
                let (x, y) = (bounds.x + 2_000, bounds.y + 900);
                s.enqueue(m::Ask::Place(vec![(moves, m::Bounds { x, y, ..bounds })]));
            }
            s.enqueue(m::Ask::Remove(vec![goes]));
            s.drop_text("Written since", s.well().center(), w, cx);
        })?;
        let wrote = |s: &Shell| s.cards().iter().any(|card| card.title == "Written since");
        self.wait("something else lies there", wrote).await?;
        self.enter(&format!("{}squares", self.url)).await?;
        self.back().await?;
        self.pause(900).await;
        let today = self.all_there()?;
        ensure!(today != then, "nothing was done");

        self.update(|s, _, _| s.look_back(Some(at)))?;
        self.wait("the day before is seen", |s| {
            s.past.is_some() && s.island.at.get().is_some()
        })
        .await?;
        self.pause(900).await;
        record("looking changes nothing", self.all_there()? == today);
        self.picture("30-earlier", None).await?;
        // The last of its tools goes back to now, and this one is before it.
        let press = self.update(|s, _, _| {
            let bar = s.island.at.get()?;
            use zephium_ui::tokens::{size, space};
            let close = size::control_m() + space::s12();
            let at = point(bar.right() - close - space::s24() * 2., bar.center().y);
            Some(s.well().origin + at)
        })?;
        self.click(press.context("no tools")?).await?;
        let back = |s: &Shell| s.past.is_none() && there(s) == then;
        self.wait("a press brings it back", back).await?;
        self.pause(900).await;
        let now = self.all_there()?;
        record("the canvas is what it was", now == then);
        if now != then {
            println!("SEEN {now:?} {then:?}");
        }
        self.picture("31-brought-back", None).await?;

        self.key("cmd-z")?;
        self.pause(900).await;
        let now = self.all_there()?;
        record("one undo brings today back", now == today);
        if now != today {
            println!("SEEN {now:?} {today:?}");
        }
        Ok(())
    }

    fn all_there(&mut self) -> Result<Vec<String>> {
        self.update(|s, _, _| there(s))
    }

    pub(super) async fn hand(&mut self) -> Result<()> {
        let garden = self.enter(&format!("{}garden", self.url)).await?;
        self.back().await?;
        let pond = self.enter(&format!("{}pond", self.url)).await?;
        self.back().await?;
        self.brings_near([garden, pond])?;
        self.wait("both pages live on the canvas", |s| {
            let pages = s.pages.borrow();
            pages.presented(garden) && pages.presented(pond)
        })
        .await?;
        for page in [garden, pond] {
            self.host()?.borrow().page(page)?.awake()?;
        }
        self.pause(900).await;
        self.picture("28-hand", None).await?;

        // Nobody pressed it: the wheel is the canvas's. Then it is the page's,
        // and the canvas's again after a press beside it.
        let (went, read) = self.turns_wheel(garden, (0.5, 0.5)).await?;
        record(
            "the wheel over a page moves the canvas",
            went != 0. && read == 0,
        );
        let at = self.point_in(garden, (0.8, 0.5))?;
        self.hand_does(garden, Hand::Press, at).await?;
        self.hand_does(garden, Hand::Release, at).await?;
        self.wait("a press takes the page", |s| {
            s.board.borrow().in_use == Some(garden)
        })
        .await?;
        let (went, read) = self.turns_wheel(garden, (0.5, 0.5)).await?;
        record(
            "the wheel in a pressed page scrolls it",
            went == 0. && read > 0,
        );
        let (went, read) = self.turns_wheel(pond, (0.5, 0.5)).await?;
        record(
            "the other one still moves the canvas",
            went != 0. && read == 0,
        );
        let free = self.point_in(garden, (0.5, 1.06))?;
        self.click(free).await?;
        self.wait("a press beside it leaves the page", |s| {
            s.board.borrow().in_use.is_none()
        })
        .await?;
        let (went, read) = self.turns_wheel(garden, (0.5, 0.5)).await?;
        record("the wheel moves the canvas again", went != 0. && read == 0);
        let top = PagePosition {
            scroll: 0,
            zoom_percent: 100,
        };
        self.host()?.borrow().move_page(garden, top)?;
        self.pause(400).await;

        // A picture, let go a little too close under its page.
        let stood = self.lies(garden)?.0;
        let pulled = self.pulls(garden, PICTURE).await?;
        let under = self.point_in(garden, (0.5, 1.2))?;
        let picture = |kind: &CardKind| matches!(kind, CardKind::Image(_));
        let first = self.comes("a picture", pulled, under, picture).await?;
        let (at, seen) = self.lies(first)?;
        println!("SEEN page {stood:?} picture {at:?}");
        record(
            "the page stays where it stood",
            self.lies(garden)?.0 == stood,
        );
        record(
            "the picture gives way downwards",
            at.origin.y >= stood.end().y,
        );
        record("the picture is seen", seen);
        self.came_from("a picture", first, garden)?;

        // A link after it, out of the same page and out of another one. It is
        // never the picture that was pulled before.
        let page = |kind: &CardKind| matches!(kind, CardKind::Page(_));
        for (label, from, what, to) in [
            ("a link", garden, LINK, (garden, (1.5, 1.3))),
            ("another picture", pond, PICTURE, (garden, (0.2, 1.9))),
            ("another link", pond, LINK, (pond, (0.5, 1.9))),
        ] {
            self.brings_near([garden, pond])?;
            self.rests_at(from, what).await?;
            let under = self.point_in(to.0, to.1)?;
            let of: &dyn Fn(&CardKind) -> bool = match what == PICTURE {
                true => &picture,
                false => &page,
            };
            let came = match self.pulls(from, what).await {
                Ok(pulled) => self.comes(label, pulled, under, of).await,
                Err(why) => Err(why),
            };
            match came {
                Ok(card) => self.came_from(label, card, from)?,
                Err(why) => {
                    println!("SEEN {label}: {why:#}");
                    record(&format!("{label} keeps the way back"), false);
                }
            }
        }

        // Words are marked with the hand and then pulled out.
        self.brings_near([garden, pond])?;
        let (from, to) = (
            self.rests_at(garden, WORDS).await?,
            self.point_in(garden, (0.45, 0.79))?,
        );
        self.hand_does(garden, Hand::Press, from).await?;
        for step in 1..=6 {
            let at = from + point((to.x - from.x) * (step as f32 / 6.), px(0.));
            self.hand_does(garden, Hand::Move, at).await?;
        }
        self.hand_does(garden, Hand::Release, to).await?;
        self.pause(300).await;
        let pulled = self.pulls(garden, (0.2, 0.78)).await?;
        let under = self.point_in(garden, (0.6, 1.5))?;
        let note = |kind: &CardKind| matches!(kind, CardKind::Note(_));
        let words = self.comes("marked words", pulled, under, note).await?;
        self.came_from("marked words", words, garden)?;
        self.pause(600).await;
        self.picture("29-pulled", None).await?;

        // A press follows the link, and the page it came from is there again.
        self.brings_near([garden, pond])?;
        let at = self.rests_at(pond, LINK).await?;
        self.hand_does(pond, Hand::Press, at).await?;
        self.hand_does(pond, Hand::Release, at).await?;
        let went = |s: &Shell| {
            s.pages.borrow().presented(pond) && s.page_state(pond).is_some_and(|p| p.back)
        };
        self.wait("a link leads on where it lies", went).await?;
        self.update(|s, _, _| s.pages.borrow_mut().back(pond))?;
        let back = |s: &Shell| {
            s.pages.borrow().presented(pond) && s.page_state(pond).is_some_and(|p| p.forward)
        };
        if !self.wait("the page before it is there again", back).await? {
            let how = self.update(|s, _, _| s.pages.borrow().presentation_status(pond))?;
            println!("SEEN gone back, {how}");
        }
        Ok(())
    }

    fn came_from(&mut self, label: &str, id: CardId, page: CardId) -> Result<()> {
        let (origin, line) = self.update(|s, _, _| {
            let card = s.card(id).cloned();
            let ends = (canvas_id(page), canvas_id(id));
            let lines = s.connections();
            (card.map(|c| c.origin), lines.contains(&ends))
        })?;
        record(
            &format!("{label} keeps the way back"),
            origin == Some(m::Origin::Card(page)),
        );
        record(&format!("{label} has its line"), line);
        Ok(())
    }
}
