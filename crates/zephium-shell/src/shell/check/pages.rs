//! Exercise the same bindings as a person, against loopback documents.
use super::*;
use places::Panel;

impl<H: Capture> Check<'_, H> {
    pub(super) async fn page_keys(&mut self) -> Result<()> {
        let a = self.enter(&format!("{}long", self.url)).await?;
        let b = self.enter(&format!("{}workflow", self.url)).await?;
        self.key("ctrl-pageup")?;
        ensure!(
            self.wait("previous page", |s| s.open_page_id() == Some(a))
                .await?
        );
        ensure!(self.wait_open(a).await?);
        self.key("ctrl-pagedown")?;
        ensure!(
            self.wait("next page", |s| s.open_page_id() == Some(b))
                .await?
        );
        ensure!(self.wait_open(b).await?);
        let long = format!("{}long", self.url);
        self.key(key!("l"))?;
        ensure!(self.wait("edit address", |s| s.field.open).await?);
        self.update(|s, w, cx| s.type_in_field(&long, w, cx))?;
        self.key("enter")?;
        ensure!(
            self.wait("second document", |s| s
                .page_state(b)
                .is_some_and(|p| !p.loading && p.url == long && p.back))
                .await?
        );
        ensure!(self.wait_open(b).await?);
        let at = PagePosition {
            scroll: 900,
            zoom_percent: 125,
        };
        self.host()?.borrow().move_page(b, at)?;
        ensure!(self.reaches(b, at).await?);
        self.key(key!("w"))?;
        ensure!(
            self.wait("return after close", |s| s.front_card() == Some(a)
                && s.card(b).is_none())
                .await?
        );
        self.key(key!("t"))?;
        ensure!(
            self.wait("recently closed in field", |s| s.field.open
                && s.field
                    .rows
                    .iter()
                    .any(|r| matches!(r.pick,field::Pick::Reopen(id,_) if id==b)))
                .await?
        );
        self.picture("pages-closed", Some(a)).await?;
        self.key("escape")?;
        self.key(key!("shift-t"))?;
        ensure!(
            self.wait("reopened in place", |s| s.front_card() == Some(b)
                && s.store.state.canvas.outline.contains(&b))
                .await?
        );
        ensure!(self.wait_open(b).await?);
        ensure!(record(
            "reopened scroll and zoom",
            self.reaches(b, at).await?
        ));
        self.key(if cfg!(windows) { "alt-left" } else { "cmd-[" })?;
        ensure!(
            self.wait("reopened back", |s| s
                .page_state(b)
                .is_some_and(|p| !p.loading && p.url.ends_with("/workflow")))
                .await?
        );
        self.key(if cfg!(windows) { "alt-right" } else { "cmd-]" })?;
        ensure!(
            self.wait("reopened forward", |s| s
                .page_state(b)
                .is_some_and(|p| !p.loading && p.url == long))
                .await?
        );
        self.key("ctrl-tab")?;
        ensure!(
            self.wait("switcher opened", |s| s.switcher == Some(1))
                .await?
        );
        self.key("ctrl-left")?;
        ensure!(
            self.wait("switcher arrow", |s| s.switcher == Some(0))
                .await?
        );
        self.picture("pages-switcher", Some(b)).await?;
        self.key("ctrl-right")?;
        self.key("ctrl-enter")?;
        ensure!(
            self.wait("switcher return", |s| s.switcher.is_none()
                && s.front_card() == Some(a))
                .await?
        );
        ensure!(self.wait_open(a).await?);
        self.key("ctrl-tab")?;
        self.key("ctrl-w")?;
        ensure!(
            self.wait("switcher close", |s| s.card(b).is_none()
                && s.front_card() == Some(a))
                .await?
        );
        self.key("escape")?;
        self.key(key!("shift-t"))?;
        ensure!(
            self.wait("second reopen", |s| s.front_card() == Some(b))
                .await?
        );
        ensure!(self.wait_open(b).await?);
        let url = format!("{}results", self.url);
        self.key(key!("t"))?;
        ensure!(self.wait("background field", |s| s.field.open).await?);
        self.update(|s, w, cx| s.type_in_field(&url, w, cx))?;
        self.key("alt-enter")?;
        ensure!(
            self.wait("background open", |s| s.front_card() == Some(b)
                && s.cards()
                    .iter()
                    .any(|c| s.store.address(c.id) == Some(url.as_str())))
                .await?
        );
        for (stroke, panel, label) in [
            (key!("shift-e"), Panel::Notes, "notes key"),
            (key!("shift-k"), Panel::Tasks, "tasks key"),
            (
                if cfg!(windows) {
                    "ctrl-shift-f"
                } else {
                    "cmd-shift-u"
                },
                Panel::Time,
                "time key",
            ),
        ] {
            self.key(stroke)?;
            ensure!(self.wait(label, |s| s.places.open == Some(panel)).await?);
            self.key("escape")?;
        }
        self.key(key!("e"))?;
        ensure!(
            self.wait("ask key", |s| s.field.open && s.field.agent == Some(true))
                .await?
        );
        self.key("escape")?;
        let before = self.shell.read_with(self.cx, |s, _| s.cards().len())?;
        self.key(key!("shift-d"))?;
        ensure!(
            self.wait("blank note key", |s| s.cards().len() == before + 1
                && s.recent.first().is_some_and(|id| s
                    .card(*id)
                    .is_some_and(|c| matches!(c.kind, CardKind::Note(_)))))
                .await?
        );
        ensure!(self.open(a).await?);
        let c = self.enter(&format!("{}link", self.url)).await?;
        ensure!(
            self.wait("picture of a visited page", |s| s
                .board
                .borrow()
                .media
                .picture(c)
                .is_some())
                .await?
        );
        let d = self.enter(&format!("{}window", self.url)).await?;
        self.key("ctrl-tab")?;
        ensure!(
            self.wait("three page previews", |s| {
                s.switcher.is_some()
                    && [a, c, d]
                        .iter()
                        .all(|id| s.board.borrow().media.picture(*id).is_some())
            })
            .await?
        );
        self.picture("pages-recent", Some(d)).await?;
        self.key("escape")?;
        ensure!(
            self.wait("switcher dismissed", |s| s.switcher.is_none())
                .await?
        );
        for (id, x, y) in [(a, 0.96, 0.5), (c, 0.25, 0.94), (b, 0.75, 0.94)] {
            ensure!(self.update(|s, w, cx| {
                let well = s.well();
                let at = well.origin + gpui::point(well.size.width * x, well.size.height * y);
                s.drop_pane(id, at, w, cx)
            })?);
        }
        ensure!(
            self.wait("four live pages", |s| s.tiled()
                && [a, b, c, d]
                    .iter()
                    .all(|id| s.pages.borrow().presented(*id)))
                .await?
        );
        self.picture("pages-four", Some(d)).await?;
        Ok(())
    }
}
