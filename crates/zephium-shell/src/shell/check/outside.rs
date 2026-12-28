use super::*;
use answer::{Now, RunIntent};
use flow::FlowIntent;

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
            let stop = self.update(|s, _, _| s.flow.stop.as_ref().map(|q| q.kind))?;
            // The page is to change before they answer.
            let held = stop.is_some() && self.out.join("outside-hold").exists();
            if held {
                std::fs::write(self.out.join("outside-asked"), "")?;
            }
            if let Some(kind) = stop.filter(|_| !held) {
                let first = if kind == flow::Consequence::LetRead {
                    !std::mem::replace(&mut asked, true)
                } else {
                    !std::mem::replace(&mut pressed, true)
                };
                if first {
                    let name = if kind == flow::Consequence::LetRead {
                        "outside-3-site"
                    } else {
                        "outside-4-press"
                    };
                    self.picture(name, None).await?;
                }
                self.update(|s, _, cx| s.flow_intent(FlowIntent::AllowOnce(s.flow_serial()), cx))?;
            }
            // A page as the person sees it is read only where they see it.
            let wanted = self.update(|s, _, _| match s.running.as_ref().map(|r| &r.view.now) {
                Some(Now::NeedsPage(id)) if s.place == Place::Canvas => Some(*id),
                _ => None,
            })?;
            if let Some(id) = wanted {
                self.picture("outside-3-open", None).await?;
                self.run_button(|_| RunIntent::Open(id))?;
                self.pause(500).await;
            }
            // It works in a workspace of its own. The person goes and looks.
            self.update(|s, w, cx| {
                if let Some(key) = s.store.state.runs.active.first().copied()
                    && s.workspace() != Some(key.workspace)
                {
                    s.switch_workspace(key.workspace, w, cx);
                }
            })?;
            let busy = self.update(|s, _, _| {
                s.connected.agent.live
                    && s.cards()
                        .iter()
                        .filter(|c| matches!(c.kind, CardKind::Page(_)))
                        .count()
                        > 2
            })?;
            if busy && !worked {
                worked = true;
                self.picture("outside-2-works", None).await?;
            }
            // The supervisor wants to be stopped now, as a person would do it.
            if !stopped && self.out.join("outside-stop").exists() {
                stopped = true;
                self.picture("outside-5-canvas", None).await?;
                self.run_button(RunIntent::Stop)?;
                ensure!(
                    self.wait("outside work stopped", |s| !s.connected.agent.live)
                        .await?
                );
                std::fs::write(self.out.join("outside-stopped"), "")?;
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
