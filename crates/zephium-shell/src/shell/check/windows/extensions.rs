//! Real store extensions in the real window, from packages already on disk:
//! each alone, then several at once with more pages, windows and a profile.
use super::*;
use zephium_core::{extensions::ExtensionRuntimeInstance, ids::ItemId};
use zephium_host::{
    extensions::{Extension, ExtensionAsk},
    profiles::ProfileAsk,
};

const DARK_READER: &str = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
const ONE_TAB: &str = "chphlpgkkbolifaimnlloiipkdnihall";
const VAULT: &str = "nngceckbapebfimnlniiiahkandclblb";

fn installed(s: &Shell, id: &str) -> Option<(zephium_core::ids::ExtensionInstallId, bool)> {
    let view = s.store.link.latest().extensions.value.clone();
    let mut all = view.installed.iter();
    all.find(|e| e.id == id).map(|e| (e.install, e.running))
}

fn why(s: &Shell, id: &str) -> Option<String> {
    let latest = s.store.link.latest();
    let failed = |e: &Extension| (e.id == id).then(|| e.failure.clone()).flatten();
    latest
        .extensions
        .value
        .installed
        .iter()
        .find_map(failed)
        .or_else(|| latest.extensions.error.map(str::to_owned))
}

impl Walk<'_> {
    pub(super) async fn extensions(&mut self) -> Result<()> {
        let from = PathBuf::from(
            std::env::var_os("ZEPHIUM_CHECK_EXTENSIONS").context("missing packages")?,
        );
        let mut packages: Vec<_> = std::fs::read_dir(&from)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "crx"))
            .filter(|p| p.metadata().is_ok_and(|m| m.len() > 0))
            .collect();
        packages.sort();
        self.at(0).host()?.borrow_mut().hold_active();
        self.at(0).fresh().await?;
        let url = format!("{}state", self.url);
        let mut page = self.at(0).enter(&url).await?;
        ensure!(self.at(0).wait_open(page).await?);
        let mut good = 0;
        for path in &packages {
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            match self.alone(path, &id).await {
                Ok(()) => good += 1,
                Err(why) => println!("SEEN ext {id} stopped: {why:#}"),
            }
            self.at(0)
                .update(|s, w, cx| s.command(Command::Escape, w, cx))?;
            // A tab manager puts the page away; the next one needs it back.
            if self.at(0).update(|s, _, _| s.card(page).is_none())? {
                page = self.at(0).enter(&url).await?;
                self.at(0).wait_open(page).await?;
            } else if self.at(0).update(|s, _, _| s.open_page_id())? != Some(page) {
                self.at(0).open(page).await?;
            }
        }
        observed(
            "each extension alone",
            good == packages.len(),
            (good, packages.len()),
        );
        let several = self.several(&from, page).await;
        scene("several extensions", several);
        let store = self.store().await;
        scene("from the store", store);
        println!("PASS journey complete");
        println!("QUITTING");
        self.cx.update(crate::request_quit);
        Ok(())
    }

    async fn add(&mut self, window: usize, path: &std::path::Path, id: &str) -> Result<u128> {
        let start = Instant::now();
        let mut here = self.at(window);
        here.update(|s, _, cx| s.extend(ExtensionAsk::ReviewFile(path.to_owned()), cx))?;
        let review = |s: &Shell| {
            let view = s.store.link.latest().extensions.value.clone();
            view.review
                .as_ref()
                .filter(|r| r.id == id)
                .map(|r| (r.ticket, r.warnings.clone(), r.limitations.len()))
        };
        let (ticket, warnings, less) = loop {
            if let Some(found) = here.update(|s, _, _| review(s))? {
                break found;
            }
            if let Some(why) = here.update(|s, _, _| why(s, id))? {
                anyhow::bail!("review: {why}");
            }
            ensure!(start.elapsed() < Duration::from_secs(30), "no review");
            here.pause(20).await;
        };
        println!(
            "SEEN ext {id} asks {warnings:?}, {less} limits, read in {} ms",
            start.elapsed().as_millis()
        );
        here.update(|s, _, cx| s.extend(ExtensionAsk::Confirm(ticket), cx))?;
        loop {
            if here
                .update(|s, _, _| installed(s, id))?
                .is_some_and(|e| e.1)
            {
                return Ok(start.elapsed().as_millis());
            }
            if let Some(why) = here.update(|s, _, _| why(s, id))? {
                anyhow::bail!("start: {why}");
            }
            ensure!(start.elapsed() < Duration::from_secs(60), "never started");
            here.pause(20).await;
        }
    }

    async fn alone(&mut self, path: &std::path::Path, id: &str) -> Result<()> {
        let started = self.add(0, path, id).await?;
        self.pause(1500).await;
        // A page of its own that greets the person covers the button.
        let greets = self.at(0).update(|s, w, cx| {
            let greets = s.guest.is_some();
            if greets {
                s.command(Command::Escape, w, cx)
            }
            greets
        })?;
        self.pause(300).await;
        println!("SEEN ext {id} greets {greets}");
        let popup = self.popup(0, id, id).await;
        println!("SEEN ext {id} started {started} ms, popup {popup:?}");
        let install = self
            .at(0)
            .update(|s, _, _| installed(s, id))?
            .context("it went away")?
            .0;
        self.at(0)
            .update(|s, _, cx| s.extend(ExtensionAsk::Uninstall(install), cx))?;
        let start = Instant::now();
        while self.at(0).update(|s, _, _| installed(s, id))?.is_some() {
            ensure!(start.elapsed() < Duration::from_secs(10), "not removed");
            self.pause(35).await;
        }
        popup.map(drop)
    }

    /// Presses the extension's button as a person does and looks at what the
    /// system then shows. A button without a popup answers with nothing.
    async fn popup(&mut self, window: usize, id: &str, name: &str) -> Result<Option<(u32, u32)>> {
        let install = self
            .at(window)
            .update(|s, _, _| installed(s, id))?
            .context("not installed")?
            .0;
        self.at(window).update(|s, _, cx| {
            s.services.pin.set(None);
            s.extend(ExtensionAsk::Pin(install, true), cx)
        })?;
        let start = Instant::now();
        let ready = |s: &Shell| s.extension_action(install);
        let action = loop {
            if let Some(action) = self.at(window).update(|s, _, _| ready(s))? {
                break action;
            }
            if start.elapsed() > Duration::from_secs(8) {
                let front = self.at(window).update(|s, _, _| {
                    let page = s.open_page_id();
                    let state = page.and_then(|id| s.page_state(id)).map(|p| {
                        let known = p.navigation.is_some();
                        (p.url.clone(), p.failed, p.gone, p.loading, known)
                    });
                    (s.place, page.is_some(), s.guest.is_some(), state)
                })?;
                anyhow::bail!("no button over {front:?}");
            }
            self.pause(35).await;
        };
        self.pause(250).await;
        // It may greet the person late, over the whole window.
        if self.at(window).update(|s, _, _| s.guest.is_some())? {
            self.at(window)
                .update(|s, w, cx| s.command(Command::Escape, w, cx))?;
            self.pause(400).await;
        }
        let pin = self
            .at(window)
            .update(|s, _, _| s.services.pin.get())?
            .context("button is nowhere")?;
        self.at(window).update(|s, _, _| s.services.popup = None)?;
        self.at(window).click(pin).await?;
        if !action.presents_popup() {
            self.pause(1200).await;
            return Ok(None);
        }
        self.pause(300).await;
        let (key, tab) = self
            .at(window)
            .update(|s, _, _| s.services.popup)?
            .context("the press reached nothing")?;
        let shown = self.shown(window, key, tab, name).await;
        let engine = self.main(window)?.borrow().engine.clone();
        let (send, got) = tokio::sync::oneshot::channel();
        engine.check_popup_escape(key, tab, true, move |r| {
            let _ = send.send(r);
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), got).await;
        self.pause(400).await;
        shown
    }

    fn main(&mut self, window: usize) -> Result<Rc<RefCell<zephium_host::contract::MainThread>>> {
        self.at(window)
            .update(|s, _, _| s.pages.borrow().main.clone())?
            .context("page host missing")
    }

    async fn shown(
        &mut self,
        window: usize,
        key: ExtensionRuntimeInstance,
        tab: ItemId,
        name: &str,
    ) -> Result<Option<(u32, u32)>> {
        let engine = self.main(window)?.borrow().engine.clone();
        let path = self.out.join("native").join(format!("{name}.png"));
        let mut last = None;
        let mut gone = 0;
        // It may still grow, and may show a spinner first.
        for round in 0..24 {
            let (send, got) = tokio::sync::oneshot::channel();
            engine.capture_check_popup(key, tab, Box::new(move |r| drop(send.send(r))));
            let picture = tokio::time::timeout(Duration::from_secs(3), got).await;
            // Some only wake their worker and close themselves again.
            if matches!(picture, Ok(Ok(None))) {
                gone += 1;
                if gone == 6 {
                    return Ok(None);
                }
            }
            if let Ok(Ok(Some(bytes))) = picture {
                let to = path.clone();
                let size = tokio::task::spawn_blocking(move || {
                    use image::GenericImageView as _;
                    let image = image::load_from_memory(&bytes).ok()?;
                    let first = image.get_pixel(0, 0);
                    let drawn = image.pixels().any(|(_, _, c)| c != first);
                    std::fs::create_dir_all(to.parent()?).ok()?;
                    image.save(&to).ok()?;
                    drawn.then(|| image.dimensions())
                })
                .await?;
                if size.is_some() {
                    if last == size && round >= 8 {
                        break;
                    }
                    last = size;
                }
            }
            self.pause(150).await;
        }
        last.context("the popup stayed empty").map(Some)
    }

    /// From the store itself. Its page asks about cookies first, which only a
    /// person may answer, so the package is asked for by its address.
    async fn store(&mut self) -> Result<()> {
        const VIEWER: &str = "chklaanhfefbnpoihckbnefhakgolnmc";
        self.front(0).await?;
        let url = format!("https://chromewebstore.google.com/detail/jsonvue/{VIEWER}");
        self.at(0)
            .update(|s, _, cx| s.extend(ExtensionAsk::ReviewListing(url), cx))?;
        let asked = |s: &Shell| {
            let view = &s.store.link.latest().extensions.value;
            view.review.as_ref().is_some_and(|r| r.id == VIEWER)
        };
        ensure!(
            self.at(0)
                .within_seconds("store question", 30, asked)
                .await?
        );
        Ok(())
    }

    async fn several(&mut self, from: &std::path::Path, page: CardId) -> Result<()> {
        for id in [DARK_READER, ONE_TAB, VAULT] {
            self.add(0, &from.join(format!("{id}.crx")), id).await?;
        }
        // Their greeting pages come late and would open over the next steps.
        self.pause(4000).await;
        let dark = |s: &Shell| s.page_state(page).is_some();
        ensure!(self.at(0).wait("page kept", dark).await?);

        // The same extensions in a second window of the profile.
        self.at(0).key(key!("n"))?;
        let second = self.arrive("second window").await?;
        self.front(second).await?;
        let url = format!("{}long", self.url);
        let there = self.at(second).enter(&url).await?;
        ensure!(self.at(second).wait_open(there).await?);
        let popup = self.popup(second, DARK_READER, "second-window").await;
        observed(
            "popup in the second window",
            matches!(popup, Ok(Some(_))),
            &popup,
        );
        self.front(0).await?;
        let popup = self.popup(0, DARK_READER, "first-window-again").await;
        observed(
            "popup in the first window again",
            matches!(popup, Ok(Some(_))),
            &popup,
        );

        // Another profile has none of it.
        self.at(0).update(|s, _, _| {
            s.enqueue(Ask::Profiles(ProfileAsk::Create("Walks".into())));
        })?;
        let two = |s: &Shell| s.store.state.profiles.value.profiles.len() == 2;
        ensure!(self.at(0).wait("two profiles", two).await?);
        self.at(0).key(key!("alt-n"))?;
        let other = self.arrive("window of the other profile").await?;
        let none = self.at(other).update(|s, _, _| {
            let latest = s.store.link.latest();
            latest.extensions.value.installed.len()
        })?;
        observed("the other profile has none", none == 0, none);

        // Off and on again, as a start does.
        self.front(0).await?;
        let vault = self.at(0).update(|s, _, _| installed(s, VAULT))?;
        let vault = vault.context("vault went away")?.0;
        for on in [false, true] {
            self.at(0)
                .update(|s, _, cx| s.extend(ExtensionAsk::Enable(vault, on), cx))?;
            let label = if on { "on again" } else { "off" };
            let is = move |s: &Shell| installed(s, VAULT).is_some_and(|e| e.1 == on);
            ensure!(self.at(0).within_seconds(label, 30, is).await?);
        }
        let popup = self.popup(0, VAULT, "vault-again").await;
        observed(
            "popup after off and on",
            matches!(popup, Ok(Some(_))),
            &popup,
        );

        // A tab manager gathers every page of the workspace, and one step
        // brings them back.
        for path in ["long", ""] {
            let url = format!("{}{path}", self.url);
            let page = self.at(0).enter(&url).await?;
            ensure!(self.at(0).wait_open(page).await?);
        }
        let pages = |s: &Shell| s.cards().len();
        let before = self.at(0).update(|s, _, _| pages(s))?;
        let pressed = self.popup(0, ONE_TAB, "one-tab").await;
        self.pause(2500).await;
        let after = self.at(0).update(|s, _, _| (pages(s), s.guest.is_some()))?;
        observed(
            "gathered every page into its own",
            before >= 3 && after == (0, true),
            (before, after, pressed),
        );
        self.at(0).picture("gathered", None).await?;
        let text = self.at(0).update(|s, w, cx| {
            s.command(Command::Escape, w, cx);
            s.check_undo(w, cx)
        })?;
        self.pause(1500).await;
        let back = self.at(0).update(|s, _, _| pages(s))?;
        observed(
            "one undo brings them back",
            back == before,
            (text, before, back),
        );
        Ok(())
    }
}
