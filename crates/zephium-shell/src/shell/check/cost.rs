//! What the app costs while nobody does anything. It only comes to rest here
//! and says so; `scripts/check_cost.py` weighs it from outside.
use super::*;

impl<H: Capture> Check<'_, H> {
    /// Nothing happens for so long, and then it waits to be weighed.
    async fn rests(&mut self, name: &str, seconds: u64) -> Result<()> {
        self.pause(seconds * 1000).await;
        println!("COST ends {name}");
        let seen = self.out.join(format!("cost-{name}"));
        for _ in 0..600 {
            if seen.exists() {
                return Ok(());
            }
            self.pause(50).await;
        }
        anyhow::bail!("nobody looked")
    }

    async fn goes(&mut self, to: WorkspaceId) -> Result<()> {
        self.update(|s, w, cx| s.switch_workspace(to, w, cx))?;
        ensure!(
            self.wait("workspace there", |s| s.workspace() == Some(to))
                .await?
        );
        self.pause(1500).await;
        Ok(())
    }

    /// Today, one workspace seen whole, nine more, and back to Today.
    async fn walks_through_life(&mut self) -> Result<()> {
        let rows = self.update(|s, _, _| {
            let rows = s.store.state.places.active.iter();
            rows.map(|row| (row.id, row.day.is_some()))
                .collect::<Vec<_>>()
        })?;
        let today = rows.iter().find(|(_, day)| *day).context("no day")?.0;
        self.goes(today).await?;
        let others = rows.iter().filter(|(_, day)| !day).map(|(id, _)| *id);
        for (n, id) in others.take(10).enumerate() {
            self.goes(id).await?;
            if n == 0 {
                self.update(|s, _, cx| s.show_all(cx))?;
                self.pause(1500).await;
            }
        }
        self.goes(today).await?;
        self.rests("walked", 24).await
    }

    pub(super) async fn cost(&mut self) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        match std::env::var("ZEPHIUM_CHECK_COST").as_deref() {
            Ok("start") => self.rests("start", 56).await,
            Ok("life") => self.walks_through_life().await,
            _ => anyhow::bail!("nothing to weigh"),
        }
    }
}
