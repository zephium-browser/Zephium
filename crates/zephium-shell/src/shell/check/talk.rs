use super::*;
use crate::pages::runs::replay::Scripted;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn talk(&mut self, port: u16) -> Result<()> {
        self.fresh().await?;
        let script = Scripted::talk(port).ok().context("local page script")?;
        self.update(|s, w, cx| {
            s.connected.agent.script = Some(script.clone());
            s.start_agent("Open the A7C II body".into(), None, w, cx);
        })?;
        ensure!(
            self.wait("camera ready", |s| s.connected.agent.done)
                .await?
        );
        let id = self
            .update(|s, _, _| {
                s.connected
                    .agent
                    .document
                    .as_ref()?
                    .sources
                    .first()
                    .map(|p| p.card)
            })?
            .context("camera page")?;
        ensure!(self.open(id).await?);
        let before = script.calls();
        self.update(Shell::open_talk)?;
        ensure!(
            self.wait("local questions", |s| s
                .front
                .tools
                .about
                .as_ref()
                .is_some_and(|a| !a.questions.is_empty()))
                .await?
        );
        ensure!(script.calls() == before);
        self.picture("talk-open", Some(id)).await?;
        self.update(|s, w, cx| {
            if let Some(t) = &s.front.talk {
                t.input.update(cx, |i, cx| {
                    i.set_value("What resolution does it have?", w, cx)
                });
                s.ask_talk(w, cx);
            }
        })?;
        ensure!(
            self.wait("page answer", |s| s.connected.agent.done
                && s.talking_here()
                && s.place == Place::Open(id)
                && s.connected.agent.document.as_ref().is_some_and(|d| d
                    .sources
                    .iter()
                    .any(
                        |source| source.card == id && source.text.contains("33 MP")
                    )))
            .await?
        );
        self.picture("talk-answer", Some(id)).await?;
        self.update(Shell::toggle_talk)?;
        ensure!(
            self.wait("margin closed", |s| s.front.talk.is_none()
                && s.place == Place::Open(id))
                .await?
        );
        self.update(Shell::toggle_talk)?;
        ensure!(
            self.wait("page thread restored", |s| {
                s.front.talk.is_some()
                    && s.run_cards().values().any(|c| {
                        let CardKind::AgentSession(run) = c.kind else {
                            return false;
                        };
                        c.origin == Origin::Card(id)
                            && s.store.state.runs.entries.get(&run).is_some_and(|row| {
                                row.document.is_some()
                                    && row.words == "What resolution does it have?"
                            })
                    })
            })
            .await?
        );
        ensure!(script.calls() == before + 2);
        self.picture("talk-restored", Some(id)).await?;
        Ok(())
    }
}
