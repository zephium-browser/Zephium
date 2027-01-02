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
        // A presented controller and a completed navigation do not prove the
        // button has painted. Keep the URL check and send exactly one press.
        let mut main = self.at(0);
        main.before_press().await?;
        let start = Instant::now();
        let host = main.host()?;
        let send = loop {
            ensure!(
                start.elapsed() < Duration::from_secs(3),
                "notification paint"
            );
            if let Some(send) = host.borrow().press(page, Some(&url), 60.)? {
                break send;
            }
            main.pause(35).await;
        };
        main.in_front()?;
        let focused = main
            .update(|s, _, _| {
                let pages = s.pages.borrow();
                (s.page_state(page).is_some_and(|p| !p.loading) && pages.ready_for_input(page))
                    .then(|| pages.native_keyboard(page))
            })?
            .context("notification page no longer ready")?;
        send()?;
        println!("SEEN notification press painted=true focused_before={focused}");
        let question = |s: &Shell| {
            s.asking
                .iter()
                .find(|q| {
                    q.card == page && matches!(q.question, Question::Access(Access::Notifications))
                })
                .map(|q| q.id)
        };
        if !main
            .wait("notification question", |s| question(s).is_some())
            .await?
        {
            main.update(|s, _, _| {
                let title = title(s, page);
                // Only the fixture's fixed states may reach the check log.
                if let Some((stage @ ("Request" | "Denied" | "Default" | "Exception"), bits)) =
                    title.split_once(' ')
                    && let [focus, gesture, visible, loaded] = bits.as_bytes()
                    && bits.bytes().all(|b| matches!(b, b'0' | b'1'))
                {
                    println!(
                        "SEEN notification {stage} focus={} gesture={} visible={} loaded={}",
                        *focus == b'1',
                        *gesture == b'1',
                        *visible == b'1',
                        *loaded == b'1'
                    );
                } else {
                    println!(
                        "SEEN notification fixture initial={} granted={}",
                        title == "Coastal path",
                        title == "Allowed"
                    );
                }
            })?;
            anyhow::bail!("notification question missing");
        }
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

impl Walk<'_> {
    async fn pages_front(&mut self, field: bool) -> Result<()> {
        let handle = self.eyes[0].handle;
        handle.update(self.cx, |_, w, cx| {
            cx.activate(true);
            w.activate_window();
        })?;
        let start = Instant::now();
        let mut opened = false;
        while start.elapsed() < Duration::from_secs(4) {
            if system::foreground(handle, self.cx)?
                && handle.update(self.cx, |_, w, _| w.is_window_active())?
            {
                if !field {
                    return Ok(());
                }
                if !opened {
                    self.at(0).update(|s, w, cx| s.new_field(w, cx))?;
                    system::focus_shell(handle, self.cx)?;
                    opened = true;
                }
                if self.at(0).update(|s, w, cx| s.field.focused(w, cx))? {
                    return Ok(());
                }
            }
            self.pause(35).await;
        }
        self.told("pages-not-in-front").await?;
        anyhow::bail!("not in front")
    }

    pub(super) async fn hidden_pages(&mut self, port: u16) -> Result<()> {
        use crate::pages::runs::replay::hidden::{Case, Run};
        use gpui::Focusable as _;
        use zephium_page_surface::{check_reads, closed_reads};

        self.pages_front(false).await?;
        ensure!(self
            .at(0)
            .update(|s, _, _| s.store.link.temporary && !s.store.link.private)?);
        ensure!(self.told("pages-control").await? == "ok");
        let url = format!("{}window", self.url);
        let page = self.at(0).enter(&url).await?;
        ensure!(
            self.at(0)
                .wait("control presented", |s| {
                    title(s, page) == "Walking map" && s.pages.borrow().presented(page)
                })
                .await?
        );
        ensure!(self.told("pages-shown").await? == "ok");
        self.at(0).fresh().await?;
        ensure!(
            self.at(0)
                .wait("run host ready", |s| s.runs().is_some())
                .await?
        );
        self.pages_front(true).await?;
        let lost = Rc::new(Cell::new(false));
        let _focus = self.at(0).update(|s, w, cx| {
            let field = s.field.input.read(cx).focus_handle(cx);
            let lost = lost.clone();
            cx.on_blur(&field, w, move |_, _, _| lost.set(true))
        })?;
        for (case, name) in [
            (Case::Two, "pages-two"),
            (Case::Stop, "pages-stop"),
            (Case::Failed, "pages-failed"),
            (Case::Quit, "pages-quit"),
        ] {
            let runs = self
                .at(0)
                .update(|s, _, _| s.runs())?
                .context("missing runs")?;
            ensure!(!lost.get() && self.at(0).update(|s, w, cx| s.field.focused(w, cx))?);
            ensure!(self.told(name).await? == "ok");
            ensure!(!lost.get() && self.at(0).update(|s, w, cx| s.field.focused(w, cx))?);
            let expected = closed_reads() + if case == Case::Two { 2 } else { 1 };
            let mut run = Run::start(runs, case, |partition| check_reads(partition, port))
                .await
                .ok()
                .context("start read")?;
            if matches!(case, Case::Stop | Case::Quit) {
                ensure!(self.told("pages-loading").await? == "ok");
                ensure!(!run.ended().ok().context("early end")? && closed_reads() != expected);
                ensure!(!lost.get() && self.at(0).update(|s, w, cx| s.field.focused(w, cx))?);
                if case == Case::Quit {
                    record("native complete", true);
                    self.cx.update(crate::request_quit);
                    // Keep the receiver alive while shutdown stops the run.
                    let _ = tokio::time::timeout(Duration::from_secs(25), run.draining()).await;
                    return Ok(());
                }
                run.stop().ok().context("stop read")?;
            }
            let start = Instant::now();
            while !run.ended().ok().context("read outcome")? {
                ensure!(start.elapsed() < Duration::from_secs(40), "run timeout");
                self.pause(10).await;
            }
            let end = Instant::now();
            while closed_reads() != expected {
                ensure!(
                    end.elapsed() < Duration::from_secs(2),
                    "controller still open"
                );
                self.pause(5).await;
            }
            let elapsed = end.elapsed().as_micros();
            ensure!(self.told(&format!("pages-closed-{elapsed}")).await? == "ok");
            ensure!(!lost.get() && self.at(0).update(|s, w, cx| s.field.focused(w, cx))?);
        }
        anyhow::bail!("quit missed")
    }
}
