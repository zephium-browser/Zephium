//! A conversation with one's agent in the real window: how it begins beside
//! a page and on the canvas, what it is like in the middle, and what is
//! there after a restart. Its questions are real ones and cost money, so
//! there are no more than it takes.
use super::*;
use answer::RunIntent;

/// Read in full, without a sign-in.
const PAGE: &str = "https://en.wikipedia.org/wiki/Sagrada_Fam%C3%ADlia";
const OTHERS: [&str; 2] = [
    "https://en.wikipedia.org/wiki/Park_G%C3%BCell",
    "https://en.wikipedia.org/wiki/Casa_Batll%C3%B3",
];
const CODE: &str = "https://github.com/rust-lang/rust";
const GROWN: [&str; 3] = [
    "https://en.wikipedia.org/wiki/Orchard",
    "https://en.wikipedia.org/wiki/Vineyard",
    "https://en.wikipedia.org/wiki/Hedge",
];

/// How long it is listened to.
#[derive(Clone, Copy)]
enum Until {
    Over,
    /// Milliseconds.
    After(u128),
    /// Letters on the screen.
    Shown(usize),
}

/// Words on their way: when, how many came from the network and how many
/// were on the screen.
type Came = Vec<(u128, usize, usize)>;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn speaks(&mut self, stage: &str) -> Result<()> {
        match stage {
            "first" => self.speaks_first().await,
            "canvas" => self.speaks_canvas(false).await,
            "made" => self.speaks_canvas(true).await,
            "look" => self.looks_again(1).await,
            "back" => self.looks_again(0).await,
            "on" | "table" | "chosen" | "short" => self.speaks_on(stage).await,
            _ => self.speaks_again().await,
        }
    }

    async fn talk_out(&mut self) -> Result<()> {
        self.update(|s, w, cx| {
            if !s.aside_out() {
                s.toggle_talk(w, cx);
            }
        })?;
        self.pause(700).await;
        Ok(())
    }

    /// Types it into the field at the foot and sends it, as a person does.
    fn say_here(&mut self, words: &str) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        self.update(|s, w, cx| {
            s.keep_speaking(w, cx)
                .update(cx, |line, cx| line.set_value(words.to_owned(), w, cx));
            s.converse(None, w, cx);
        })
    }

    async fn page_known(&mut self) -> Result<()> {
        let known = |s: &Shell| s.front.tools.about.is_some();
        for _ in 0..40 {
            self.host()?.borrow_mut().hold_active();
            if self.shell.read_with(self.cx, |s, _| known(s))? {
                break;
            }
            self.pause(250).await;
        }
        self.pause(400).await;
        let kind = self.shell.read_with(self.cx, |s, _| {
            let about = s.front.tools.about.as_ref();
            about.map(|a| (a.kind, a.readable, a.failure))
        })?;
        println!("SEEN page {kind:?}");
        Ok(())
    }

    /// Looks on until nothing is on its way, and says what came when. Every
    /// so often `film` keeps a picture of it.
    async fn hears(&mut self, name: &str, film: bool, until: Until) -> Result<bool> {
        let started = Instant::now();
        let mut came: Came = vec![];
        let mut frames: Vec<image::RgbaImage> = vec![];
        let (mut last, mut writes) = (0, false);
        let done = loop {
            self.host()?.borrow_mut().hold_active();
            let at = started.elapsed().as_millis();
            let (over, ok, words, shown) = self.shell.read_with(self.cx, |s, cx| {
                let a = &s.connected.agent;
                let row = a.key.and_then(|k| s.store.state.runs.entries.get(&k.run));
                let words = row.map_or(0, |r| r.streaming.chars().count());
                let shown = a.key.map_or(0, |k| s.dialogue.read(cx).told_of(k.run));
                (!a.live && a.start.is_none(), a.done, words, shown)
            })?;
            if came
                .last()
                .is_none_or(|(_, w, s)| (*w, *s) != (words, shown))
            {
                came.push((at, words, shown));
            }
            writes |= words > 0 || shown > 0;
            if film && writes && at >= last + 60 && frames.len() < 240 {
                last = at;
                let image = self.cx.update(|w, cx| {
                    w.draw(cx).clear(cx);
                    w.render_to_image()
                })??;
                let (wide, high) = image.dimensions();
                let part = wide.min(800);
                frames
                    .push(image::imageops::crop_imm(&image, wide - part, 0, part, high).to_image());
            }
            let still = came.last().is_none_or(|(t, ..)| at > t + 700);
            if over && at > 400 && still {
                break ok;
            }
            let enough = match until {
                Until::Over => false,
                Until::After(ms) => at > ms,
                Until::Shown(letters) => shown > letters,
            };
            if enough || at > 120_000 {
                break false;
            }
            // It would wait for somebody to open a page.
            let needs = self.shell.read_with(self.cx, |s, _| {
                matches!(
                    s.running.as_ref().map(|r| &r.view.now),
                    Some(answer::Now::NeedsPage(_))
                )
            })?;
            if needs && at > 20_000 {
                record("no page has to be opened", false);
                break false;
            }
            self.pause(8).await;
        };
        let took = started.elapsed().as_millis();
        println!("SEEN {name} took {took} ms, done {done}");
        // The gaps between what came, and between what was shown.
        let gaps = |of: fn(&(u128, usize, usize)) -> usize| {
            let mut steps: Vec<(u128, usize)> = vec![];
            for one in &came {
                if steps.last().is_none_or(|(_, n)| of(one) > *n) && of(one) > 0 {
                    steps.push((one.0, of(one)));
                }
            }
            let mut waits: Vec<_> = steps.windows(2).map(|w| w[1].0 - w[0].0).collect();
            let mut jumps: Vec<_> = steps.windows(2).map(|w| w[1].1 - w[0].1).collect();
            waits.sort_unstable();
            jumps.sort_unstable();
            let part = |n: usize, d: usize| waits.len().saturating_sub(1) * n / d;
            let most = (waits.last().copied(), jumps.last().copied());
            let first = steps.first().map(|s| s.0);
            let (mid, late) = (part(1, 2), part(19, 20));
            let of = |all: &[u128], n: usize| all.get(n).copied();
            (
                first,
                steps.len(),
                of(&waits, mid),
                of(&waits, late),
                most,
                jumps.get(mid).copied(),
            )
        };
        println!(
            "SEEN {name} network first/steps/median/p95/(wait,jump)/jump {:?}",
            gaps(|c| c.1)
        );
        println!(
            "SEEN {name} screen first/steps/median/p95/(wait,jump)/jump {:?}",
            gaps(|c| c.2)
        );
        if !frames.is_empty() {
            let to = self.out.join(format!("film-{name}"));
            std::fs::create_dir_all(&to)?;
            let under: gpui::Rgba = self
                .cx
                .update(|_, cx| cx.look().palette.surface.chrome)?
                .into();
            tokio::task::spawn_blocking(move || -> Result<()> {
                for (n, mut frame) in frames.into_iter().enumerate() {
                    for px in frame.pixels_mut() {
                        let a = f32::from(px[3]) / 255.;
                        for (i, c) in [under.r, under.g, under.b].into_iter().enumerate() {
                            let mixed = f32::from(px[i]) + c * 255. * (1. - a);
                            px[i] = mixed.round().min(255.) as u8;
                        }
                        px[3] = 255;
                    }
                    frame.save(to.join(format!("{n:03}.png")))?;
                }
                Ok(())
            })
            .await??;
        }
        self.spent(0).await?;
        Ok(done)
    }

    async fn speaks_first(&mut self) -> Result<()> {
        self.fresh().await?;
        self.talk_out().await?;
        self.picture("01-canvas-nothing", None).await?;

        let mut cards = vec![];
        for url in OTHERS {
            cards.push(self.enter(url).await?);
            self.pause(2500).await;
        }
        let page = self.enter(PAGE).await?;
        cards.push(page);
        self.pause(2500).await;
        self.talk_out().await?;
        self.page_known().await?;
        self.picture("02-page-begins", None).await?;

        // The first of what it offers, filmed.
        self.say_here("What does it come down to?")?;
        let ok = self.hears("page", true, Until::Over).await?;
        // Without an answer the others would be asked for nothing.
        ensure!(record("a page is told in short", ok));
        self.picture("03-page-said", None).await?;

        // Asked on beside the page, and stopped while it writes.
        self.say_here("What went wrong while it was built, one after another?")?;
        self.hears("long", true, Until::Shown(160)).await?;
        self.picture("04-page-works", None).await?;
        self.update(|s, w, cx| {
            let id = s.running.as_ref().map_or(0, |r| r.view.id);
            s.run_intent(RunIntent::Stop(id), w, cx);
        })?;
        self.pause(1500).await;
        self.picture("05-page-stopped", None).await?;
        self.spent(0).await?;

        self.update(|s, w, cx| s.go_back(w, cx))?;
        self.pause(1500).await;
        self.update(|s, w, cx| {
            s.canvas.update(cx, |c, cx| {
                c.selection.ids = cards.iter().map(|id| canvas_id(*id)).collect();
                cx.notify();
            });
            s.talk_of(None, w, cx);
        })?;
        self.talk_out().await?;
        self.picture("06-canvas-begins", None).await?;

        // One that takes several steps, and is told something meanwhile.
        self.say_here("Which one should I take?")?;
        self.hears("asks", false, Until::After(1200)).await?;
        self.say_here("We have two small children and only a morning.")?;
        self.pause(1200).await;
        self.picture("07-canvas-told", None).await?;
        let ok = self.hears("canvas", true, Until::Over).await?;
        record("three pages held against each other", ok);
        self.pause(1200).await;
        self.picture("08-canvas-said", None).await?;
        let said = self
            .shell
            .read_with(self.cx, |s, cx| s.dialogue.read(cx).conversations().len())?;
        ensure!(record("two conversations", said == 2), "{said}");
        self.update(|s, _, cx| {
            s.canvas.update(cx, |c, _| c.selection = Default::default());
            cx.notify();
        })?;
        self.enter(CODE).await?;
        self.pause(3000).await;
        self.talk_out().await?;
        self.page_known().await?;
        self.update(|s, w, cx| s.talk_of(None, w, cx))?;
        self.pause(500).await;
        self.picture("09-code-begins", None).await?;
        self.update(|s, w, cx| s.go_back(w, cx))?;
        self.pause(1500).await;
        Ok(())
    }

    /// One question alone, of three pages chosen on the canvas, with
    /// something said meanwhile. With a made up answer it costs nothing, and
    /// one more is asked and stopped.
    async fn speaks_canvas(&mut self, made: bool) -> Result<()> {
        self.fresh().await?;
        let mut cards = vec![];
        for url in [OTHERS[0], OTHERS[1], PAGE] {
            cards.push(self.enter(url).await?);
            self.pause(2500).await;
        }
        if made {
            let script = crate::pages::runs::replay::Scripted::lumps(1).ok();
            self.update(|s, _, _| s.connected.agent.script = script)?;
            self.talk_out().await?;
            self.page_known().await?;
            self.say_here("Is it worth a morning with small children?")?;
            let ok = self.hears("page", true, Until::Over).await?;
            record("a page is told in full", ok);
            self.picture("03-page-said", None).await?;
        }
        self.update(|s, w, cx| s.go_back(w, cx))?;
        self.pause(1500).await;
        self.update(|s, w, cx| {
            s.talk_of(None, w, cx);
            s.canvas.update(cx, |c, cx| {
                c.selection.ids = cards.iter().map(|id| canvas_id(*id)).collect();
                cx.notify();
            });
        })?;
        self.talk_out().await?;
        self.picture("06-canvas-begins", None).await?;
        self.say_here("Which one should I take?")?;
        self.hears("asks", false, Until::After(1200)).await?;
        if !made {
            self.say_here("We have two small children and only a morning.")?;
        }
        self.pause(300).await;
        self.picture("07-canvas-told", None).await?;
        let ok = self.hears("canvas", true, Until::Over).await?;
        record("three pages held against each other", ok);
        self.pause(2500).await;
        self.picture("08-canvas-said", None).await?;
        if made {
            self.say_here(crate::pages::runs::replay::ENDLESS)?;
            self.hears("rain", false, Until::Shown(60)).await?;
            self.picture("09-canvas-writes", None).await?;
            self.update(|s, w, cx| {
                let id = s.running.as_ref().map_or(0, |r| r.view.id);
                s.run_intent(RunIntent::Stop(id), w, cx);
            })?;
            let over = self.wait("stopped", |s| !s.connected.agent.live).await?;
            record("it stops when it is told to", over);
            self.pause(1000).await;
            self.picture("10-canvas-stopped", None).await?;
        }
        Ok(())
    }

    /// A question and one that goes on from it, beside a page or of one or
    /// three on the canvas. The answer to that one comes while a page is open.
    async fn speaks_on(&mut self, how: &str) -> Result<()> {
        self.fresh().await?;
        let mut cards = vec![];
        for url in GROWN {
            cards.push(self.enter(url).await?);
            self.pause(2500).await;
        }
        if how != "short" {
            self.update(|s, w, cx| s.go_back(w, cx))?;
            self.pause(1500).await;
            self.update(|s, _, cx| {
                s.canvas.update(cx, |c, cx| {
                    let last = cards.iter().rev().take(if how == "table" { 1 } else { 3 });
                    c.selection.ids = last.map(|id| canvas_id(*id)).collect();
                    cx.notify();
                });
            })?;
            self.pause(500).await;
            self.picture("20-before", None).await?;
        }
        self.talk_out().await?;
        if how == "short" {
            self.page_known().await?;
        }
        self.picture("21-begins", None).await?;
        if how == "on" {
            self.update(|s, w, cx| s.toggle_talk(w, cx))?;
            self.pause(900).await;
            self.picture("21-closed", None).await?;
            self.talk_out().await?;
        }
        if how == "on" || how == "short" {
            let script = crate::pages::runs::replay::Scripted::lumps(1).ok();
            self.update(|s, _, _| s.connected.agent.script = script)?;
        }
        let asks: &[&str] = match how {
            "short" => &[
                "what is the difference between a hedge and a fence",
                "how many plants does one metre of hedge need",
                "and in one short sentence",
            ],
            "table" => &[
                "which hedge plant here needs the most trimming in a year",
                "make a small table of it",
            ],
            _ => &[
                "which of these needs the most work in a year",
                "make a small table of it",
            ],
        };
        for (n, words) in asks.iter().enumerate() {
            // What goes on from both is for the real model.
            if how == "short" && n == 2 {
                self.update(|s, _, _| s.connected.agent.script = None)?;
            }
            self.say_here(words)?;
            let leaves = how != "short" && n == 1;
            if leaves {
                self.pause(250).await;
                self.update(|s, w, cx| s.enter_card(cards[1], w, cx))?;
            }
            let ok = self.hears(&format!("on-{n}"), false, Until::Over).await?;
            record("what was asked on is answered", ok);
            if leaves {
                self.picture("22-open", None).await?;
                self.update(|s, w, cx| s.go_back(w, cx))?;
            }
            self.pause(1500).await;
            if leaves {
                let seen = self
                    .shell
                    .read_with(self.cx, |s, cx| s.answer_in_sight(cx))?;
                record("the answer is in sight", seen);
            }
            self.picture(&format!("22-said-{n}"), None).await?;
        }
        Ok(())
    }

    async fn looks_again(&mut self, meanwhile: usize) -> Result<()> {
        self.pause(2500).await;
        let seen = |s: &Shell, cx: &gpui::App| s.answer_in_sight(cx);
        let seen = self.shell.read_with(self.cx, seen)?;
        record("what they saw last is in sight again", seen);
        self.talk_out().await?;
        self.pause(1500).await;
        self.picture("11-restarted", None).await?;
        let said = self.shell.read_with(self.cx, |s, cx| {
            let dialogue = s.dialogue.read(cx);
            let run = dialogue.runs().next();
            let came = run.and_then(|run| dialogue.came(run));
            came.map(|(_, came)| came.said.len())
        })?;
        record(
            "what was said meanwhile is there again",
            said == Some(meanwhile),
        );
        Ok(())
    }

    async fn speaks_again(&mut self) -> Result<()> {
        self.pause(2500).await;
        self.talk_out().await?;
        // It comes to where one was, or is gone to.
        if self.shell.read_with(self.cx, |s, cx| {
            s.dialogue.read(cx).conversations().is_empty()
        })? {
            let places = self.shell.read_with(self.cx, |s, _| {
                let rows = s.store.state.places.active.iter();
                rows.filter(|r| r.day.is_none())
                    .map(|r| r.id)
                    .collect::<Vec<_>>()
            })?;
            for id in places {
                self.update(|s, w, cx| s.switch_workspace(id, w, cx))?;
                self.pause(1800).await;
                if self.shell.read_with(self.cx, |s, cx| {
                    !s.dialogue.read(cx).conversations().is_empty()
                })? {
                    break;
                }
            }
        }
        self.pause(1500).await;
        self.picture("11-restarted", None).await?;
        let (all, said) = self.shell.read_with(self.cx, |s, cx| {
            let dialogue = s.dialogue.read(cx);
            let run = dialogue.runs().next();
            let came = run.and_then(|run| dialogue.came(run));
            let said = came.map(|(_, came)| came.said.len());
            (dialogue.conversations().len(), said)
        })?;
        record("both conversations are there again", all == 2);
        record("what was said meanwhile is there again", said == Some(1));

        let at = self
            .update(|s, _, _| s.companion.earlier_at.get())?
            .context("no way to earlier ones")?;
        self.click(at).await?;
        self.pause(600).await;
        self.picture("12-earlier", None).await?;
        self.key("escape")?;
        self.pause(300).await;

        // Yesterday's: gone back to, and asked on there.
        self.update(|s, w, cx| {
            let first = s.dialogue.read(cx).conversations().last().map(|c| c.first);
            s.talk_of(first, w, cx);
        })?;
        self.pause(1500).await;
        self.picture("13-first-again", None).await?;
        self.say_here("Say it in one sentence, for a postcard.")?;
        let ok = self.hears("again", true, Until::Over).await?;
        record("asked on after a restart", ok);
        self.pause(800).await;
        self.picture("14-asked-on", None).await?;
        let all = self
            .shell
            .read_with(self.cx, |s, cx| s.dialogue.read(cx).conversations().len())?;
        record("it went on where it was", all == 2);
        Ok(())
    }
}
