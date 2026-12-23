//! What everyday moments cost on the real window over real pages: how long
//! until something is seen to change, and which frames of the movement came
//! late. It needs the window in front, since one behind draws less often.
use super::*;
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
