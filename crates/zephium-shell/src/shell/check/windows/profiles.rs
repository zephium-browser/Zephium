//! A second profile beside the first: its sign-ins, its settings, its runs.
use super::*;
use crate::pages::runs::replay::Scripted;
use zephium_host::profiles::ProfileAsk;

const SIDE: &str = "sidebar.toggleCompact";

async fn locked(id: zephium_core::ids::ProfileId) -> Result<bool> {
    let token = std::env::var("ZEPHIUM_BUNDLE_CHECK")?;
    ensure!(token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
    let file =
        std::env::temp_dir().join(format!("zephium-check-{token}/product/.product-{id}.lock"));
    tokio::task::spawn_blocking(move || {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(file)?;
        match file.try_lock() {
            Ok(()) => Ok(false),
            Err(std::fs::TryLockError::WouldBlock) => Ok(true),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    })
    .await?
}

impl Walk<'_> {
    pub(super) async fn remove_profile(&mut self, window: usize) -> Result<()> {
        self.front(window).await?;
        let id = self
            .at(window)
            .update(|s, _, _| s.store.scope().0.profile)?;
        let url = format!("{}state", self.url);
        let page = self.at(window).enter(&url).await?;
        let pages = self.at(window).host()?;
        ensure!(
            pages.borrow().retains_page(page),
            "missing live page before closing"
        );
        let held = locked(id).await?;
        observed("named profile lock held", held, held);
        system::close(self.eyes[window].handle, self.cx)?;
        self.gone(window, "named profile closed").await?;
        let exists = pages.borrow().retains_page(page);
        observed("named page stopped", !exists, exists);
        drop(pages);
        let held = locked(id).await?;
        observed("named profile lock returned", !held, held);
        self.front(0).await?;
        // The registry only authorizes removal once the last window has drained.
        let receipt = self.at(0).update(|s, _, _| {
            s.store
                .link
                .ask(Ask::Profiles(ProfileAsk::Remove(id)))
                .settled
        })?;
        let outcome = tokio::time::timeout(Duration::from_secs(40), receipt).await??;
        use zephium_host::contract::Outcome;
        let status = match outcome {
            Outcome::Done(_) => "accepted",
            Outcome::Refused(_) => "refused",
            Outcome::Failed(_) => "failed",
        };
        observed("profile removal accepted", status == "accepted", status);
        self.at(0)
            .wait("named profile removed", |s| {
                let registry = &s.store.state.profiles.value;
                registry.cleanup_error.is_none()
                    && !registry.profiles.iter().any(|p| p.id == id)
                    && !registry.pending_removal.iter().any(|p| p.profile == id)
            })
            .await?;
        Ok(())
    }

    pub(super) async fn profiles(&mut self, port: u16) -> Result<()> {
        // With one profile there is nothing to change to: the person's menu
        // opens, where one is made.
        self.front(0).await?;
        self.at(0).key(key!("alt-n"))?;
        let menu = |s: &Shell| s.tools.person_asked > 0;
        self.at(0).wait("menu to add a profile", menu).await?;
        self.at(0).picture("32-profile-menu", None).await?;
        self.at(0)
            .update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        self.at(0).update(|s, _, _| {
            s.enqueue(Ask::Profiles(ProfileAsk::Create("Walks".into())));
        })?;
        let two = |s: &Shell| s.store.state.profiles.value.profiles.len() == 2;
        ensure!(self.at(0).wait("two profiles", two).await?);

        self.at(0).key(key!("alt-n"))?;
        let window = self.arrive("window of the other profile").await?;
        let mine = self.at(0).update(|s, _, _| s.store.scope().0.profile)?;
        let its = self
            .at(window)
            .update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(observed("another profile", mine != its, (mine, its)));
        let named = self.at(window).update(|_, w, _| w.window_title())?;
        observed("named after it", named.contains("Walks"), named.len());
        self.at(window).picture("32-other-profile", None).await?;

        // Use the identical origin through the same route in both profiles.
        self.configure_proxy(window).await?;
        let first = self.visits(window).await?;
        let again = self.visits(window).await?;
        observed(
            "own sign-ins",
            first == (1, None) && again == (2, Some(1)),
            (first, again),
        );
        self.at(window).back().await?;
        #[cfg(windows)]
        {
            // Exercise the menu action inside the foreground window's update.
            // A window count alone also passes when the action is lost.
            let source = self.eyes[window].handle;
            let target = self.eyes[0].handle;
            let before = OPENED.with_borrow(Vec::len);
            ensure!(system::foreground(source, self.cx)?);
            self.at(window).update(|_, w, cx| {
                crate::shell::places::people::open_profile(mine)(w, cx);
            })?;
            let start = Instant::now();
            while !system::foreground(target, self.cx)?
                || !target.update(self.cx, |_, w, _| w.is_window_active())?
            {
                ensure!(
                    start.elapsed() < Duration::from_secs(4),
                    "profile switch lost"
                );
                self.pause(35).await;
            }
            ensure!(record(
                "profile menu returns to original window",
                OPENED.with_borrow(Vec::len) == before
            ));
        }
        #[cfg(not(windows))]
        self.front(0).await?;
        let owner = self.visits(0).await?;
        observed("original sign-ins intact", owner == (4, Some(3)), owner);
        self.at(0).back().await?;

        // Looks and keys follow the window in front.
        self.set(0, Preference::Appearance, "light").await?;
        self.set(window, Preference::Appearance, "dark").await?;
        self.at(0).update(|s, _, _| {
            s.enqueue(Ask::Set(SettingChange::Bind {
                command: SIDE.into(),
                accelerator: Some(
                    if cfg!(windows) {
                        "Ctrl+Shift+7"
                    } else {
                        "Cmd+Shift+7"
                    }
                    .into(),
                ),
                replace: cfg!(windows).then_some("space.select.7"),
            }));
        })?;
        let bound = |s: &Shell| s.shortcut(SIDE).contains('7');
        self.at(0).wait("own key", bound).await?;
        let other = self.at(window).update(move |s, _, _| !bound(s))?;
        observed("the other keeps its own", other, !other);
        for (n, dark, moves) in [(0, false, true), (window, true, false), (0, false, true)] {
            let _covered = self.cover(if n == 0 { window } else { 0 }, n).await?;
            let look = self.at(n).update(|_, _, cx| cx.look().appearance)?;
            observed(
                &format!("look of the window in front {n}"),
                (look == Appearance::Dark) == dark,
                look == Appearance::Dark,
            );
            let before = self.at(n).update(|s, _, _| s.tools.kept.goal())?;
            self.at(n).key(key!("shift-7"))?;
            self.pause(200).await;
            let after = self.at(n).update(|s, _, _| s.tools.kept.goal())?;
            observed(
                &format!("keys of the window in front {n}"),
                (before != after) == moves,
                (before, after),
            );
            if before != after {
                self.at(n).key(key!("shift-7"))?;
            }
        }

        // Work that goes on in one is nobody's business in the other.
        self.at(0).fresh().await?;
        let script = Scripted::leaving(port).ok().context("local script")?;
        let words = "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?";
        self.at(0)
            .update(|s, _, _| s.connected.agent.script = Some(script.clone()))?;
        self.at(0).ask(words)?;
        let waits = |s: &Shell| s.flow.stop.is_some();
        ensure!(self.at(0).wait("run waits for the person", waits).await?);
        // The work gets its name from its answer, and there is none yet.
        ensure!(
            self.at(0)
                .update(|s, _, _| s.store.state.canvas.workspace.name.is_empty())?,
            "a workspace is named before there is an answer"
        );
        ensure!(
            self.at(0)
                .wait("the work stands in the sidebar", |s| {
                    let open = s.workspace();
                    s.workspace_names().any(|(w, _)| Some(w.id) == open)
                })
                .await?
        );
        ensure!(
            self.at(0).update(|s, w, cx| {
                let model = s.sidebar_model(w, cx);
                let mut rows = model.rows.iter();
                rows.any(|row| row.strong && row.name == s.workspace_name())
            })?,
            "workspace name disagrees with sidebar"
        );
        let quiet = self.at(window).update(|s, _, _| {
            s.flow.stop.is_none() && s.running.is_none() && s.store.state.attention.tasks.is_empty()
        })?;
        observed("own runs", quiet, !quiet);
        Ok(())
    }
}
