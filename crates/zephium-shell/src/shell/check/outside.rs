use super::*;
use zephium_core::product::{Assignment, Doer, PlanStep, PlannerEdit};
use zephium_host::cards::runs::Effect;

/// What the person gives to the program that came in, in a real errand.
const GIVEN: &str = "Find which contractions slugify still cuts in two";

/// Another program works here through the real command line. The supervisor
/// types its commands. This side is the person: it answers, looks and stops.
impl<H: Capture> Check<'_, H> {
    pub(super) async fn outside(&mut self, port: u16) -> Result<()> {
        self.fresh().await?;
        let live = std::env::var("ZEPHIUM_CHECK_ERRANDS_PAGE").ok();
        // Lets the two camera pages load from the check's own site.
        if live.is_none() {
            zephium_host::cards::runs::replay::Scripted::local(port)
                .ok()
                .context("local pages")?;
        }
        let host = self
            .update(|s, _, _| s.connected.outside.clone())?
            .context("no place for other agents")?;
        ensure!(host.enable(true).await.is_ok());
        for _ in 0..100 {
            if host.listening() {
                break;
            }
            self.pause(50).await;
        }
        ensure!(record("outside listening", host.listening()));
        if live.is_some() {
            // Nobody is here to answer an engine that asks for consent.
            self.update(|s, _, cx| {
                s.set(
                    zephium_core::preferences::Preference::Engine,
                    zephium_core::preferences::PreferenceValue::Text("duckduckgo".into()),
                    cx,
                )
            })?;
        }
        let own = live
            .as_deref()
            .unwrap_or("https://cameras.example.org/a7-iii");
        self.enter(own).await?;
        self.update(|s, w, cx| s.escape(w, cx))?;
        std::fs::write(
            self.out.join("outside-ready"),
            zephium_host::launch::identifier(),
        )?;
        let (mut joined, mut asked, mut pressed, mut worked, mut stopped) =
            (false, false, false, false, false);
        let (mut given, mut answered, mut over) = (live.is_none(), false, false);
        let mut began = None;
        let mut moments = [(1, "1"), (10, "10"), (60, "60")].into_iter().peekable();
        let start = Instant::now();
        while !self.out.join("outside-done").exists() {
            ensure!(
                start.elapsed() < Duration::from_secs(1100),
                "errands took too long"
            );
            self.host()?.borrow_mut().hold_active();
            let question = self.update(|s, _, _| {
                s.outside
                    .front()
                    .filter(|(_, r)| r.who.is_some() && s.connected.permission_reply.is_none())
                    .map(|(id, _)| *id)
            })?;
            if let Some(id) = question {
                if !joined {
                    self.picture("outside-1-asks", None).await?;
                }
                joined = true;
                self.update(|s, _, cx| s.choose_access(id, true, true, cx))?;
            }
            if !given && let Some(program) = self.update(|s, _, _| s.programs().next())? {
                given = true;
                let step = PlanStep {
                    due: None,
                    title: GIVEN.into(),
                    assignment: Assignment {
                        doer: Doer::Offered(program.0),
                        review: true,
                        start_ms: None,
                        without: vec![],
                    },
                    after: vec![],
                };
                let edit = PlannerEdit::Accept(vec![step]);
                self.update(|s, _, cx| s.commit_plan(edit, cx))?;
                self.pause(1500).await;
                self.picture("outside-1-given", None).await?;
                std::fs::write(self.out.join("outside-given"), "")?;
            }
            // It works in a workspace of its own. The person goes and looks.
            self.update(|s, w, cx| {
                if let Some(key) = s.store.state.runs.active.first().copied()
                    && s.workspace() != Some(key.workspace)
                {
                    s.switch_workspace(key.workspace, w, cx);
                }
            })?;
            // The one that came in, whether it asks something, and what.
            let visit = self.update(|s, _, cx| {
                let layer = s.session_layer.read(cx);
                let work = layer.works.iter().find(|w| w.visitor)?;
                let run = s
                    .store
                    .state
                    .runs
                    .entries
                    .get(&s.working.run_of(work.card)?);
                let effect = run.and_then(|r| r.permission.as_ref()).map(|q| q.effect);
                let asks = work.request().is_some() && !work.answered;
                Some((work.card, asks, effect, work.works()))
            })?;
            if let Some((card, asks, effect, works)) = visit {
                let since = began.get_or_insert_with(Instant::now).elapsed();
                if live.is_some()
                    && let Some((_, name)) =
                        moments.next_if(|(at, _)| since >= Duration::from_secs(*at))
                {
                    self.picture(&format!("outside-2-second-{name}"), None)
                        .await?;
                }
                // The page is to change before they answer.
                let held = asks && self.out.join("outside-hold").exists();
                if held {
                    std::fs::write(self.out.join("outside-asked"), "")?;
                }
                if asks && !held {
                    let (seen, name) = match effect {
                        Some(Effect::Enter) => (&mut asked, "outside-3-site"),
                        Some(_) => (&mut pressed, "outside-4-press"),
                        None => (&mut answered, "outside-3-question"),
                    };
                    if !std::mem::replace(seen, true) {
                        self.picture(name, None).await?;
                    }
                    self.update(|s, w, cx| s.answer_session(card, 0, w, cx))?;
                }
                if live.is_some()
                    && !works
                    && !asks
                    && !over
                    && self.out.join("outside-left").exists()
                {
                    over = true;
                    self.pause(1000).await;
                    self.picture("outside-5-end", None).await?;
                    std::fs::write(self.out.join("outside-seen"), "")?;
                }
                let pages = self.update(|s, _, _| {
                    let pages = s.cards().iter();
                    pages
                        .filter(|c| matches!(c.kind, CardKind::Page(_)))
                        .count()
                })?;
                if works && pages > 2 && !std::mem::replace(&mut worked, pages > 2) {
                    self.picture("outside-2-works", None).await?;
                }
                // The supervisor wants to be stopped now, as a person would do it.
                if !stopped && works && self.out.join("outside-stop").exists() {
                    stopped = true;
                    self.picture("outside-5-canvas", None).await?;
                    self.update(|s, _, cx| s.halt_session(card, cx))?;
                    let runs = |s: &Shell| s.store.state.runs.entries.values().any(|r| r.live);
                    ensure!(self.wait("outside work stopped", |s| !runs(s)).await?);
                    std::fs::write(self.out.join("outside-stopped"), "")?;
                }
            }
            self.pause(100).await;
        }
        record("outside asked to join", joined);
        // Only a real site can ask for the first, and only the check's for the
        // second.
        println!("SEEN outside site question {asked}, press {pressed}");
        if std::env::var_os("ZEPHIUM_CHECK_ERRANDS").is_none() {
            record("outside asked before a press", pressed);
        }
        self.update(|s, _, cx| s.show_settings(places::settings::Group::Connections, cx))?;
        self.pause(500).await;
        self.picture("outside-6-settings", None).await
    }
}
