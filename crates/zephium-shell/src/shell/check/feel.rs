//! What everyday moments cost on the real window over real pages: how long
//! until something is seen to change, and which frames of the movement came
//! late. It needs the window in front, since one behind draws less often.
use super::*;
use crate::shell::tools::Tool;
use gpui::profiler::journal::{ForegroundEvent as Work, ForegroundJournalEntry, IntervalBoundary};
use gpui::profiler::PresentTiming;

const ROUNDS: usize = 5;
/// Longer than any movement here, with the pages' own answer to it.
const MOMENT: u64 = 1300;

#[derive(Default)]
struct Felt {
    first: Vec<f64>,
    frames: Vec<f64>,
    dropped: u64,
    refresh: f64,
    worst: (f64, String),
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}

fn tell(work: &Work) -> String {
    let what = match work {
        Work::TaskPoll(t) => {
            let file = t.location.file().rsplit('/').next().unwrap_or_default();
            format!("task {file}:{}", t.location.line())
        }
        Work::Action(a) => format!("action {}", a.name),
        Work::Input(i) => format!("input {}", i.kind),
        Work::Draw(d) => format!(
            "draw (layout {:.1} prepaint {:.1} paint {:.1})",
            ms(d.phases.request_layout),
            ms(d.phases.prepaint),
            ms(d.phases.paint)
        ),
        Work::View(v) => {
            let name = v.name.rsplit("::").next().unwrap_or_default();
            format!("{name} {}", v.phase.as_str())
        }
        Work::Present(_) => "present".into(),
        Work::SmallPolls(_) => "small tasks".into(),
    };
    format!("{what} {:.1}", ms(work.duration()))
}

impl Felt {
    fn take(&mut self, start: Instant, entries: Vec<ForegroundJournalEntry>) {
        let mut works = vec![];
        let mut last: Option<PresentTiming> = None;
        for entry in entries {
            match entry {
                ForegroundJournalEntry::Event(work) => works.push(work),
                ForegroundJournalEntry::Boundary(IntervalBoundary::Presented(shown)) => {
                    let now = shown.presentation;
                    if now.present_end < start {
                        continue;
                    }
                    self.refresh = shown.frame.refresh_interval.map_or(self.refresh, ms);
                    let since = last.map_or(start, |p| p.present_end);
                    let took = match last {
                        None => {
                            self.first.push(ms(now.present_end - start));
                            None
                        }
                        Some(_) => now.animation_interval.map(ms),
                    };
                    last = Some(now);
                    let Some(took) = took else { continue };
                    self.frames.push(took);
                    self.dropped += (took / self.refresh.max(1.)).round().max(1.) as u64 - 1;
                    if took > self.worst.0 {
                        let mut here: Vec<_> = works
                            .iter()
                            .filter(|w| w.end_time() > since && w.start_time() < now.present_end)
                            .collect();
                        here.sort_by_key(|w| std::cmp::Reverse(w.duration()));
                        let here: Vec<_> = here.into_iter().take(6).map(tell).collect();
                        let at = ms(since - start);
                        self.worst = (took, format!("at {at:.0} ms: {}", here.join(", ")));
                    }
                }
                _ => {}
            }
        }
    }

    fn say(mut self, name: &str) {
        self.first.sort_by(f64::total_cmp);
        self.frames.sort_by(f64::total_cmp);
        let n = self.first.len();
        let usual = self.frames.get(self.frames.len() / 2).copied();
        let most = self.first.last().copied().unwrap_or_default();
        println!(
            "SEEN feel {name}: first change {:.1} ms, at most {most:.1}; {} frames of {:.1} ms, \
             usual {:.1}, {} dropped, longest {:.1} ms",
            self.first.get(n / 2).copied().unwrap_or_default(),
            self.frames.len(),
            self.refresh,
            usual.unwrap_or_default(),
            self.dropped,
            self.worst.0
        );
        println!("SEEN worst {name} {}", self.worst.1);
    }
}

