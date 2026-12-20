//! Exercise a locally reviewed extension and a loopback document only.
use super::*;
use zephium_core::{permissions::PageOrigin, ports::engine::NativeDispatch};
use zephium_host::{extensions::ExtensionAsk, sites::SiteAsk};

impl<H: Capture> Check<'_, H> {
    pub(super) async fn services(&mut self) -> Result<()> {
        let url = format!("{}services", self.url);
        let page = self.enter(&url).await?;
        let main = self
            .update(|s, _, _| s.pages.borrow().main.clone())?
            .context("page host missing")?;
        let engine = main.borrow().engine.clone();
        let tab = main
            .borrow()
            .resident(page)
            .map(|p| p.item)
            .context("page not live")?;
        let origin = PageOrigin::from_url(&url::Url::parse(&url)?)
            .map_err(|_| anyhow::anyhow!("no site"))?;
        self.update(|s, _, cx| {
            s.browse(
                zephium_host::contract::Ask::Site(SiteAsk::Inspect(origin.clone())),
                cx,
            )
        })?;
        ensure!(
            self.wait("site ready", |s| s
                .store
                .link
                .latest()
                .sites
                .value
                .origin
                .as_ref()
                == Some(&origin))
                .await?
        );
        self.update(|s, _, cx| s.start_hiding(origin, cx))?;
        self.pause(350).await;
        self.press_page(page, 345.).await?;
        ensure!(
            self.wait("selected item", |s| s
                .hiding
                .as_ref()
                .is_some_and(|p| p.count == Some(1)))
                .await?
        );
        self.picture("services-hiding", Some(page)).await?;
        self.update(|s, _, cx| s.end_hiding(true, cx))?;
        ensure!(
            self.wait("hidden item", |s| s
                .everyday
                .view
                .as_ref()
                .is_some_and(|v| v.sites.value.hidden.len() == 1))
                .await?
        );
        self.picture("services-hidden", Some(page)).await?;
        ensure!(self.update(Shell::check_undo)?, "undo unavailable");
        ensure!(
            self.wait("restored item", |s| s
                .store
                .link
                .latest()
                .sites
                .value
                .hidden
                .is_empty())
                .await?
        );
        self.picture("services-restored", Some(page)).await?;
        self.press_page(page, 254.).await?;
        let playing = |s: &Shell| {
            s.pages.borrow().main.as_ref().is_some_and(|m| {
                m.borrow()
                    .media_pages()
                    .any(|(id, p)| id == page && p.playback().is_some_and(|(_, on)| on))
            })
        };
        ensure!(self.wait("playing recording", playing).await?);
        let home = self
            .update(|s, _, _| s.workspace())?
            .context("workspace missing")?;
        self.update(Shell::create_workspace)?;
        ensure!(
            self.wait("playing in other workspace", |s| s.workspace()
                != Some(home)
                && playing(s))
                .await?
        );
        self.picture("services-playing", None).await?;
        let (scope, app, nav) = main
            .borrow()
            .media_pages()
            .find(|(id, _)| *id == page)
            .map(|(_, p)| {
                let (scope, app) = p.location();
                (scope, app, p.state_navigation())
            })
            .context("recording retired")?;
        ensure!(
            self.update(|s, _, _| s.set_playing(page, tab, nav, false))?,
            "pause refused"
        );
        ensure!(
            self.wait("paused from other workspace", |s| !playing(s)
                && s.media_count() > 0)
                .await?
        );
        ensure!(
            self.update(|s, _, _| s.set_playing(page, tab, nav, true))?,
            "play refused"
        );
        ensure!(self.wait("resumed from other workspace", playing).await?);
        ensure!(self.update(|s, _, _| s.set_playing(page, tab, nav, false))?);
        self.update(|s, w, cx| s.jump_to_media(page, scope, app, w, cx))?;
        ensure!(
            self.wait("returned to recording", |s| s.open_page_id() == Some(page))
                .await?
        );
        ensure!(self.wait_open(page).await?);
        let target = self.url.to_string();
        ensure!(
            engine.check_block_loopback(tab, &target) == NativeDispatch::Scheduled,
            "local list rule refused"
        );
        ensure!(
            main.borrow_mut().navigate(page, &target),
            "local navigation refused"
        );
        ensure!(
            self.wait("list stop", |s| s
                .page_state(page)
                .and_then(|p| p.list_stop())
                == Some(target.as_str()))
                .await?
        );
        self.picture("services-stopped", None).await?;
        let stopped = self
            .update(|s, _, _| s.store.state.pages.cards.get(&page).cloned())?
            .context("stopped page disappeared")?;
        ensure!(
            main.borrow_mut().continue_blocked(page, &stopped),
            "continue refused"
        );
        ensure!(
            self.wait("continued on site", |s| s.page_state(page).is_some_and(
                |p| !p.failed && !p.loading && p.url == target && p.navigation.is_some()
            ))
            .await?
        );
        ensure!(self.wait_open(page).await?);
        self.extension_popup(page).await
    }

    async fn extension_popup(&mut self, page: CardId) -> Result<()> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../zephium-webext-windows/fixtures/popup");
        self.update(|s, _, cx| s.extend(ExtensionAsk::ReviewFile(path), cx))?;
        ensure!(
            self.wait("review local extension", |s| s
                .store
                .link
                .latest()
                .extensions
                .value
                .review
                .is_some())
                .await?
        );
        let ticket = self
            .update(|s, _, _| {
                s.store
                    .link
                    .latest()
                    .extensions
                    .value
                    .review
                    .as_ref()
                    .map(|r| r.ticket)
            })?
            .context("review expired")?;
        self.update(|s, _, cx| s.extend(ExtensionAsk::Confirm(ticket), cx))?;
        ensure!(
            self.wait("extension installed", |s| s
                .store
                .link
                .latest()
                .extensions
                .value
                .installed
                .len()
                == 1)
                .await?
        );
        let install = self
            .update(|s, _, _| {
                s.store
                    .link
                    .latest()
                    .extensions
                    .value
                    .installed
                    .first()
                    .map(|e| e.install)
            })?
            .context("install missing")?;
        self.update(|s, _, cx| s.extend(ExtensionAsk::Pin(install, true), cx))?;
        ensure!(
            self.wait("pinned action", |s| s.services.pin.get().is_some())
                .await?
        );
        let pin = self
            .update(|s, _, _| s.services.pin.get())?
            .context("button missing")?;
        self.click(pin).await?;
        self.pause(600).await;
        let (key, tab) = self
            .update(|s, _, _| s.services.popup)?
            .context("button did not invoke popup")?;
        let engine = self
            .update(|s, _, _| s.pages.borrow().main.clone())?
            .context("page host missing")?
            .borrow()
            .engine
            .clone();
        let mut pixels = None;
        for _ in 0..20 {
            let (send, got) = tokio::sync::oneshot::channel();
            engine.capture_check_popup(
                key,
                tab,
                Box::new(move |result| {
                    let _ = send.send(result);
                }),
            );
            if let Ok(Ok(Some(bytes))) = tokio::time::timeout(Duration::from_secs(3), got).await {
                pixels = Some(bytes);
                break;
            }
            self.pause(150).await;
        }
        let bytes = pixels.context("native popup did not become visible")?;
        let path = self.out.join("native");
        tokio::task::spawn_blocking(move || -> Result<()> {
            let image = image::load_from_memory(&bytes)?;
            std::fs::create_dir_all(&path)?;
            image.save(path.join("popup.png"))?;
            Ok(())
        })
        .await??;
        record("native popup", true);
        self.picture("services-extension", Some(page)).await?;
        self.key("escape")?;
        self.pause(250).await;
        if !self.update(|s, _, _| s.open_page_id() == Some(page))? {
            ensure!(self.open(page).await?)
        }
        Ok(())
    }
}
