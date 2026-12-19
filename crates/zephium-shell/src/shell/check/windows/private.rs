//! A private window: the owner's proxy for everything it sends, its own
//! cookies, and nothing of it left when it closes.
use super::*;
use zephium_core::product::Origin;
use zephium_search::{Mode, Request};

impl Walk<'_> {
    fn proxies(&self) -> Result<Vec<String>> {
        let named = std::env::var("ZEPHIUM_CHECK_PROXIES")?;
        Ok(named.split(',').map(str::to_owned).collect())
    }

    async fn heard(&self, label: &str, proxy: usize, host: &str) -> Result<bool> {
        let start = Instant::now();
        loop {
            let hosts = self.told(&format!("heard?proxy={proxy}")).await?;
            if hosts.lines().any(|h| h == host) {
                return Ok(record(label, true));
            }
            if start.elapsed() > Duration::from_secs(8) {
                println!("SEEN hosts {:?}", hosts.lines().collect::<Vec<_>>());
                return Ok(record(label, false));
            }
            self.pause(100).await;
        }
    }

    /// The count a site keeps in a cookie, as the page shows it.
    pub(super) async fn visits(&mut self, window: usize) -> Result<String> {
        let url = "http://walk.check.test/cookie".to_owned();
        let page = match self.at(window).update(|s, _, _| {
            s.cards()
                .iter()
                .find(|c| {
                    s.page_state(c.id)
                        .is_some_and(|p| p.url.ends_with("/cookie"))
                })
                .map(|c| c.id)
        })? {
            Some(page) => {
                let old = self.at(window).update(move |s, _, _| title(s, page))?;
                self.at(window).host()?.borrow_mut().reload(page);
                let new = move |s: &Shell| title(s, page) != old;
                self.at(window).wait("cookie page again", new).await?;
                page
            }
            None => self.at(window).enter(&url).await?,
        };
        let counted = |s: &Shell| !said(&title(s, page), "visits").is_empty();
        self.at(window).wait("cookie page", counted).await?;
        let title = self.at(window).update(move |s, _, _| title(s, page))?;
        Ok(said(&title, "visits"))
    }

    /// An address that must not come up, and whose site must hear nothing.
    async fn refused(&mut self, label: &str, window: usize, url: &str) -> Result<()> {
        let before: Vec<CardId> = self
            .at(window)
            .update(|s, _, _| s.cards().iter().map(|c| c.id).collect())?;
        let address = url.to_owned();
        self.at(window)
            .update(move |s, _, _| s.open_page(address, Origin::Field))?;
        let new = |s: &Shell| {
            let mut cards = s.cards().iter().map(|c| c.id);
            cards.find(|id| !before.contains(id))
        };
        let there = |s: &Shell| new(s).is_some();
        ensure!(self.at(window).wait("card for it", there).await?);
        let page = self.at(window).update(|s, _, _| new(s))?;
        let page = page.context("missing card")?;
        self.at(window).update(|s, w, cx| s.open(page, w, cx))?;
        let failed = |s: &Shell| s.page_state(page).is_some_and(|p| p.failed);
        self.at(window).wait(label, failed).await?;
        Ok(())
    }

    async fn searches(&mut self, window: usize) -> Result<()> {
        let source = self.at(window).update(|s, _, _| s.search_source())?;
        let source = source.context("no search")?;
        let request = Request::new("walking boots", Mode::Everything);
        let run = source.run(request, |_| ());
        // The proxy lets no search engine through, so nothing is found.
        let _ = tokio::time::timeout(Duration::from_secs(10), run).await;
        Ok(())
    }

    pub(super) async fn private(&mut self) -> Result<()> {
        use Preference::{Proxy, ProxyAddress};
        let proxies = self.proxies()?;
        ensure!(proxies.len() == 3);
        self.set(0, ProxyAddress, &proxies[0]).await?;
        self.set(0, Proxy, "http").await?;

        // What the window with the settings sends.
        let own = self.visits(0).await?;
        let again = self.visits(0).await?;
        record("cookies kept", own == "1" && again == "2");
        self.heard("page by the proxy", 0, "walk.check.test")
            .await?;
        self.told("forget").await?;
        self.at(0).back().await?;
        self.at(0).update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field("walking boots", w, cx);
        })?;
        let engine = "www.google.com";
        self.heard("suggestions by the proxy", 0, engine).await?;
        self.at(0).update(|s, w, cx| {
            s.type_in_field("", w, cx);
            s.command(Command::Escape, w, cx);
        })?;
        self.told("forget").await?;

        self.at(0).key("cmd-shift-n")?;
        let window = self.arrive("private window").await?;
        let private = self.at(window).update(|s, _, _| s.store.link.private)?;
        ensure!(record("it is private", private));
        self.at(window).picture("31-private", None).await?;
        let mark = std::env::var("ZEPHIUM_CHECK_MARK")?;
        let first = format!("http://walk.check.test/state?{mark}");
        let page = self.at(window).enter(&first).await?;
        self.at(window)
            .picture("31-private-page", Some(page))
            .await?;
        self.heard("private page by the proxy", 0, "walk.check.test")
            .await?;
        let visits = self.visits(window).await?;
        record("own cookies in private", visits == "1");
        let visits = self.visits(0).await?;
        record("and none of them outside", visits == "3");
        self.at(0).back().await?;
        self.told("forget").await?;

        self.at(window).back().await?;
        self.at(window)
            .update(|s, _, _| s.new_note(format!("Note {mark}")))?;
        self.at(window)
            .host()?
            .borrow_mut()
            .fetch_icon("https://icons.example.com/");
        self.heard("icon by the proxy", 0, "icons.example.com")
            .await?;
        self.searches(window).await?;
        self.heard("search by the proxy", 0, engine).await?;
        let public = "http://public.check.test/state".to_owned();
        self.at(window)
            .update(move |s, _, _| s.open_page(public, Origin::External))?;
        let anonymous = |s: &Shell| !s.store.state.canvas.bindings.anonymous.is_empty();
        self.at(window).wait("public card", anonymous).await?;
        self.heard("public card by the proxy", 0, "public.check.test")
            .await?;

        // Another proxy while it is open, then one nobody answers at.
        self.told("forget").await?;
        self.set(0, ProxyAddress, &proxies[1]).await?;
        self.at(window)
            .enter("http://after.check.test/state")
            .await?;
        self.heard("page by the new proxy", 1, "after.check.test")
            .await?;
        self.at(window)
            .host()?
            .borrow_mut()
            .fetch_icon("https://later.example.com/");
        self.heard("icon by the new proxy", 1, "later.example.com")
            .await?;
        let old = self.told("heard?proxy=0").await?;
        record("nothing more by the old one", old.trim().is_empty());

        self.set(0, ProxyAddress, &proxies[2]).await?;
        let here = format!("{}broken", self.url);
        for (n, at) in [(window, "private"), (0, "ordinary")] {
            for (what, url) in [
                ("name", "http://broken.check.test/broken"),
                ("address", here.as_str()),
            ] {
                let label = format!("no page without the proxy {at} {what}");
                self.refused(&label, n, url).await?;
            }
        }
        self.at(window).picture("31-no-proxy", None).await?;
        let direct = self.told("direct?path=broken").await?;
        record("nothing sent directly", direct.trim() == "0");
        self.set(0, ProxyAddress, &proxies[0]).await?;
        self.at(0).back().await?;

        let handle = self.eyes[window].handle;
        system::close(handle, self.cx)?;
        self.gone(window, "private window closed").await?;
        let left = self.told("disk").await?;
        if left.trim() != "nothing" {
            println!("SEEN left {}", left.trim());
        }
        record("nothing left on the disk", left.trim() == "nothing");
        Ok(())
    }
}