impl<H: Capture> Check<'_, H> {
    async fn felt(
        &mut self,
        felt: &mut Felt,
        act: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
        then: impl Fn(&Shell) -> bool,
    ) -> Result<()> {
        let mut seen = self
            .cx
            .update(|_, cx| cx.foreground_journal().collector())?;
        let start = Instant::now();
        self.update(act)?;
        self.pause(MOMENT).await;
        let drained = seen.collect_unseen();
        ensure!(drained.lost == 0, "lost {} entries", drained.lost);
        felt.take(start, drained.entries);
        ensure!(self.within_seconds("moment", 8, then).await?);
        ensure!(self.cx.update(|w, _| w.is_window_active())?, "not in front");
        self.pause(200).await;
        Ok(())
    }

    /// Scrolls a page that moves without end and tells, every twenty of its
    /// frames, how far apart they came. The window has nothing to draw.
    async fn scrolled(&mut self, name: &str, page: CardId) -> Result<()> {
        let mut seen = self
            .cx
            .update(|_, cx| cx.foreground_journal().collector())?;
        let (mut told, mut late, mut frames, mut worst) = (String::new(), 0, 0, 0f64);
        for step in 0..200 {
            let at = PagePosition {
                scroll: 40 + step * 6,
                zoom_percent: 100,
            };
            self.host()?.borrow().move_page(page, at)?;
            self.pause(16).await;
            let title = self.shell.read_with(self.cx, |s, _| {
                s.page_state(page).map(|p| p.title.to_string())
            })?;
            let title = title.unwrap_or_default();
            if title == told {
                continue;
            }
            // What it says first is about the time before.
            let before = std::mem::replace(&mut told, title);
            let words: Vec<_> = told.split(' ').collect();
            let [n, .., most, _] = words[..] else {
                continue;
            };
            if let (false, Ok(n), Ok(most)) =
                (before.is_empty(), n.parse::<u32>(), most.parse::<f64>())
            {
                frames += n;
                late += u32::from(most > 25.);
                worst = worst.max(most);
            }
        }
        let drawn = seen.collect_unseen().entries;
        let drawn = drawn.iter().filter(|entry| {
            matches!(
                entry,
                ForegroundJournalEntry::Boundary(IntervalBoundary::Presented(_))
            )
        });
        println!(
            "SEEN feel {name}: {frames} frames of the page, {late} times one came late, \
             longest {worst:.1} ms; the window drew {}",
            drawn.count()
        );
        Ok(())
    }

    pub(super) async fn feel(&mut self) -> Result<()> {
        self.cx.update(|w, cx| {
            cx.activate(true);
            w.activate_window();
        })?;
        let pages = std::env::var("ZEPHIUM_CHECK_PAGES")
            .unwrap_or_else(|_| format!("{0}long {0}workflow", self.url));
        let mut cards = vec![];
        for url in pages.split_whitespace() {
            cards.push(self.enter(url).await?);
            self.pause(2500).await;
        }
        let [other, .., page] = cards[..] else {
            anyhow::bail!("two pages are needed");
        };
        self.update(|s, _, cx| s.keep_card(true, cx))?;
        self.pause(1000).await;

        let [mut away, mut back] = [Felt::default(), Felt::default()];
        for _ in 0..ROUNDS {
            let press = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
                s.command(Command::Sidebar, w, cx)
            };
            self.felt(&mut away, press, |s| !s.keeps_card()).await?;
            self.felt(&mut back, press, |s| s.keeps_card()).await?;
        }
        away.say("sidebar out");
        back.say("sidebar in");

        self.update(|s, _, cx| s.keep_card(false, cx))?;
        self.pause(1000).await;
        let [mut away, mut back] = [Felt::default(), Felt::default()];
        for _ in 0..ROUNDS {
            let come = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                s.turn_card_to(Tool::Home, cx)
            };
            self.felt(&mut back, come, Shell::card_over).await?;
            let go = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                s.go_in(cx);
            };
            self.felt(&mut away, go, |s| !s.card_out()).await?;
        }
        back.say("card over the page comes");
        away.say("card over the page goes");
        self.update(|s, _, cx| s.keep_card(true, cx))?;
        self.pause(1000).await;

        let [mut away, mut back] = [Felt::default(), Felt::default()];
        for _ in 0..ROUNDS {
            let press = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
                s.toggle_talk(w, cx);
            };
            self.felt(&mut back, press, |s| s.aside_out()).await?;
            self.felt(&mut away, press, |s| !s.aside_out()).await?;
        }
        back.say("agent in");
        away.say("agent out");

        let [mut away, mut back] = [Felt::default(), Felt::default()];
        for _ in 0..ROUNDS {
            self.felt(&mut back, |s, w, cx| s.new_field(w, cx), |s| s.field.open)
                .await?;
            self.felt(
                &mut away,
                |s, w, cx| s.command(Command::Escape, w, cx),
                |s| !s.field.open,
            )
            .await?;
        }
        back.say("field opens");
        away.say("field closes");

        let [mut away, mut back] = [Felt::default(), Felt::default()];
        for _ in 0..ROUNDS {
            self.felt(
                &mut away,
                |s, w, cx| s.go_back(w, cx),
                |s| s.place == Place::Canvas,
            )
            .await?;
            self.felt(
                &mut back,
                |s, w, cx| s.enter_card(page, w, cx),
                |s| s.place == Place::Open(page),
            )
            .await?;
        }
        away.say("page to canvas");
        back.say("canvas to page");

        let mut turn = Felt::default();
        for _ in 0..ROUNDS {
            for to in [other, page] {
                self.felt(
                    &mut turn,
                    |s, w, cx| s.enter_card(to, w, cx),
                    |s| s.place == Place::Open(to),
                )
                .await?;
            }
        }
        turn.say("tabs");

        let plays = self.enter(&format!("{}playing", self.url)).await?;
        self.update(|s, _, cx| s.keep_card(false, cx))?;
        self.pause(1500).await;
        self.scrolled("scroll alone", plays).await?;
        self.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
        self.pause(1000).await;
        self.scrolled("scroll under the card", plays).await?;
        self.update(|s, w, cx| {
            s.keep_card(true, cx);
            s.go_back(w, cx);
        })?;
        self.pause(1200).await;

        let first = self.shell.read_with(self.cx, |s, _| s.workspace())?;
        let first = first.context("no workspace")?;
        self.update(|s, w, cx| s.create_workspace(w, cx))?;
        let made = |s: &Shell| s.workspace().is_some_and(|w| w != first);
        ensure!(self.wait("second workspace", made).await?);
        let second = self.shell.read_with(self.cx, |s, _| s.workspace())?;
        let second = second.context("no workspace")?;
        let url = pages.split_whitespace().next().unwrap_or_default();
        self.enter(&format!("{url}?second")).await?;
        self.pause(2500).await;
        self.update(|s, w, cx| s.go_back(w, cx))?;
        self.pause(1200).await;
        let mut turn = Felt::default();
        for _ in 0..ROUNDS {
            for to in [first, second] {
                self.felt(
                    &mut turn,
                    |s, w, cx| s.switch_workspace(to, w, cx),
                    |s| s.workspace() == Some(to) && s.place == Place::Canvas,
                )
                .await?;
            }
        }
        turn.say("workspaces");
        self.picture("feel", None).await
    }
}
