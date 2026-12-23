//! Short, independent Windows journeys in the check's throwaway profile.
use super::*;
use crate::shell::page_notices::Response;

impl Walk<'_> {
    pub(super) async fn minimise_first(&mut self) -> Result<()> {
        let handle = self.eyes[0].handle;
        handle.update(self.cx, |_, w, _| w.minimize_window())?;
        let start = Instant::now();
        while !system::iconic(handle, self.cx)? {
            ensure!(start.elapsed() < Duration::from_secs(3), "not minimised");
            self.pause(25).await;
        }
        Ok(())
    }

    pub(super) async fn private_close(&mut self) -> Result<()> {
        let mark = std::env::var("ZEPHIUM_CHECK_MARK")?;
        ensure!(
            mark.len() == 29
                && mark.starts_with("quiet")
                && mark[5..].bytes().all(|b| b.is_ascii_hexdigit())
        );
        let start = Instant::now();
        self.at(0).key(key!("shift-n"))?;
        let n = self.arrive("private window").await?;
        let handle = self.eyes[n].handle;
        let opened = OPENED
            .with_borrow(|all| all.iter().find(|o| o.handle == handle).map(|o| o.opened_at))
            .context("missing private window")?;
        self.front(n).await?;
        println!(
            "SEEN private opened {} ms, ready {} ms",
            opened.duration_since(start).as_millis(),
            start.elapsed().as_millis()
        );
        ensure!(record(
            "private ready",
            self.at(n).update(|s, _, _| s.store.link.private)?
        ));
        let url = format!("{}{mark}", self.url);
        let page = self.at(n).enter(&url).await?;
        ensure!(
            self.at(n)
                .wait("private title", |s| title(s, page) == mark)
                .await?
        );
        self.at(n).click_page(page, &url, 60.).await?;
        let denied = format!("{mark} denied");
        ensure!(
            self.at(n)
                .wait("private refused notifications", |s| {
                    title(s, page) == denied && s.asking.is_empty() && !s.has_page_notices()
                })
                .await?
        );
        system::close(handle, self.cx)?;
        self.gone(n, "private closed").await?;
        ensure!(record(
            "private disk clean",
            self.told("disk").await?.trim() == "nothing"
        ));
        Ok(())
    }

    pub(super) async fn extension_limits(&mut self) -> Result<()> {
        self.at(0).update(|s, _, cx| s.show_extension(None, cx))?;
        ensure!(
            self.at(0)
                .wait("extensions open", |s| s.places.open
                    == Some(places::Panel::Extensions))
                .await?
        );
        self.at(0).picture("windows-extension-limits", None).await?;
        let visible = self.at(0).update(|_, w, _| {
            w.debug_a11y_tree_json().is_some_and(|tree| {
                [
                    "Extension limits on Windows",
                    "side panels",
                    "native messaging",
                    "new tab page",
                ]
                .iter()
                .all(|word| tree.contains(*word))
            })
        })?;
        ensure!(record("Windows limits visible", visible));
        Ok(())
    }

    pub(super) async fn notifications(&mut self, port: u16) -> Result<()> {
        let profile = self.at(0).update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(zephium_page_surface::check_fixture(profile, port));
        let url = format!("{}workflow", self.url);
        let page = self.at(0).enter(&url).await?;
        self.at(0).click_page(page, &url, 60.).await?;
        let question = |s: &Shell| {
            s.asking
                .iter()
                .find(|q| {
                    q.card == page && matches!(q.question, Question::Access(Access::Notifications))
                })
                .map(|q| q.id)
        };
        ensure!(
            self.at(0)
                .wait("notification question", |s| question(s).is_some())
                .await?
        );
        self.at(0)
            .picture("windows-notification-question", Some(page))
            .await?;
        let id = self
            .at(0)
            .update(|s, _, _| question(s))?
            .context("question gone")?;
        ensure!(self.at(0).press(id, 0).await?);
        ensure!(
            self.at(0)
                .wait("notification allowed", |s| title(s, page) == "Allowed")
                .await?
        );
        let other = format!("{}window", self.url);
        let second = self.at(0).enter(&other).await?;
        ensure!(second != page);
        self.minimise_first().await?;
        ensure!(self.told("notify").await? == "ready");
        ensure!(
            self.at(0)
                .within_seconds("activation returned to page", 20, |s| {
                    s.front_card() == Some(page)
                        && s.pages.borrow().presented(page)
                        && title(s, page) == "Clicked 1"
                        && !s.has_page_notices()
                })
                .await?
        );
        ensure!(system::foreground(self.eyes[0].handle, self.cx)?);
        for (number, response) in [
            (2, Response::Close),
            (3, Response::Silence),
            (4, Response::Close),
        ] {
            self.at(0).click_page(page, &url, 60.).await?;
            if number != 4 {
                let name = format!("Walk {number}");
                let serial = |s: &Shell| {
                    s.page_notices
                        .iter()
                        .find(|r| r.card == page && r.text.title == name)
                        .map(|r| r.serial)
                };
                ensure!(
                    self.at(0)
                        .wait("notice in window", |s| serial(s).is_some())
                        .await?
                );
                self.at(0).update(|s, w, cx| -> Result<()> {
                    s.respond_notice(serial(s).context("notice gone")?, response, w, cx);
                    Ok(())
                })??;
            }
            let closed = format!("Closed {number}");
            let label = match number {
                2 => "dismiss reached page",
                3 => "silenced notice closed",
                _ => "silence blocked next",
            };
            ensure!(
                self.at(0)
                    .wait(label, |s| title(s, page) == closed && !s.has_page_notices())
                    .await?
            );
        }
        Ok(())
    }
}
