//! More windows: a profile made and removed again, and a private window.
use super::*;
use gpui::AsyncApp;

/// The windows that are open now.
fn there(cx: &AsyncApp) -> Vec<Opened> {
    let open = cx.update(|cx| cx.windows());
    WINDOWS.with_borrow(|all| {
        let all = all.iter().filter(|(window, _)| open.contains(window));
        all.cloned().collect()
    })
}

impl<H: Capture> Check<'_, H> {
    /// How many windows there are.
    pub(super) fn windows(&self) -> usize {
        there(self.cx).len()
    }

    /// The window that comes after the `before` there were.
    pub(super) async fn arrives(&self, label: &str, before: usize) -> Result<Opened> {
        let start = Instant::now();
        loop {
            let now = there(self.cx);
            let ready = now.get(before).is_some_and(|(_, shell)| {
                let shown = shell.read_with(self.cx, |s, _| s.everyday.view.is_some());
                shown.unwrap_or(false)
            });
            if ready {
                record(label, true);
                return now.into_iter().nth(before).context("window closed");
            }
            if start.elapsed() > Duration::from_secs(15) {
                record(label, false);
                anyhow::bail!("no window came");
            }
            self.pause(50).await;
        }
    }

    /// The same check, acting in another window.
    pub(super) async fn within<'a>(
        &self,
        opened: &Opened,
        cx: &'a mut AsyncWindowContext,
    ) -> Result<Check<'a, Surfaces>> {
        let host = opened.1.read_with(cx, |s, _| s.capture_host())?;
        let held = host.upgrade().context("missing host")?;
        held.borrow_mut().hold_active();
        Ok(Check {
            cx,
            shell: opened.1.clone(),
            host,
            out: self.out.clone(),
            url: self.url.clone(),
        })
    }

    pub(super) async fn profiles(&mut self) -> Result<()> {
        // Made by name, with a face, and opened in its own window.
        self.update(|s, w, cx| s.new_profile(w, cx))?;
        self.pause(200).await;
        self.update(|s, w, cx| s.name_profile("Studio Norte", w, cx))?;
        self.picture("30-new-profile", None).await?;
        #[cfg(feature = "measure")]
        memory::sample("opening_named", there(self.cx).len());
        self.key("enter")?;
        self.wait("profile made", |s| {
            let view = s.everyday.view.as_ref();
            view.is_some_and(|v| v.profiles.value.profiles.len() == 2)
        })
        .await?;
        let studio = self.arrives("profile window", 1).await?;
        let mut cx = studio.0.update(self.cx, |_, w, cx| w.to_async(cx))?;
        let mut other = self.within(&studio, &mut cx).await?;
        let (name, mine) = other.update(|s, _, _| (s.whose().0, s.store.scope().0.profile))?;
        let here = self.update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(record(
            "profile of its own",
            name == "Studio Norte" && mine != here
        ));
        #[cfg(feature = "measure")]
        memory::sample("named_window", there(self.cx).len());
        other.enter(&self.url).await?;
        #[cfg(feature = "measure")]
        memory::sample("named_page", there(self.cx).len());
        other.picture("31-profile-window", None).await?;
        other.back().await?;

        // Choosing it again goes to that window rather than opening one.
        self.update(move |_, _, cx| {
            cx.dispatch_action(&crate::shell::actions::OpenProfile(mine));
        })?;
        self.pause(900).await;
        ensure!(record("one window for it", there(self.cx).len() == 2));

        // A private window of that profile.
        #[cfg(feature = "measure")]
        memory::sample("opening_private", there(self.cx).len());
        other.update(|_, w, cx| w.dispatch_action(Box::new(actions::PrivateWindow), cx))?;
        let private = self.arrives("private window", 2).await?;
        let mut cx = private.0.update(self.cx, |_, w, cx| w.to_async(cx))?;
        let mut private = self.within(&private, &mut cx).await?;
        ensure!(record(
            "window is private",
            private.update(|s, _, _| s.store.link.private)?
        ));
        private.picture("32-private", None).await?;
        #[cfg(feature = "measure")]
        memory::sample("private_window", there(self.cx).len());
        private.enter(&format!("{}long", self.url)).await?;
        #[cfg(feature = "measure")]
        memory::sample("private_page", there(self.cx).len());
        private.picture("33-private-page", None).await?;
        private.back().await?;
        if zephium_host::passwords::FORMS && private.private_sign_in().await.is_err() {
            private.sign_in_seen()?;
            record("private sign in", false);
        }

        // Removing the profile closes both, and it is gone.
        self.update(|s, w, cx| {
            s.show_settings(places::SettingsGroup::Account, cx);
            s.ask_about_profile(1, true, w, cx);
        })?;
        self.picture("34-remove-profile", None).await?;
        #[cfg(feature = "measure")]
        memory::sample("removing", there(self.cx).len());
        self.update(|s, w, cx| s.remove_profile(w, cx))?;
        let start = Instant::now();
        while there(self.cx).len() > 1 && start.elapsed() < Duration::from_secs(20) {
            self.pause(50).await;
        }
        record("its windows closed", there(self.cx).len() == 1);
        #[cfg(feature = "measure")]
        memory::sample("windows_closed", there(self.cx).len());
        self.within_seconds("profile removed", 30, |s| {
            let view = s.everyday.view.as_ref();
            view.is_some_and(|v| v.profiles.value.profiles.len() == 1)
        })
        .await?;
        self.picture("35-removed", None).await?;
        self.update(|s, _, cx| s.show_panel(None, cx))?;
        Ok(())
    }
}
