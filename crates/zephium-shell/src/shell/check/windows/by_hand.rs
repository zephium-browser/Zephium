//! A walk written down beforehand: what a person types, presses and looks at,
//! one step a line. It judges nothing. It says how long things took and holds
//! still for the camera outside.
use super::*;
use gpui::{point, px};
use zephium_host::page_tools::PageAsk;

impl Walk<'_> {
    /// The keys a person strikes one after the other.
    async fn types(&mut self, window: usize, words: &str) -> Result<()> {
        for letter in words.chars() {
            let key = Keystroke {
                key: letter.to_lowercase().to_string(),
                key_char: Some(letter.to_string()),
                ..Default::default()
            };
            self.eyes[window].cx.update(|w, cx| {
                w.dispatch_keystroke(key, cx);
            })?;
            self.pause(30).await;
        }
        Ok(())
    }

    /// How long until the page in front is there, and says it has loaded.
    async fn loads(&mut self, window: usize, seconds: u64) -> Result<()> {
        let start = Instant::now();
        let mut there = None;
        while start.elapsed() < Duration::from_secs(seconds) {
            let (shown, loaded) = self.at(window).update(|s, _, _| {
                let page = s.place.card();
                let page = page.filter(|_| !s.field.open);
                (
                    page.is_some_and(|id| s.pages.borrow().presented(id)),
                    page.and_then(|id| s.page_state(id))
                        .is_some_and(|p| !p.loading && !p.url.is_empty()),
                )
            })?;
            if shown && there.is_none() {
                there = Some(start.elapsed().as_millis());
            }
            if shown && loaded {
                break;
            }
            self.pause(35).await;
        }
        println!(
            "SEEN page shown after {there:?} ms, loaded after {} ms",
            start.elapsed().as_millis()
        );
        Ok(())
    }

    fn stands(&mut self, window: usize) -> Result<()> {
        let said = self.at(window).update(|s, w, cx| {
            let state = s.place.card().and_then(|id| s.page_state(id));
            format!(
                "{:?}, {} cards, card {}, loading {:?}, failed {:?}, zoom {:?}, matches {:?}, \
                 asks {}, notices {}, downloads {}, field {}",
                s.place,
                s.cards().len(),
                s.how_card(w, cx),
                state.map(|p| p.loading),
                state.map(|p| p.failed),
                s.front.tools.zoom,
                s.front.tools.matches,
                s.asking.len(),
                s.page_notices.len(),
                s.downloads.len(),
                s.field.open,
            )
        })?;
        println!("SEEN stands {said}");
        Ok(())
    }

    async fn step(&mut self, window: &mut usize, line: &str) -> Result<()> {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let mut numbers = rest.split(' ').map_while(|n| n.parse::<f64>().ok());
        let mut number = || numbers.next().context("a number is missing");
        let here = *window;
        match what {
            "key" => {
                // The walk ends with the process, and so may its keys.
                self.at(here).key(rest.to_owned().leak())?;
            }
            "type" => self.types(here, &rest.replace("{site}", &self.url)).await?,
            "letters" => {
                let page = self.at(here).update(|s, _, _| s.place.card())?;
                let page = page.context("no page in front")?;
                for letter in rest.chars() {
                    self.letter(here, page, letter)?;
                    self.pause(40).await;
                }
            }
            "loads" => self.loads(here, number()? as u64).await?,
            "wait" => self.pause(number()? as u64).await,
            "photo" => self.at(here).stand_for(rest).await?,
            "stands" => self.stands(here)?,
            "click" | "over" => {
                let at = point(px(number()? as f32), px(number()? as f32));
                self.at(here).point_at(at)?;
                self.pause(120).await;
                if what == "click" {
                    self.at(here).click(at).await?;
                }
            }
            "menu" => {
                let position = point(px(number()? as f32), px(number()? as f32));
                self.at(here).point_at(position)?;
                self.eyes[here].cx.update(|w, cx| {
                    let button = MouseButton::Right;
                    let down = MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    };
                    let up = MouseUpEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                })?;
            }
            "drag" => {
                let mut way = vec![];
                while let (Ok(x), Ok(y)) = (number(), number()) {
                    way.push(point(px(x as f32), px(y as f32)));
                }
                self.at(here).drag(&way).await?;
            }
            "page" => {
                let (x, y) = (number()?, number()?);
                let page = self.at(here).update(|s, _, _| s.place.card())?;
                let page = page.context("no page in front")?;
                self.at(here).host()?.borrow().click_at(page, x, y)?;
            }
            "scroll" => {
                let page = self.at(here).update(|s, _, _| s.place.card())?;
                let to = PagePosition {
                    scroll: number()? as i32,
                    zoom_percent: 100,
                };
                let page = page.context("no page in front")?;
                self.at(here).host()?.borrow().move_page(page, to)?;
            }
            "quiet" => {
                let quiet = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                    s.ask_page(PageAsk::Mute(true), cx)
                };
                ensure!(self.at(here).update(quiet)?, "no page to make quiet");
            }
            "arrives" => *window = self.arrive("another window").await?,
            "window" => {
                *window = number()? as usize;
                ensure!(*window < self.eyes.len(), "no such window");
                self.front(*window).await?;
            }
            "size" => {
                let at = [number()?, number()?, number()?, number()?];
                system::place(self.eyes[here].handle, at, self.cx)?;
            }
            "look" => {
                let look = match rest {
                    "dark" => Appearance::Dark,
                    _ => Appearance::Light,
                };
                self.at(here).wear(look)?;
            }
            _ => anyhow::bail!("unknown step"),
        }
        Ok(())
    }

    pub(super) async fn by_hand(&mut self) -> Result<()> {
        let steps = std::env::var_os("ZEPHIUM_CHECK_WALK").context("no walk")?;
        let steps = std::fs::read_to_string(steps)?;
        self.front(0).await?;
        let mut window = 0;
        for (n, line) in steps.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Err(why) = self.step(&mut window, line).await {
                println!("SEEN step {} stopped: {why:#}", n + 1);
                record(&format!("step {}", n + 1), false);
            }
        }
        self.at(window).picture("walk-end", None).await?;
        println!("PASS journey complete");
        println!("QUITTING");
        self.cx.update(crate::request_quit);
        Ok(())
    }
}
