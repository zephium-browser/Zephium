use super::*;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn watch(&mut self) -> Result<()> {
        self.fresh().await?;
        let url = format!("{}watch", self.url);
        let id = self.enter(&url).await?;
        ensure!(
            self.wait("first price", |s| s
                .page_state(id)
                .is_some_and(|p| p.title == "Camera · $949"))
                .await?
        );
        self.update(|s, w, cx| s.watch_card(id, "this is under $900", None, w, cx))?;
        self.picture("watch-sheet", None).await?;
        self.key("enter")?;
        ensure!(
            self.wait("watch saved", |s| s.connected.watch.rows.len() == 1)
                .await?
        );
        for amount in ["949", "849"] {
            if amount == "849" {
                ensure!(self.update(|s, _, _| s.pages.borrow().navigate(id, &url))?);
                ensure!(
                    self.wait("second price", |s| s
                        .page_state(id)
                        .is_some_and(|p| p.title == "Camera · $849"))
                        .await?
                );
            }
            let read = self.update(|s, _, _| {
                s.store.link.check_price(
                    s.page_state(id)
                        .map(|p| p.title.clone())
                        .unwrap_or_default(),
                )
            })?;
            ensure!(read.await.is_ok());
            self.update(|s, _, cx| s.load_watches(cx))?;
            if amount == "949" {
                ensure!(
                    self.wait("watch baseline", |s| s.findings().is_empty()
                        && s.connected
                            .watch
                            .rows
                            .first()
                            .and_then(|r| r.0.last_value())
                            .is_some_and(|v| v.value == "949 USD"))
                        .await?
                );
            }
        }
        ensure!(self.wait("watch changed", |s| {
            matches!(s.findings().as_slice(), [(_,f)] if f.before.as_deref()==Some("949 USD") && f.after=="849 USD")
        }).await?);
        self.update(|s, _, cx| s.show_panel(Some(places::Panel::Needs), cx))?;
        self.picture("watch-finding", None).await?;
        let at = self
            .update(|s, _, _| s.connected.watch.seen.get())?
            .context("missing Seen button")?;
        self.click(at).await?;
        ensure!(
            self.wait("watch seen", |s| {
                s.findings().is_empty()
                    && s.connected
                        .watch
                        .rows
                        .first()
                        .and_then(|(r, _)| r.plan.as_ref())
                        .is_some_and(|p| matches!(p.findings.as_slice(), [f] if f.seen))
            })
            .await?
        );
        Ok(())
    }
}
