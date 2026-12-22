//! The window as the screen shows it, held still state by state for a camera
//! outside: the window's material isn't in what it can read back itself.
use super::*;
use crate::shell::tools::Tool;

impl<H: Capture> Check<'_, H> {
    /// Says what stands there, and waits until its picture is taken.
    async fn stand_for(&mut self, name: &str) -> Result<()> {
        let Some(told) = std::env::var_os("ZEPHIUM_CHECK_CAMERA") else {
            return Ok(());
        };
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

    fn wear(&mut self, appearance: Appearance) -> Result<()> {
        self.update(|s, w, cx| {
            zephium_ui::theme::install(appearance, cx);
            s.set_look(cx.look(), cx);
            w.refresh();
        })
    }

    pub(super) async fn stand(&mut self) -> Result<()> {
        let pages = std::env::var("ZEPHIUM_CHECK_PAGES").unwrap_or_else(|_| self.url.clone());
        let mut page = None;
        for url in pages.split_whitespace() {
            page = Some(self.enter(url).await?);
            self.pause(2500).await;
        }
        let page = page.context("no page")?;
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
            self.stand_for(&name("agent")).await?;
            self.update(|s, w, cx| {
                s.toggle_talk(w, cx);
                s.new_field(w, cx);
            })?;
            self.stand_for(&name("field")).await?;
            self.key("escape")?;
            self.key("escape")?;
            for (tool, state) in [
                (Tool::Bell, "bell"),
                (Tool::Tasks, "tasks"),
                (Tool::Notes, "notes"),
                (Tool::Time, "time"),
            ] {
                self.update(|s, _, cx| s.turn_card_to(tool, cx))?;
                self.stand_for(&name(state)).await?;
            }
            self.update(|s, w, cx| {
                s.turn_card_to(Tool::Home, cx);
                s.go_back(w, cx);
            })?;
            self.pause(700).await;
            self.stand_for(&name("canvas")).await?;
            self.update(|s, w, cx| s.open_card(page, w, cx))?;
            self.pause(700).await;
        }
        Ok(())
    }
}
