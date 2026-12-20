//! Exercise the same field, composer and calendar keys as a keyboard user.
use super::*;
use field::Pick;
use places::Panel;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn morning(&mut self) -> Result<()> {
        self.picture("morning-empty", None).await?;
        self.submit("/morning", |p| matches!(p, Pick::Morning))?;
        ensure!(self.update(|s, _, cx| s.field.text(cx) == "/morning ")?);
        self.key("escape")?;
        self.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
        self.pause(250).await;
        self.update(|s, w, cx| s.write_in_place("Proof the cover today", w, cx))?;
        self.key("enter")?;
        let task = |s: &Shell| {
            s.store
                .state
                .attention
                .tasks
                .values()
                .find(|(t, _)| t.title == "Proof the cover")
                .map(|(t, _)| t.clone())
        };
        ensure!(
            self.wait("captured a task for today", |s| task(s)
                .is_some_and(|t| t.due == Some(s.today())))
                .await?
        );
        self.key("escape")?;
        self.picture("morning", None).await?;
        self.submit("/calendar", |p| matches!(p, Pick::Calendar))?;
        ensure!(
            self.wait("calendar loaded the task", |s| s
                .calendar_agenda()
                .is_some_and(|a| a
                    .tasks
                    .iter()
                    .any(|t| t.title == "Proof the cover")))
                .await?
        );
        self.key("tab")?;
        self.key("down")?;
        ensure!(
            self.wait("placed on the nine o’clock row", |s| task(s)
                .is_some_and(|t| t.due_time.as_deref() == Some("09:00")))
                .await?
        );
        ensure!(
            self.wait("calendar refreshed its revision", |s| s
                .calendar_agenda()
                .is_some_and(|a| a.tasks.iter().any(|t| t.title
                    == "Proof the cover"
                    && t.time.as_deref() == Some("09:00"))))
                .await?
        );
        self.key("shift-down")?;
        ensure!(
            self.wait("extended the block", |s| task(s)
                .is_some_and(|t| t.plan.duration == Some(75)))
                .await?
        );
        self.picture("calendar-day", None).await?;
        self.key("w")?;
        self.pause(250).await;
        self.picture("calendar-week", None).await?;
        self.key("p")?;
        ensure!(
            self.wait("calendar saved on the canvas", |s| s
                .cards()
                .iter()
                .any(|c| matches!(c.kind, CardKind::Calendar)))
                .await?
        );
        self.key("escape")?;
        Ok(())
    }
}
