//! A second profile beside the first: its sign-ins, its settings, its runs.
use super::*;
use crate::pages::runs::replay::Scripted;
use field::Pick;
use zephium_host::profiles::ProfileAsk;

const SIDE: &str = "sidebar.toggleCompact";

impl Walk<'_> {
    pub(super) async fn profiles(&mut self, port: u16) -> Result<()> {
        // With one profile there is nothing to change to: the person's menu
        // opens, where one is made.
        self.front(0).await?;
        self.at(0).key("cmd-alt-n")?;
        let menu = |s: &Shell| s.side.person_asked > 0;
        self.at(0).wait("menu to add a profile", menu).await?;
        self.at(0).picture("32-profile-menu", None).await?;
        self.at(0)
            .update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        self.at(0).update(|s, _, _| {
            s.enqueue(Ask::Profiles(ProfileAsk::Create("Walks".into())));
        })?;
        let two = |s: &Shell| s.store.state.profiles.value.profiles.len() == 2;
        ensure!(self.at(0).wait("two profiles", two).await?);

        self.at(0).key("cmd-alt-n")?;
        let window = self.arrive("window of the other profile").await?;
        let mine = self.at(0).update(|s, _, _| s.store.scope().0.profile)?;
        let its = self
            .at(window)
            .update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(record("another profile", mine != its));
        let named = self.at(window).update(|_, w, _| w.window_title())?;
        record("named after it", named.contains("Walks"));
        self.at(window).picture("32-other-profile", None).await?;

        // It has its own proxy setting too: the system's.
        let proxies = std::env::var("ZEPHIUM_CHECK_PROXIES")?;
        let proxy = proxies.split(',').next().context("no proxy")?.to_owned();
        self.set(window, Preference::ProxyAddress, &proxy).await?;
        self.set(window, Preference::Proxy, "http").await?;
        let visits = self.visits(window).await?;
        record("own sign-ins", visits == "1");
        self.at(window).back().await?;

        // Looks and keys follow the window in front.
        self.set(0, Preference::Appearance, "light").await?;
        self.set(window, Preference::Appearance, "dark").await?;
        self.at(0).update(|s, _, _| {
            s.enqueue(Ask::Set(SettingChange::Bind {
                command: SIDE.into(),
                accelerator: Some("Cmd+Shift+7".into()),
                replace: true,
            }));
        })?;
        let bound = |s: &Shell| s.shortcut(SIDE).contains('7');
        self.at(0).wait("own key", bound).await?;
        let other = self.at(window).update(move |s, _, _| !bound(s))?;
        record("the other keeps its own", other);
        for (n, dark, moves) in [(0, false, true), (window, true, false), (0, false, true)] {
            self.front(n).await?;
            self.pause(400).await;
            let look = self.at(n).update(|_, _, cx| cx.look().appearance)?;
            record(
                &format!("look of the window in front {n}"),
                (look == Appearance::Dark) == dark,
            );
            let before = self.at(n).update(|s, _, _| s.sidebar.target())?;
            self.at(n).key("cmd-shift-7")?;
            self.pause(200).await;
            let after = self.at(n).update(|s, _, _| s.sidebar.target())?;
            record(
                &format!("keys of the window in front {n}"),
                (before != after) == moves,
            );
            if before != after {
                self.at(n).key("cmd-shift-7")?;
            }
        }

        // Work that goes on in one is nobody's business in the other.
        self.at(0).fresh().await?;
        let script = Scripted::local(port).ok().context("local script")?;
        let words = "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?";
        self.at(0)
            .update(|s, _, _| s.connected.agent.script = Some(script.clone()))?;
        self.at(0).submit(words, |p| matches!(p, Pick::Agent(_)))?;
        let waits = |s: &Shell| s.flow.stop.is_some();
        ensure!(self.at(0).wait("run waits for the person", waits).await?);
        let quiet = self.at(window).update(|s, _, _| {
            s.flow.stop.is_none() && s.running.is_none() && s.store.state.attention.tasks.is_empty()
        })?;
        record("own runs", quiet);
        Ok(())
    }
}
