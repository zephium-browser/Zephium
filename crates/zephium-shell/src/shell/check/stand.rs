//! The window as the screen shows it, held still state by state for a camera
//! outside: the window's material isn't in what it can read back itself.
use super::*;
use crate::shell::tools::Tool;
use gpui::point;
use zephium_ui::tokens::size;

pub(super) fn set_appearance(appearance: Appearance, cx: &mut gpui::App) {
    #[cfg(windows)]
    {
        let look = match appearance {
            Appearance::Light => gpui::WindowAppearance::Light,
            Appearance::Dark => gpui::WindowAppearance::Dark,
        };
        crate::system::choose_appearance(Some(look), cx);
    }
    #[cfg(not(windows))]
    zephium_ui::theme::install(appearance, cx);
}

impl<H: Capture> Check<'_, H> {
    /// Says what stands there, and waits until its picture is taken.
    pub(super) async fn stand_for(&mut self, name: &str) -> Result<()> {
        let Some(told) = std::env::var_os("ZEPHIUM_CHECK_CAMERA") else {
            return Ok(());
        };
        // Only some of the states, where not all are asked for.
        if let Ok(only) = std::env::var("ZEPHIUM_CHECK_STATES")
            && !only.split(' ').any(|state| name.ends_with(state))
        {
            return Ok(());
        }
        self.pause(900).await;
        std::fs::write(&told, name)?;
        for _ in 0..600 {
            self.pause(50).await;
            if std::fs::read_to_string(&told)? != name {
                return Ok(());
            }
        }
        println!("SEEN nobody took {name}");
        Ok(())
    }

    async fn see_it_read(&mut self) -> Result<()> {
        let start = Instant::now();
        let read = |s: &Shell| s.front.tools.about.is_some();
        self.within_seconds("page read", 9, read).await?;
        let about = self.shell.read_with(self.cx, |s, _| {
            let about = s.front.tools.about.as_ref();
            about.map(|a| (a.failure, a.readable))
        })?;
        let ms = start.elapsed().as_millis();
        println!("SEEN page read after {ms} ms, {about:?}");
        Ok(())
    }

    pub(super) fn wear(&mut self, appearance: Appearance) -> Result<()> {
        // The window hears of it as of any other change, its material too.
        self.update(|_, _, cx| set_appearance(appearance, cx))
    }

    pub(super) async fn stand(&mut self) -> Result<()> {
        let pages = std::env::var("ZEPHIUM_CHECK_PAGES").unwrap_or_else(|_| self.url.clone());
        let mut page = None;
        for url in pages.split_whitespace() {
            page = Some(self.enter(url).await?);
            self.pause(2500).await;
        }
        let page = page.context("no page")?;
        let other = self.shell.read_with(self.cx, |s, _| {
            s.cards().iter().map(|c| c.id).find(|id| *id != page)
        })?;
        let whole = self.cx.update(|w, _| w.viewport_size())?;
        let away = point(whole.width * 0.6, whole.height * 0.6);
        for (theme, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            self.wear(look)?;
            let name = |state: &str| format!("{theme}-{state}");
            self.update(|s, _, cx| {
                s.turn_card_to(Tool::Home, cx);
                s.keep_card(true, cx);
            })?;
            self.stand_for(&name("kept")).await?;
            self.stand_for(&name("load-kept")).await?;
            self.stand_for(&name("film-hides")).await?;
            self.update(|s, _, cx| s.keep_card(false, cx))?;
            self.stand_for(&name("hidden")).await?;
            self.stand_for(&name("load-hidden")).await?;
            self.stand_for(&name("film-comes")).await?;
            self.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
            self.stand_for(&name("over")).await?;
            self.stand_for(&name("film-goes")).await?;
            self.update(|s, _, cx| s.go_in(cx))?;
            self.pause(600).await;
            self.stand_for(&name("film-turns")).await?;
            for (come, ms) in [(true, 120), (false, 90), (true, 160), (false, 0)] {
                self.update(|s, _, cx| {
                    if come {
                        s.turn_card_to(Tool::Home, cx);
                    } else {
                        s.go_in(cx);
                    }
                })?;
                self.pause(ms).await;
            }
            self.update(|s, w, cx| {
                s.keep_card(true, cx);
                s.toggle_talk(w, cx);
            })?;
            if theme == "dark" {
                // A page nobody looks at isn't read, so this one still waits.
                self.stand_for(&name("agent-reads")).await?;
                self.host()?.borrow_mut().hold_active();
                self.see_it_read().await?;
                self.update(|s, w, cx| s.command(Command::Reload, w, cx))?;
                self.pause(3000).await;
            }
            self.see_it_read().await?;
            self.stand_for(&name("agent")).await?;
            self.update(|s, w, cx| {
                s.toggle_talk(w, cx);
                s.new_field(w, cx);
            })?;
            self.stand_for(&name("field")).await?;
            for key in ["l", "i", "s"] {
                self.key(key)?;
            }
            self.stand_for(&name("found")).await?;
            // Unsent words stay in the field, also for the other look.
            for _ in 0..3 {
                self.key("backspace")?;
            }
            self.key("escape")?;
            self.key("escape")?;
            for (tool, state) in [
                (Tool::Tasks, "tasks"),
                (Tool::Notes, "notes"),
                (Tool::Time, "time"),
                (Tool::Extensions, "extensions"),
            ] {
                self.update(|s, _, cx| s.turn_card_to(tool, cx))?;
                self.stand_for(&name(state)).await?;
            }
            self.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
            let foot = whole.height - size::rim() - size::tool() / 2.;
            for (at, state) in [
                (self.tool_at(4.)?, "more"),
                (point(size::tools() / 2., foot), "person"),
            ] {
                self.point_at(at)?;
                self.click(at).await?;
                self.stand_for(&name(state)).await?;
                self.key("escape")?;
                self.point_at(away)?;
            }
            if let Some(other) = other {
                self.update(|s, w, cx| s.open_both(page, other, w, cx))?;
                self.pause(700).await;
                self.stand_for(&name("split")).await?;
                self.stand_for(&name("film-split-hides")).await?;
                self.update(|s, _, cx| s.keep_card(false, cx))?;
                self.stand_for(&name("film-split-keeps")).await?;
                self.update(|s, _, cx| s.keep_card(true, cx))?;
                self.pause(500).await;
                self.update(|s, w, cx| s.end_beside(w, cx))?;
                self.pause(700).await;
            }
            let screen = self
                .cx
                .update(|w, cx| w.display(cx).map(|d| d.bounds().size))?;
            if let Some(screen) = screen {
                self.update(|_, w, _| w.resize(gpui::size(screen.width, whole.height)))?;
                self.pause(900).await;
                self.stand_for(&name("wide")).await?;
            }
            let small = gpui::size(whole.width * 0.55, whole.height * 0.64);
            self.update(|_, w, _| w.resize(small))?;
            self.pause(900).await;
            self.stand_for(&name("small")).await?;
            self.update(|s, _, cx| s.turn_card_to(Tool::Home, cx))?;
            self.stand_for(&name("small-over")).await?;
            self.update(|s, w, cx| {
                s.go_in(cx);
                s.toggle_talk(w, cx);
            })?;
            self.stand_for(&name("small-agent")).await?;
            self.update(|s, w, cx| s.toggle_talk(w, cx))?;
            self.update(|_, w, _| w.resize(whole))?;
            self.pause(900).await;
            self.update(|s, w, cx| s.go_back(w, cx))?;
            self.pause(700).await;
            self.stand_for(&name("canvas")).await?;
            self.update(|s, w, cx| s.open_card(page, w, cx))?;
            self.pause(700).await;
        }
        Ok(())
    }
}
