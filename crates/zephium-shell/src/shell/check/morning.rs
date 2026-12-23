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
            self.wait("placed on the nine row", |s| task(s)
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
        self.by_hand().await?;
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
        self.bell_by_hand().await
    }

    /// A task whose hour comes stands under the bell until it is answered.
    async fn bell_by_hand(&mut self) -> Result<()> {
        use zephium_core::product::{PlannerEdit, TaskChange, TaskState};
        let find = |s: &Shell| {
            let mut tasks = s.store.state.attention.tasks.values();
            tasks
                .find(|(t, _)| t.title == "Proof the cover")
                .map(|(t, _)| (t.id, t.due_time.clone(), t.state))
        };
        let now = jiff::Zoned::now();
        let time = format!("{:02}:{:02}", now.hour(), now.minute());
        let to = time.clone();
        let id = self.update(|s, _, cx| {
            let (id, ..) = find(s)?;
            let soon = TaskChange::Time(Some(to));
            s.commit_plan(PlannerEdit::Change(vec![id], soon), cx);
            Some(id)
        })?;
        let id = id.context("the task is gone")?;
        ensure!(
            self.wait("its hour is now", |s| find(s)
                .is_some_and(|t| t.1.as_ref() == Some(&time)))
                .await?
        );
        self.update(|s, _, cx| s.ring(None, cx))?;
        ensure!(
            self.wait("the bell has it", |s| s.first_due() == Some(id))
                .await?
        );
        self.update(|s, _, cx| s.show_panel(Some(Panel::Needs), cx))?;
        self.pause(400).await;
        self.picture("bell", None).await?;
        ensure!(
            self.wait("nothing says it twice", |s| s.notices.quiet())
                .await?
        );
        self.update(|s, _, cx| {
            s.places.answer.set(None);
            cx.notify();
        })?;
        self.pause(300).await;
        let done = self
            .update(|s, _, _| s.places.answer.take())?
            .context("the answer is not on screen")?;
        self.click(done).await?;
        ensure!(
            self.wait("answered from the bell", |s| s.first_due() != Some(id)
                && find(s).is_none_or(|t| t.2 == TaskState::Done))
                .await?
        );
        self.key("escape")?;
        Ok(())
    }

    /// Where a minute of the day stands, in the middle of its column.
    fn hour_at(&mut self, m: u16) -> Result<gpui::Point<gpui::Pixels>> {
        let spot = self.update(|s, _, _| s.hour_spot(m))?;
        Ok(spot.context("the hours are not on screen")?.0)
    }

    /// Draws, moves and pulls times, and turns the focus, with the pointer.
    async fn by_hand(&mut self) -> Result<()> {
        let planned = |s: &Shell| {
            let tasks = s.store.state.attention.tasks.values();
            let mut tasks = tasks.filter(|(t, _)| t.title == "Dinner with Ada");
            tasks
                .next()
                .map(|(t, _)| (t.due_time.clone(), t.plan.duration))
        };
        let is = |time: &str, long: u32| (Some(time.to_owned()), Some(long));
        let below = |p: gpui::Point<gpui::Pixels>, by: f32| gpui::point(p.x, p.y + gpui::px(by));

        // At night noon is far below or near the lower edge, where pulling
        // scrolls on. From the top of the day it always comes up high.
        self.update(|s, _, cx| {
            s.bring_hour(0, cx);
            s.bring_hour(12 * 60, cx);
        })?;
        self.pause(200).await;
        let way = [
            self.hour_at(12 * 60 + 1)?,
            self.hour_at(12 * 60 + 40)?,
            self.hour_at(13 * 60 + 30)?,
        ];
        self.drag(&way).await?;
        for key in [
            "D", "i", "n", "n", "e", "r", " ", "w", "i", "t", "h", " ", "A", "d", "a",
        ] {
            self.type_key(key)?;
        }
        self.key("enter")?;
        ensure!(
            self.wait("drew a time by hand", |s| planned(s)
                == Some(is("12:00", 90)))
                .await?
        );

        self.pause(400).await;
        let from = self.hour_at(12 * 60 + 30)?;
        let way = [from, self.hour_at(13 * 60)?, self.hour_at(14 * 60 + 30)?];
        self.drag(&way).await?;
        ensure!(
            self.wait("moved it by hand", |s| planned(s) == Some(is("14:00", 90)))
                .await?
        );

        self.pause(400).await;
        let end = below(self.hour_at(15 * 60 + 30)?, -4.);
        let way = [end, self.hour_at(15 * 60 + 45)?, self.hour_at(16 * 60)?];
        self.drag(&way).await?;
        ensure!(
            self.wait("pulled its end by hand", |s| planned(s)
                == Some(is("14:00", 120)))
                .await?
        );

        self.pause(400).await;
        let start = below(self.hour_at(14 * 60)?, 4.);
        let way = [
            start,
            self.hour_at(14 * 60 + 15)?,
            self.hour_at(14 * 60 + 30)?,
        ];
        self.drag(&way).await?;
        ensure!(
            self.wait("pulled its start by hand", |s| planned(s)
                == Some(is("14:30", 90)))
                .await?
        );
        self.picture("calendar-by-hand", None).await?;

        // The circle: open it, and turn it from its top a quarter further.
        self.locate_again().await?;
        let line = self.located()?;
        self.click(line).await?;
        self.pause(700).await;
        self.locate_again().await?;
        let center = self.located()?;
        let around = |minutes: f32| {
            let (sin, cos) = (minutes / 60. * std::f32::consts::TAU).sin_cos();
            gpui::point(
                center.x + gpui::px(66. * sin),
                center.y - gpui::px(66. * cos),
            )
        };
        let way = [25., 35., 45., 55., 65., 75.].map(around);
        self.drag(&way).await?;
        ensure!(
            self.wait("turned the focus past the hour", |s| s.focus_length() == 75)
                .await?
        );
        self.picture("focus-by-hand", None).await?;
        self.click(line).await?;
        self.pause(700).await;
        Ok(())
    }

    async fn locate_again(&mut self) -> Result<()> {
        self.update(|s, _, cx| {
            s.places.control.set(None);
            cx.notify();
        })?;
        self.pause(300).await;
        Ok(())
    }
    fn located(&mut self) -> Result<gpui::Point<gpui::Pixels>> {
        self.update(|s, _, _| s.places.control.take())?
            .context("missing place control")
    }
    fn type_key(&mut self, key: &str) -> Result<()> {
        let key = gpui::Keystroke {
            key: if key == " " {
                "space".into()
            } else {
                key.to_lowercase()
            },
            key_char: Some(key.into()),
            ..Default::default()
        };
        self.cx.update(|w, cx| w.dispatch_keystroke(key, cx))?;
        Ok(())
    }
}
