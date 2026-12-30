//! Short, independent Windows journeys in the check's throwaway profile.
use super::*;
use crate::shell::page_notices::Response;
use crate::shell::tools::Tool;
use zephium_ui::tokens::size;

fn extensions_beside(s: &Shell) -> bool {
    s.tools.tool == Tool::Extensions
        && s.card_out()
        && s.places.open != Some(places::Panel::Extensions)
}

impl<H: Capture> Check<'_, H> {
    async fn side_width(&mut self, width: gpui::Pixels) -> Result<()> {
        let value = PreferenceValue::Number(f32::from(width) as u16);
        self.update(|s, _, cx| s.read_width(&value, cx))?;
        let start = Instant::now();
        while self.update(|s, _, _| s.tools.width() != width)? {
            ensure!(
                start.elapsed() < Duration::from_secs(3),
                "sidebar width did not settle"
            );
            self.pause(25).await;
        }
        Ok(())
    }

    async fn limits_picture(&mut self, name: &str) -> Result<bool> {
        self.update(|s, w, _| {
            s.extension_scroll().scroll_to_bottom();
            w.refresh();
        })?;
        self.picture(name, None).await?;
        self.update(|s, w, _| {
            extensions_beside(s)
                && w.debug_a11y_tree_json().is_some_and(|tree| {
                    a11y::list_ends_with(&tree, "Extensions", places::extensions::WINDOWS_LIMITS)
                })
        })
    }

    /// Keep all twelve controllers alive for shutdown, or let a hidden page
    /// run the script that sends the notice. This changes only the throwaway profile.
    pub(in crate::shell::check) async fn keep_fixture_awake(&mut self) -> Result<()> {
        ensure!(self.update(|s, _, _| s.store.link.temporary && !s.store.link.private)?);
        self.update(|s, _, _| {
            s.enqueue(Ask::Set(SettingChange::Set(
                Preference::Sleep,
                PreferenceValue::Switch(false),
            )));
        })?;
        ensure!(
            self.wait("fixture pages kept awake", |s| {
                s.store.state.settings.value.value(Preference::Sleep)
                    == PreferenceValue::Switch(false)
            })
            .await?
        );
        Ok(())
    }
}

