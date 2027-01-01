//! The browser's own button on a page of the store, pressed as a person does.
use super::*;
#[cfg(target_os = "macos")]
use zephium_core::blocker::BlockerSite;
#[cfg(not(target_os = "macos"))]
use zephium_host::extensions::ExtensionAsk;
#[cfg(target_os = "macos")]
use zephium_host::sites::SiteAsk;

const VIEWER: &str = "chklaanhfefbnpoihckbnefhakgolnmc";

impl Walk<'_> {
    #[cfg(not(target_os = "macos"))]
    pub(super) async fn store(&mut self) -> Result<()> {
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

    #[cfg(target_os = "macos")]
    pub(super) async fn store(&mut self) -> Result<()> {
        self.front(0).await?;
        let url = format!("https://chromewebstore.google.com/detail/jsonvue/{VIEWER}");
        // Its question about cookies fails while the lists stop its log, so
        // blocking rests on that one address.
        let asks = BlockerSite::from_url("https://consent.google.com/").context("no site")?;
        self.at(0)
            .update(|s, _, _| s.enqueue(Ask::Site(SiteAsk::Pause(asks))))?;
        self.pause(3000).await;
        let page = self.at(0).enter(&url).await?;
        self.at(0).update(|s, w, cx| s.show_page(page, w, cx))?;
        let start = Instant::now();
        let mut asked = false;
        let at = loop {
            // Pressed once, as a person does: seen, scrolled to, pressed.
            if !asked && native::reject_all().await.is_some() {
                self.pause(1500).await;
                if let Some((x, y)) = native::reject_all().await {
                    self.at(0).host()?.borrow().click_at(page, x, y)?;
                    asked = true;
                }
            }
            if let Some(at) = native::button().await {
                break at;
            }
            if start.elapsed() > Duration::from_secs(45) {
                self.at(0).picture("store-none", None).await?;
                println!(
                    "SEEN {}",
                    self.at(0).update(|s, _, _| format!(
                        "{:?}",
                        s.page_state(page).map(|p| (p.url.clone(), p.title.clone()))
                    ))?
                );
                anyhow::bail!("no button, asked about cookies {asked}");
            }
            self.pause(700).await;
        };
        println!("SEEN store button at {at:?}, asked about cookies {asked}");
        self.pause(800).await;
        self.at(0).picture("store-page", None).await?;
        let (x, y) = native::button().await.unwrap_or(at);
        self.at(0).host()?.borrow().click_at(page, x, y)?;
        let question = |s: &Shell| {
            let view = &s.store.link.latest().extensions.value;
            view.review.as_ref().is_some_and(|r| r.id == VIEWER)
        };
        observed(
            "the store's button asks",
            self.at(0)
                .within_seconds("store question", 30, question)
                .await?,
            start.elapsed().as_millis(),
        );
        self.pause(500).await;
        self.at(0).picture("store-question", None).await?;
        self.at(0).update(|s, _, cx| s.store_answer(true, cx))?;
        let there = |s: &Shell| {
            let view = &s.store.link.latest().extensions.value;
            view.installed.iter().any(|e| e.id == VIEWER && e.running)
        };
        observed(
            "added from its page",
            self.at(0).within_seconds("added", 30, there).await?,
            VIEWER,
        );
        self.pause(1200).await;
        self.at(0).picture("store-added", None).await?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub(super) mod native {
    use std::time::Duration;

    use objc2::{msg_send, rc::Retained, runtime::AnyObject, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSView};
    use objc2_foundation::{NSString, NSURL};
    use objc2_web_kit::WKWebView;

    fn page_of(host: &str) -> Option<Retained<WKWebView>> {
        fn within(view: &NSView, host: &str) -> Option<Retained<WKWebView>> {
            view.subviews().iter().find_map(|inner| {
                match inner.downcast::<WKWebView>() {
                    Ok(page) => {
                        // SAFETY: a live view on the main thread, and a
                        // selector with this signature.
                        let url: Option<Retained<NSURL>> = unsafe { msg_send![&*page, URL] };
                        let shown = url.and_then(|url| url.host()).map(|h| h.to_string());
                        (shown.as_deref() == Some(host)).then_some(page)
                    }
                    Err(inner) => within(&inner, host),
                }
            })
        }
        let main = MainThreadMarker::new()?;
        let windows = NSApplication::sharedApplication(main).windows();
        let mut views = windows.iter().filter_map(|window| window.contentView());
        views.find_map(|view| within(&view, host))
    }

    /// The middle of "Reject all" where the store's owner asks about its own
    /// cookies, brought into view. Nothing else is pressed there.
    pub(super) async fn reject_all() -> Option<(f64, f64)> {
        const WHERE: &str = r#"(() => {
            if (location.origin !== "https://consent.google.com") return "";
            const all = [...document.querySelectorAll("button, input[type=submit]")];
            const said = (el) => (el.value || el.textContent || "").trim();
            const it = all.find((el) => said(el) === "Reject all" && el.offsetParent);
            it?.scrollIntoView({ block: "center" });
            const at = it?.getBoundingClientRect();
            return at?.width > 20 ? `${at.x + at.width / 2} ${at.y + at.height / 2}` : "";
        })()"#;
        place("consent.google.com", WHERE).await
    }

    /// The middle of our button, once the page shows it.
    pub(super) async fn button() -> Option<(f64, f64)> {
        const WHERE: &str = r#"(() => {
            const at = document.querySelector("[data-zephium-store]:not([hidden])")
                ?.getBoundingClientRect();
            return at?.width > 20 ? `${at.x + at.width / 2} ${at.y + at.height / 2}` : "";
        })()"#;
        place("chromewebstore.google.com", WHERE).await
    }

    async fn place(host: &str, script: &str) -> Option<(f64, f64)> {
        let words = words(host, script).await?;
        let (x, y) = words.split_once(' ')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    }

    pub(in crate::shell::check) async fn words(host: &str, script: &str) -> Option<String> {
        let (send, got) = tokio::sync::oneshot::channel();
        {
            let page = page_of(host)?;
            let send = std::cell::Cell::new(Some(send));
            let done = block2::RcBlock::new(move |value: *mut AnyObject, _: *mut AnyObject| {
                // SAFETY: WebKit lends the value for this call.
                let value = unsafe { value.as_ref() };
                let words = value.and_then(|v| v.downcast_ref::<NSString>());
                if let Some(send) = send.take() {
                    let _ = send.send(words.map(|w| w.to_string()));
                }
            });
            // SAFETY: as above, with a block of the documented signature.
            unsafe {
                let () = msg_send![&*page, evaluateJavaScript: &*NSString::from_str(script), completionHandler: &*done];
            }
        }
        let words = tokio::time::timeout(Duration::from_secs(3), got).await;
        words.ok()?.ok()?
    }
}
