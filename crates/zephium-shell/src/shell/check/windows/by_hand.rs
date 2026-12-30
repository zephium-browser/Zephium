//! A walk written down beforehand: what a person types, presses and looks at,
//! one step a line. It says how long things took, holds still for the camera
//! outside, and judges only what a line expects.
use super::*;
use gpui::{point, px};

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

    /// One key, `secondary-` for the one shortcuts are held with.
    fn strikes(&mut self, window: usize, key: &str) -> Result<()> {
        let held = if cfg!(windows) { "ctrl" } else { "cmd" };
        // The walk ends with the process, and so may its keys.
        let key = key.replace("secondary", held).leak();
        if !key.ends_with("enter") {
            return self.at(window).key(key);
        }
        // A keyboard's Enter writes nothing into a line of its own.
        let event = PlatformInput::KeyDown(gpui::KeyDownEvent {
            keystroke: Keystroke::parse(key)?,
            is_held: false,
            prefer_character_input: false,
        });
        self.eyes[window].cx.update(|w, cx| {
            w.dispatch_event(event, cx);
        })?;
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
        self.lies(window)
    }

    /// Where everything on the canvas lies, and from where it is seen.
    fn lies(&mut self, window: usize) -> Result<()> {
        let said = self.at(window).update(|s, _, cx| {
            let canvas = s.canvas.read(cx);
            let view = |c: zephium_canvas::model::Camera| {
                (c.center.x.round(), c.center.y.round(), c.zoom())
            };
            let rect = |r: zephium_canvas::model::Rect| {
                [r.origin.x, r.origin.y, r.size.x, r.size.y].map(f32::round)
            };
            let layer = s.session_layer.read(cx);
            format!(
                "view {:?} on its way to {:?}, free {:?}, cards {:?}, work {:?}",
                view(canvas.camera()),
                view(canvas.heading()),
                rect(s.area().free),
                s.cards()
                    .iter()
                    .map(|c| rect(c.bounds.rect()))
                    .collect::<Vec<_>>(),
                layer
                    .works
                    .iter()
                    .filter_map(|w| layer.bounds(w.card).map(rect))
                    .collect::<Vec<_>>(),
            )
        })?;
        println!("SEEN lies {said}");
        Ok(())
    }

    /// Whether something is so, and what is there instead.
    fn holds(&mut self, window: usize, what: &str) -> Result<(bool, String)> {
        let (what, rest) = what.split_once(' ').unwrap_or((what, ""));
        let count: usize = rest.parse().unwrap_or(1);
        self.at(window).update(|s, w, cx| {
            let front = s.place.card();
            let state = front.and_then(|id| s.page_state(id));
            let said = |so: bool, found: String| Ok((so, found));
            match what {
                // Every shortcut of the window, from where the keyboard is.
                "shortcuts" => {
                    let keys = cx.key_bindings();
                    let shell = gpui::KeyBindingContextPredicate::parse("Shell")?;
                    let dead: Vec<_> = keys
                        .borrow()
                        .bindings()
                        .filter(|b| b.predicate().is_some_and(|p| *p == shell))
                        .filter(|b| !w.is_action_available(b.action(), cx))
                        .map(|b| b.action().name())
                        .collect();
                    let held = w.focused(cx);
                    let page = front.is_some_and(|id| s.pages.borrow().has_keyboard(id, w, cx));
                    said(
                        dead.is_empty(),
                        format!(
                            "{} dead, held by {held:?}, page {page}: {dead:?}",
                            dead.len()
                        ),
                    )
                }
                "field" if rest == "empty" => {
                    let text = s.field.text(cx);
                    said(text.is_empty(), text)
                }
                "field" => said(s.field.open == (rest == "open"), s.field.open.to_string()),
                "page" => {
                    let there =
                        matches!(s.place, Place::Open(id) if s.pages.borrow().presented(id));
                    said(there, format!("{:?}", s.place))
                }
                "failed" => said(state.is_some_and(|p| p.failed), format!("{:?}", s.place)),
                "canvas" => {
                    let there = s.place == Place::Canvas && s.places.open.is_none();
                    said(there, format!("{:?}", s.place))
                }
                "panel" => said(s.places.open.is_some(), format!("{:?}", s.place)),
                // Both the interface and the system have to say so.
                "typing" => {
                    let pages = s.pages.borrow();
                    let here = front.is_some_and(|id| pages.has_keyboard(id, w, cx));
                    let there = front.is_some_and(|id| pages.native_keyboard(id));
                    said(here && there, format!("interface {here}, system {there}"))
                }
                "title" => {
                    let title = front.and_then(|id| s.card(id)).map(|c| c.title.clone());
                    let title = title.unwrap_or_default();
                    said(title == rest, title)
                }
                "address" => {
                    let at = front.and_then(|id| s.page_address(id)).unwrap_or_default();
                    said(at.ends_with(rest), "another".into())
                }
                "found" => {
                    let (all, at) = s.front.tools.matches.unwrap_or_default();
                    let found = format!("{} of {all}", at.unwrap_or(0));
                    said(found == rest, found)
                }
                "zoom" => said(s.page_zoom() as usize == count, s.page_zoom().to_string()),
                "downloads" | "history" => {
                    // In the card, with the keyboard in it.
                    use crate::shell::places::Panel;
                    let panel = if what == "history" {
                        Panel::History
                    } else {
                        Panel::Downloads
                    };
                    let open = s.card_shows(panel) && s.card_writes(w, cx);
                    said(open == (rest == "open"), open.to_string())
                }
                "finding" | "not-finding" => {
                    let finds = s.front.find.is_some();
                    said(finds == (what == "finding"), finds.to_string())
                }
                // The pages of the workspace in front, as the sidebar lists them.
                "rows" | "first-row" => {
                    let rows = s.sidebar_model(w, cx).rows.into_iter();
                    let inside: Vec<_> = rows.flat_map(|r| r.inside).collect();
                    let first = inside.first().map(|r| r.name.to_string());
                    let first = first.unwrap_or_default();
                    if what == "rows" {
                        said(inside.len() == count, inside.len().to_string())
                    } else {
                        said(first == rest, first)
                    }
                }
                "asleep" => {
                    let pages = s.pages.borrow();
                    let awake = s.cards().iter().filter(|c| pages.presented(c.id)).count();
                    said(awake == 0, awake.to_string())
                }
                // Pages on the canvas that show what they look like.
                "pictures" => {
                    let board = s.board.borrow();
                    let has = |c: &&std::sync::Arc<m::Card>| board.media.picture(c.id).is_some();
                    let n = s.cards().iter().filter(has).count();
                    said(n == count, n.to_string())
                }
                // A card of the canvas that has this name, as pages give one.
                "named" => {
                    let names: Vec<_> = s.cards().iter().map(|c| c.title.clone()).collect();
                    said(names.iter().any(|name| name == rest), names.join(", "))
                }
                "cards" => said(s.cards().len() == count, s.cards().len().to_string()),
                "notes" => {
                    let notes = s.cards().iter();
                    let n = notes
                        .filter(|c| matches!(c.kind, CardKind::Note(_)))
                        .count();
                    said(rest == n.to_string(), n.to_string())
                }
                // What the chosen piece of work asks, or "nothing".
                "wants" => {
                    let layer = s.session_layer.read(cx);
                    let work = s.working.chosen.and_then(|c| layer.work(c));
                    let work = work.or(layer.works.last()).context("no piece of work")?;
                    let asks = work.request().filter(|_| !work.answered);
                    let asks = asks.map_or("nothing".into(), |r| format!("{:?}", r.kind));
                    said(asks.contains(rest), asks)
                }
                // Which side of it is open in full: "page", "changes" or "none".
                "whole" => {
                    let whole = s.session_layer.read(cx).whole.as_ref();
                    let side = whole.map_or("none".into(), |w| format!("{:?}", w.stage));
                    let side = side.to_lowercase();
                    said(side == rest, side)
                }
                // How the next one would begin.
                "begins" => {
                    let new = s.working.new.as_ref().context("nothing begins")?;
                    let mode = s.begins_as(new).map_or("unknown".into(), |m| m.0);
                    said(mode == rest, mode)
                }
                "task" => {
                    let (state, title) = rest.split_once(' ').context("which task")?;
                    let mut tasks = s.store.state.attention.tasks.values();
                    let task = tasks.find(|(t, _)| !t.run && t.title == title);
                    let now = task.map_or("gone".into(), |(t, _)| format!("{:?}", t.state));
                    said(now == state, now)
                }
                "asks" => said(s.asking.len() == count, s.asking.len().to_string()),
                _ => anyhow::bail!("nothing to expect"),
            }
        })?
    }

    async fn press_card(&mut self, window: usize, x: f64, y: f64) -> Result<()> {
        let (page, at, live) = self.at(window).update(move |s, _, cx| {
            let cards = s.cards();
            let card = cards.iter().find(|c| matches!(c.kind, CardKind::Page(_)));
            let card = card.context("no page on the canvas")?;
            let canvas = s.canvas.read(cx);
            let (camera, view) = (canvas.camera(), canvas.viewport());
            let at = camera.project(card.bounds.rect(), view);
            let at = point(
                px(at.origin.x + at.size.x * x as f32),
                px(at.origin.y + at.size.y * y as f32),
            );
            // A press beside the canvas would say nothing about the page.
            let (from, to) = (view.origin, view.end());
            ensure!(
                (px(from.x)..px(to.x)).contains(&at.x) && (px(from.y)..px(to.y)).contains(&at.y),
                "that part of the card is out of sight, at {at:?}"
            );
            anyhow::Ok((card.id, at, s.pages.borrow().presented(card.id)))
        })??;
        if !live {
            return self.at(window).click(at).await;
        }
        let (x, y) = (f32::from(at.x).into(), f32::from(at.y).into());
        let start = Instant::now();
        loop {
            let press = self.at(window).host()?.borrow().press_at(page, x, y)?;
            if let Some(press) = press {
                return press();
            }
            ensure!(
                start.elapsed() < Duration::from_secs(4),
                "the page did not paint"
            );
            self.pause(35).await;
        }
    }

    async fn expects(&mut self, window: usize, what: &str) -> Result<()> {
        let start = Instant::now();
        loop {
            let (so, found) = self.holds(window, what)?;
            if so {
                record(what, true);
                return Ok(());
            }
            let late = start.elapsed() > Duration::from_secs(4);
            ensure!(!late, "expected {what}, found {found}");
            self.pause(35).await;
        }
    }

    async fn step(&mut self, window: &mut usize, line: &str) -> Result<()> {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let mut numbers = rest.split(' ').map_while(|n| n.parse::<f64>().ok());
        let mut number = || numbers.next().context("a number is missing");
        let here = *window;
        match what {
            "key" => self.strikes(here, rest)?,
            "type" => self.types(here, &rest.replace("{site}", &self.url)).await?,
            "letters" => {
                let page = self.at(here).update(|s, _, _| s.place.card())?;
                let page = page.context("no page in front")?;
                for letter in rest.chars() {
                    self.letter(here, page, letter)?;
                    self.pause(40).await;
                }
            }
            // Escape from a keyboard, into the page.
            "escape" => {
                let page = self.at(here).update(|s, _, _| s.place.card())?;
                let page = page.context("no page in front")?;
                self.letter(here, page, '\u{1b}')?;
                self.pause(300).await;
            }
            "loads" => self.loads(here, number()? as u64).await?,
            "expect" => self.expects(here, rest).await?,
            "wait" => self.pause(number()? as u64).await,
            "picture" => self.at(here).picture(rest, None).await?,
            "note" => {
                let words = rest.replace("\\n", "\n");
                self.at(here).update(|s, _, _| s.new_note(words))?;
            }
            // The system asks for a folder in a window of its own.
            "folder" => {
                let folder = rest.into();
                self.at(here).update(|s, _, cx| {
                    let new = s.working.new.as_mut();
                    new.context("nothing begins")?.folder = Some(folder);
                    cx.notify();
                    anyhow::Ok(())
                })??;
            }
            // As chosen in the field: how much it may do.
            "mode" => {
                use zephium_host::cards::outside::protocol;
                let mode = protocol::ModeId(rest.into());
                self.at(here).update(|s, _, cx| {
                    if let Some(new) = &mut s.working.new {
                        new.mode = Some(mode);
                        cx.notify();
                        return Ok(());
                    }
                    let last = s.session_layer.read(cx).works.last().map(|w| w.card);
                    let card = s.working.chosen.or(last).context("no piece of work")?;
                    s.configure_session(card, protocol::ConfigChange::Mode(mode), cx);
                    anyhow::Ok(())
                })??;
            }
            "offer" => {
                let (who, rest) = rest.split_once(' ').context("to whom")?;
                let (folder, title) = rest.split_once(' ').context("which task")?;
                self.offers(here, who, folder.into(), title).await?;
            }
            "follow" => {
                let (name, seconds) = rest.split_once(' ').context("how long")?;
                self.follow(here, name, seconds.parse()?).await?;
            }
            // The same, with a yes to what stays in its folder.
            "through" => {
                let (name, seconds) = rest.split_once(' ').context("how long")?;
                self.through(here, name, seconds.parse()?).await?;
            }
            "session" => self.presses(here, rest)?,
            "tasks" => self.at(here).update(|s, _, cx| {
                s.show_panel(Some(crate::shell::places::Panel::Tasks), cx);
            })?,
            "photo" => self.at(here).stand_for(rest).await?,
            "stands" => self.stands(here)?,
            // A press on the first page card, at shares of its width and
            // height: into its page where that is live, else on its picture.
            "card" => self.press_card(here, number()?, number()?).await?,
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
                let start = Instant::now();
                loop {
                    let host = self.at(here).host()?;
                    let pressed = host.borrow().click_at(page, x, y);
                    // A page is shown a moment before it can be pressed.
                    if pressed.is_ok() || start.elapsed() > Duration::from_secs(4) {
                        break pressed?;
                    }
                    self.pause(35).await;
                }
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
                    s.open_page_id()
                        .inspect(|id| s.mute(*id, true, cx))
                        .is_some()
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

    /// Looks on while the agent that was started last works, until it is over
    /// or asks something.
    async fn follow(&mut self, window: usize, name: &str, seconds: u64) -> Result<()> {
        let start = Instant::now();
        let mut moments = [1, 10, 30, 60].into_iter().chain((2..).map(|n| n * 60));
        let mut next = moments.next();
        let mut said = 0;
        loop {
            let since = start.elapsed().as_secs();
            self.at(window).host()?.borrow_mut().hold_active();
            let (state, over) = self.at(window).update(|s, _, cx| {
                let layer = s.session_layer.read(cx);
                let chosen = s.working.chosen.and_then(|c| layer.work(c));
                let work = chosen.or(layer.works.last());
                work.map_or(("none".into(), false), |w| {
                    let asks = w.request().is_some() && !w.answered;
                    (
                        format!(
                            "{:?}, {} files, page {}",
                            w.state,
                            w.files().len(),
                            w.page.is_some()
                        ),
                        asks || (w.ended.is_some() && !w.works()),
                    )
                })
            })?;
            if over || since >= seconds {
                println!("SEEN {name} after {since} s: {state}");
                self.pause(1500).await;
                return self.at(window).picture(&format!("{name}-end"), None).await;
            }
            if next.is_some_and(|at| since >= at) {
                let at = next.take().unwrap_or_default();
                next = moments.next();
                self.at(window)
                    .picture(&format!("{name}-{at}"), None)
                    .await?;
                self.lies(window)?;
            }
            if since / 20 != said {
                said = since / 20;
                println!("SEEN {name} at {since} s: {state}");
            }
            self.pause(100).await;
        }
    }

    /// Follows it to its end and says yes each time it asks to change a file
    /// or to run something harmless. Anything else is left to be looked at.
    async fn through(&mut self, window: usize, name: &str, seconds: u64) -> Result<()> {
        use zephium_host::cards::outside::protocol::RequestKind as Asks;
        const NEVER: [&str; 9] = [
            "curl", "wget", "rm ", "sudo", "install", "npx", "open ", "kill", "~",
        ];
        let start = Instant::now();
        for n in 1.. {
            let left = seconds.saturating_sub(start.elapsed().as_secs());
            self.follow(window, &format!("{name}-{n}"), left).await?;
            let harmless = self.at(window).update(|s, _, cx| {
                let layer = s.session_layer.read(cx);
                let work = s.working.chosen.and_then(|c| layer.work(c))?;
                let asks = work.request().filter(|_| !work.answered)?;
                println!("SEEN {name} asks {:?}", asks.kind);
                match &asks.kind {
                    Asks::Edit { .. } => Some(true),
                    Asks::Command { command, .. } => {
                        Some(!NEVER.iter().any(|word| command.contains(word)))
                    }
                    _ => Some(false),
                }
            })?;
            match harmless {
                Some(true) if left > 0 => self.presses(window, "yes")?,
                _ => return Ok(()),
            }
            self.pause(300).await;
        }
        Ok(())
    }

    /// A task about everything that lies here, on its way to a coding agent.
    async fn offers(
        &mut self,
        window: usize,
        who: &str,
        folder: std::path::PathBuf,
        title: &str,
    ) -> Result<()> {
        use zephium_core::product as p;
        let id = p::ResourceId::generate();
        self.at(window).update(|s, _, cx| {
            let task = p::Task {
                plan: Default::default(),
                id,
                title: title.into(),
                notes: String::new(),
                due: Some(s.today()),
                due_time: None,
                deadline: None,
                repeat: None,
                project: None,
                context: p::TaskContext {
                    owner: p::Owner::Person,
                    workspace: s.workspace(),
                    cards: s.cards().iter().map(|c| c.id).collect(),
                    source: None,
                    watch: None,
                },
                state: p::TaskState::Ready,
                run: false,
                review: false,
            };
            s.commit_plan(p::PlannerEdit::Add(vec![task], None), cx);
        })?;
        self.pause(1200).await;
        self.at(window).update(|s, w, cx| {
            let agent = format!("{{\"kind\":\"{who}\"}}");
            s.offer_task(id, p::Doer::Coding { agent, folder }, w, cx)
        })?;
        Ok(())
    }

    /// What is pressed on the piece of work that is chosen.
    fn presses(&mut self, window: usize, what: &str) -> Result<()> {
        use crate::shell::sessions::SessionIntent as I;
        if what == "give" {
            return self.at(window).update(|s, _, cx| s.give_offered(cx));
        }
        // As from the coding agents in the bar.
        if what == "begin" {
            return self.at(window).update(|s, w, cx| {
                let first = s.working.installed.first().cloned();
                s.begin_session(first.context("no coding agent")?, w, cx);
                Ok(())
            })?;
        }
        self.at(window).update(|s, w, cx| {
            let layer = s.session_layer.read(cx);
            let card = s.working.chosen.or(layer.works.last().map(|w| w.card));
            let card = card.context("no piece of work")?;
            match what {
                "yes" => {
                    let work = s.session_layer.read(cx).work(card);
                    let asks = work.is_some_and(|w| w.request().is_some() && !w.answered);
                    ensure!(asks, "it asks nothing");
                    s.answer_session(card, 0, w, cx)
                }
                // The keyboard goes to the field it is spoken to in.
                "speak" => {
                    s.choose_session(Some(card), w, cx);
                    s.open_words(w, cx)
                }
                "point" => {
                    let page = s.points_at(cx).context("no page to point at")?;
                    s.pick_spot(page, w, cx);
                }
                "bring" => s.session_intent(&I::Join(card), w, cx),
                "part" => s.session_intent(&I::Part(card), w, cx),
                "look" => s.session_intent(&I::Look(card), w, cx),
                "open" => s.session_intent(&I::Open(card), w, cx),
                "file" => s.session_intent(&I::File(card, 0), w, cx),
                "read" => {
                    let work = s.session_layer.read(cx).work(card);
                    let page = work.and_then(|w| w.unread.first()).map(|one| one.page);
                    let page = page.context("nothing it could not read")?;
                    s.session_intent(&I::LetRead(card, page), w, cx)
                }
                "show" => {
                    let run = s.working.run_of(card).context("no run")?;
                    s.fold_task(cx);
                    s.open_work(run, w, cx)
                }
                _ => anyhow::bail!("nothing to press"),
            }
            Ok(())
        })?
    }

    pub(super) async fn by_hand(&mut self) -> Result<()> {
        let steps = std::env::var_os("ZEPHIUM_CHECK_WALK").context("no walk")?;
        let steps = std::fs::read_to_string(steps)?;
        self.front(0).await?;
        let (mut window, mut first) = (0, None);
        for (n, line) in steps.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Err(why) = self.step(&mut window, line).await {
                let why = format!("step {}, \"{line}\": {why:#}", n + 1);
                println!("SEEN stopped at {why}");
                record(&format!("step {}", n + 1), false);
                first.get_or_insert(why);
            }
        }
        let end = first.map_or("every step went well".into(), |f| {
            format!("FAILED first at {f}")
        });
        println!("SEEN walk: {end}");
        self.at(window).picture("walk-end", None).await?;
        println!("PASS journey complete");
        println!("QUITTING");
        self.cx.update(crate::request_quit);
        Ok(())
    }
}