impl Walk<'_> {
    pub(super) async fn find_keys(&mut self, page: CardId) -> Result<()> {
        let handle = self.eyes[0].handle;
        self.at(0).key("ctrl-f")?;
        self.pause(1500).await;
        ensure!(self.at(0).update(|s, w, cx| s.editing_find("", w, cx))?);
        for ch in "Where".chars() {
            system::find_letter(handle, self.cx, ch)?;
            self.pause(12).await;
        }
        ensure!(
            self.at(0)
                .wait("find by letter", |s| {
                    s.front.tools.query == "Where" && s.front.tools.matches == Some((1, Some(1)))
                })
                .await?
        );
        for key in ["enter", "shift-enter", "ctrl-g", "ctrl-shift-g"] {
            self.at(0).key(key)?;
            self.pause(35).await;
            ensure!(self
                .at(0)
                .update(|s, w, cx| s.editing_find("Where", w, cx))?);
        }
        system::find_letter(handle, self.cx, 'z')?;
        ensure!(
            self.at(0)
                .wait("find missing", |s| {
                    s.front.tools.query == "Wherez" && s.front.tools.matches == Some((0, None))
                })
                .await?
        );
        let before = self.at(0).update(|s, _, _| said(&title(s, page), "born"))?;
        let reload = self
            .at(0)
            .cx
            .update(|w, _| {
                w.debug_accessible_elements()
                    .find_map(|(role, name, bounds)| {
                        (role == gpui::Role::Button && name == Some("Reload"))
                            .then(|| bounds.center())
                    })
            })?
            .context("missing Reload")?;
        self.at(0).click(reload).await?;
        ensure!(
            self.at(0)
                .wait("reload with find open", |s| {
                    let born = said(&title(s, page), "born");
                    !born.is_empty() && born != before && s.pages.borrow().presented(page)
                })
                .await?
        );
        system::find_letter(handle, self.cx, 'x')?;
        self.pause(100).await;
        ensure!(self
            .at(0)
            .update(|s, w, cx| s.editing_find("Wherezx", w, cx))?);
        self.at(0).press_page(page, super::two::WORDS).await?;
        // The page reports its keyboard after the press, not with it.
        let mut entered = false;
        for _ in 0..40 {
            self.pause(50).await;
            entered = self.at(0).update(|s, w, cx| {
                let pages = s.pages.borrow();
                pages.has_keyboard(page, w, cx) && pages.native_keyboard(page)
            })?;
            if entered {
                break;
            }
        }
        ensure!(entered, "a press did not give the page the keyboard");
        self.at(0).key("escape")?;
        ensure!(
            self.at(0)
                .wait("find closed", |s| s.front.find.is_none())
                .await?
        );
        Ok(())
    }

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

    pub(super) async fn ready(&mut self, stay: bool) -> Result<()> {
        use crate::launcher;
        use zephium_host::own_keys::LAUNCHER;
        ensure!(self
            .cx
            .update(|cx| launcher::stands(LAUNCHER, cx) == launcher::Stands::Refused));
        if !stay {
            self.cx.update(|cx| launcher::take_away(LAUNCHER, cx));
            let start = Instant::now();
            while self.cx.update(|cx| launcher::saving(cx)) {
                ensure!(start.elapsed() < Duration::from_secs(5));
                self.pause(30).await;
            }
            ensure!(!self.cx.update(|cx| launcher::enabled(cx)));
            record("launcher disabled", true);
            return system::close(self.eyes[0].handle, self.cx);
        }
        let url = format!("{}window", self.url);
        let page = self.at(0).enter(&url).await?;
        ensure!(
            self.at(0)
                .wait("ready page", |s| title(s, page) == "Walking map")
                .await?
        );
        let before = self.frame(0)?;
        ensure!(self.told("resident-page").await? == "ok");
        system::close(self.eyes[0].handle, self.cx)?;
        self.gone(0, "last window gone").await?;
        ensure!(self.told("resident-open").await? == "ok");
        let next = self.arrive("resident reopened").await?;
        let after = self.frame(next)?;
        ensure!(record(
            "resident placement",
            before.iter().zip(after).all(|(a, b)| (a - b).abs() <= 2.)
        ));
        ensure!(
            self.at(next)
                .wait("resident address", |s| {
                    s.store
                        .state
                        .canvas
                        .front()
                        .is_some_and(|id| title(s, id) == "Coastal journal")
                })
                .await?
        );
        system::close(self.eyes[next].handle, self.cx)?;
        self.gone(next, "reopened window gone").await?;
        ensure!(self.told("resident-quit").await? == "ok");
        Ok(())
    }

    pub(super) async fn extension_limits(&mut self) -> Result<()> {
        let mut main = self.at(0);
        main.update(|s, _, cx| s.show_extension(None, cx))?;
        ensure!(main.wait("extensions open", extensions_beside).await?);
        let visible = main.limits_picture("windows-extension-limits").await?;
        let width = main.update(|s, _, _| s.tools.settled_width())?;
        let narrow = async {
            main.side_width(size::card_least()).await?;
            main.limits_picture("windows-extension-limits-narrow").await
        }
        .await;
        main.side_width(width).await?;
        ensure!(record("Windows limits visible", narrow? && visible));
        Ok(())
    }

    pub(super) async fn notifications(&mut self, port: u16) -> Result<()> {
        self.at(0).keep_fixture_awake().await?;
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
        // IsIconic can change before the window has processed deactivation.
        // Release the sender only once the system notice path is eligible.
        let start = Instant::now();
        while !self.at(0).update(|_, w, cx| {
            !w.is_visible() && crate::shell::page_notices::in_background(w, cx)
        })? {
            ensure!(start.elapsed() < Duration::from_secs(3), "still active");
            self.pause(25).await;
        }
        ensure!(self.told("notify").await? == "ready");
        // The delegate, native restore, page click and surface presentation
        // can settle in different orders. Require all four within one deadline.
        let handle = self.eyes[0].handle;
        let start = Instant::now();
        loop {
            let (front, presented, clicked, pending) = self.at(0).update(|s, _, _| {
                (
                    s.front_card() == Some(page),
                    s.pages.borrow().presented(page),
                    title(s, page) == "Clicked 1",
                    s.has_page_notices(),
                )
            })?;
            let foreground = system::foreground(handle, self.cx)?;
            let minimised = system::iconic(handle, self.cx)?;
            if front && presented && clicked && !pending && foreground && !minimised {
                record("activation returned to page", true);
                break;
            }
            if start.elapsed() >= Duration::from_secs(20) {
                println!(
                    "SEEN notice front={front} presented={presented} clicked={clicked} pending={pending} foreground={foreground} minimised={minimised}"
                );
                record("activation returned to page", false);
                anyhow::bail!("notice activation timed out");
            }
            self.pause(35).await;
        }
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
