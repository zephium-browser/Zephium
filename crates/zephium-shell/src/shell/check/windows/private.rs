//! A private window: the owner's proxy for everything it sends, its own
//! cookies, and nothing of it left when it closes.
use super::*;
use zephium_core::product::Origin;
use zephium_search::{Mode, Request};

pub(super) fn private_page(mark: &str) -> String {
    format!("http://private.check.test/{mark}/private")
}

const QUERY: &str = "walking boots";

/// Names only, and only the check's own or the results page's.
fn hosts(heard: &str) -> String {
    heard
        .lines()
        .filter(|name| {
            name.len() <= 253
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        })
        .take(8)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Walk<'_> {
    fn proxies(&self) -> Result<Vec<String>> {
        let named = std::env::var("ZEPHIUM_CHECK_PROXIES")?;
        let addresses: Vec<_> = named.split(',').map(str::to_owned).collect();
        ensure!(
            addresses.len() == 2
                && addresses.iter().all(|a| a
                    .parse::<std::net::SocketAddrV4>()
                    .is_ok_and(|v| v.ip().is_loopback() && v.port() != 0))
        );
        Ok(addresses)
    }

    pub(super) async fn configure_proxy(&mut self, window: usize) -> Result<()> {
        let proxy = self.proxies()?.remove(0);
        self.set(window, Preference::ProxyAddress, &proxy).await?;
        self.set(window, Preference::Proxy, "http").await
    }

    async fn heard(&self, label: &str, proxy: usize, host: &str) -> Result<bool> {
        let start = Instant::now();
        loop {
            let hosts = self.told(&format!("heard?proxy={proxy}")).await?;
            if hosts.lines().any(|h| h == host) {
                return Ok(record(label, true));
            }
            if start.elapsed() > Duration::from_secs(8) {
                println!(
                    "SEEN proxy {proxy} heard {} other hosts",
                    hosts.lines().count()
                );
                return Ok(record(label, false));
            }
            self.pause(100).await;
        }
    }

    /// The server counts the cookie. Only the document can read the prior
    /// local storage value. A load nonce prevents accepting a cached title.
    pub(super) async fn visits(&mut self, window: usize) -> Result<(u32, Option<u32>)> {
        let url = "http://walk.check.test/cookie";
        let existing = self.at(window).update(|s, _, _| {
            s.cards()
                .iter()
                .find(|c| s.page_state(c.id).is_some_and(|p| p.url == url))
                .map(|c| c.id)
        })?;
        let (page, previous) = if let Some(page) = existing {
            let previous = self
                .at(window)
                .update(|s, _, _| said(&title(s, page), "load"))?;
            if !self
                .at(window)
                .update(|s, _, _| s.place == Place::Open(page))?
            {
                ensure!(self.at(window).open(page).await?);
            }
            self.at(window).host()?.borrow_mut().reload(page);
            (page, previous)
        } else {
            (self.at(window).enter(url).await?, String::new())
        };
        let counted = |s: &Shell| {
            let load = said(&title(s, page), "load");
            !load.is_empty() && load != previous
        };
        ensure!(
            self.at(window)
                .wait("cookie and local storage read", counted)
                .await?
        );
        let title = self.at(window).update(|s, _, _| title(s, page))?;
        let stored = said(&title, "stored");
        Ok((
            said(&title, "visits").parse()?,
            if stored == "empty" {
                None
            } else {
                Some(stored.parse()?)
            },
        ))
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
        let failed = |s: &Shell| {
            s.place == Place::Open(page)
                && s.page_state(page).is_some_and(|p| p.failed && !p.loading)
                && s.proxy_notice(page)
        };
        self.at(window).wait(label, failed).await?;
        Ok(())
    }

    async fn searches(&mut self, window: usize) -> Result<()> {
        let source = self.at(window).update(|s, _, _| s.search_source())?;
        let source = source.context("no search")?;
        let request = Request::new(QUERY, Mode::Everything);
        let run = source.run(request, |_| ());
        // The proxy lets no search engine through, so nothing is found.
        let _ = tokio::time::timeout(Duration::from_secs(10), run).await;
        Ok(())
    }

    pub(super) async fn private(&mut self) -> Result<()> {
        self.front(0).await?;
        // What the window with the settings sends.
        let own = self.visits(0).await?;
        let again = self.visits(0).await?;
        observed(
            "cookies kept",
            own == (1, None) && again == (2, Some(1)),
            (own, again),
        );
        self.heard("page by the proxy", 0, "walk.check.test")
            .await?;
        self.told("forget").await?;
        self.at(0).back().await?;
        let engine = self.at(0).update(|s, w, cx| {
            draft(s, QUERY, w, cx);
            s.store.state.settings.value.search_engine()
        })?;
        let suggestions = engine
            .suggestions(QUERY)
            .context("no suggestion endpoint")?;
        self.heard(
            "suggestions by the proxy",
            0,
            suggestions.host_str().context("missing suggestion host")?,
        )
        .await?;
        self.at(0).update(|s, w, cx| {
            draft(s, "", w, cx);
            s.command(Command::Escape, w, cx);
        })?;
        self.told("forget").await?;

        self.at(0).key(key!("shift-n"))?;
        let window = self.arrive("private window").await?;
        let private = self.at(window).update(|s, _, _| s.store.link.private)?;
        ensure!(observed("it is private", private, private));
        self.front(window).await?;
        self.at(window).picture("31-private", None).await?;
        let mark = std::env::var("ZEPHIUM_CHECK_MARK")?;
        ensure!(mark.len() == 21 && mark.bytes().all(|b| b.is_ascii_alphanumeric()));
        let first = private_page(&mark);
        let page = self.at(window).enter(&first).await?;
        self.at(window)
            .wait("private resources loaded", |s| {
                title(s, page) == "Private resources loaded"
            })
            .await?;
        self.at(window)
            .wait("private favicon decoded", |s| {
                s.board.borrow().media.icon(page, None).is_some()
            })
            .await?;
        let routes = self.told("routes").await?;
        let counts = routes
            .lines()
            .filter(|name| {
                name.len() <= 253
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
            })
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()?;
        observed(
            "page picture and favicon only through proxy",
            counts.len() == 9
                && counts
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .all(|r| r[0] > 0 && r[1..] == [0, 0]),
            counts,
        );
        self.at(window)
            .picture("31-private-page", Some(page))
            .await?;
        self.heard("private page by the proxy", 0, "private.check.test")
            .await?;
        let visits = self.visits(window).await?;
        observed("own cookies in private", visits == (1, None), visits);
        self.front(0).await?;
        let visits = self.visits(0).await?;
        observed("and none of them outside", visits == (3, Some(2)), visits);
        self.at(0).back().await?;
        self.told("forget").await?;

        self.front(window).await?;
        self.at(window).back().await?;
        self.at(window)
            .update(|s, _, _| s.new_note(format!("Note {mark}")))?;
        let is_note = |s: &Shell| {
            s.cards()
                .iter()
                .find(|c| matches!(c.kind, crate::model::CardKind::Note(_)))
                .map(|c| c.id)
        };
        ensure!(
            self.at(window)
                .wait("private note written", |s| is_note(s).is_some())
                .await?
        );
        let note = self
            .at(window)
            .update(|s, _, _| is_note(s))?
            .context("no private note")?;
        self.reads(
            "private note contains marker",
            window,
            note,
            &format!("Note {mark}"),
        )
        .await?;
        self.at(window)
            .host()?
            .borrow_mut()
            .fetch_icon("https://icons.example.com/");
        self.heard("icon by the proxy", 0, "icons.example.com")
            .await?;
        self.told("forget").await?;
        let search = engine.search(QUERY).context("no results endpoint")?;
        self.searches(window).await?;
        self.heard(
            "search by the proxy",
            0,
            search.host_str().context("missing results host")?,
        )
        .await?;

        let heard = self.told("heard?proxy=0").await?;
        println!("SEEN search proxy hosts {}", hosts(&heard));

        // Visiting a card promotes it to the person's own partition. Keep it
        // live on the canvas instead, under the anonymous HTTPS-only policy.
        self.told("forget").await?;
        let public = "https://public.check.test/state";
        ensure!(self.told("hold-public").await? == "held");
        let seed = self
            .at(window)
            .update(|s, _, _| s.store.link.check_agent_page())?;
        let source = seed
            .await
            .map_err(|_| anyhow::anyhow!("could not seed agent page"))?;
        let card = |s: &Shell| {
            s.store
                .state
                .canvas
                .bindings
                .anonymous
                .iter()
                .copied()
                .find(|&id| {
                    id == source
                        && s.store.address(id) == Some(public)
                        && s.card(id)
                            .is_some_and(|c| matches!(c.origin, Origin::Agent(_)))
                })
        };
        ensure!(
            self.at(window)
                .wait("public card", |s| card(s).is_some())
                .await?
        );
        self.at(window).update(|s, _, cx| {
            if let Some(id) = card(s) {
                s.go_to(id, cx);
            }
        })?;
        self.at(window)
            .wait("public page live", |s| {
                s.place == Place::Canvas
                    && card(s).is_some_and(|id| {
                        s.pages.borrow().exists(id) && s.pages.borrow().isolated(id)
                    })
            })
            .await?;
        self.heard("public card by the proxy", 0, "public.check.test")
            .await?;
        self.told("end-public").await?;
        let heard = self.told("heard?proxy=0").await?;
        println!("SEEN public proxy hosts {}", hosts(&heard));
        ensure!(
            self.at(window)
                .wait("agent page stays anonymous", |s| card(s).is_some()
                    && !s.store.state.canvas.outline.contains(&source)
                    && s.place == Place::Canvas)
                .await?
        );

        // A live WebKit store can switch routes. WebView2 must refuse
        // changes until its environment exits.
        let proxies = self.proxies()?;
        #[cfg(target_os = "macos")]
        let active = {
            self.told("forget").await?;
            self.set(0, Preference::ProxyAddress, &proxies[1]).await?;
            // What was on its way while the change was made may still use the
            // old one. From here on nothing may.
            let early = self.told("heard?proxy=0").await?;
            if !early.trim().is_empty() {
                println!("SEEN old proxy during the change {}", hosts(&early));
            }
            self.told("forget").await?;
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
            observed(
                "nothing more by the old one",
                old.trim().is_empty(),
                hosts(&old),
            );

            1
        };
        #[cfg(windows)]
        let active = {
            let change = SettingChange::Set(
                Preference::ProxyAddress,
                PreferenceValue::Text(proxies[1].clone()),
            );
            let receipt = self
                .at(0)
                .update(|s, _, _| s.store.link.ask(Ask::Set(change)).settled)?;
            let result = tokio::time::timeout(Duration::from_secs(10), receipt).await??;
            let refused = !matches!(result, zephium_host::contract::Outcome::Done(_));
            observed("live proxy switch refused", refused, refused);
            0
        };
        // The proxy maps this documentation address to the fixture. Verify it
        // works first, so an address blocked by policy cannot pass the outage.
        #[cfg(target_os = "macos")]
        {
            let id = self.at(window).enter("http://192.0.2.1/state").await?;
            self.at(window)
                .wait("address reached through proxy", |s| {
                    !said(&title(s, id), "born").is_empty()
                })
                .await?;
            self.heard("address by the proxy", active, "192.0.2.1")
                .await?;
        }
        ensure!(self.told(&format!("stop?proxy={active}")).await? == "stopped");
        let failure = self.outage(window).await;
        ensure!(self.told(&format!("resume?proxy={active}")).await? == "ready");
        scene("proxy outage", failure);
        #[cfg(target_os = "macos")]
        self.set(0, Preference::ProxyAddress, &proxies[0]).await?;
        self.front(0).await?;
        self.at(0).back().await?;

        let handle = self.eyes[window].handle;
        system::close(handle, self.cx)?;
        self.gone(window, "private window closed").await?;
        let left = self.told("disk").await?;
        observed(
            "nothing left on the disk",
            left.trim() == "nothing",
            left.trim(),
        );
        Ok(())
    }

    async fn outage(&mut self, window: usize) -> Result<()> {
        #[cfg(windows)]
        let here = format!("{}broken", self.url);
        #[cfg(target_os = "macos")]
        let here = String::from("http://192.0.2.1/broken");
        for (n, at) in [(window, "private"), (0, "ordinary")] {
            self.front(n).await?;
            for (what, url) in [
                ("name", "http://broken.check.test/broken"),
                ("address", here.as_str()),
            ] {
                let label = format!("no page without the proxy {at} {what}");
                self.refused(&label, n, url).await?;
            }
        }
        self.front(window).await?;
        self.at(window).picture("31-no-proxy", None).await?;
        let direct = self.told("direct").await?;
        observed(
            "nothing sent directly",
            direct.trim() == "0",
            direct.parse::<u32>().ok(),
        );
        // The check's own site would not see a try at an address of nobody's.
        #[cfg(target_os = "macos")]
        {
            let past = self.told("past").await?;
            let [works, looks, seen] = past
                .lines()
                .filter(|name| {
                    name.len() <= 253
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
                })
                .map(|n| n.parse::<u32>())
                .collect::<Result<Vec<_>, _>>()?[..]
            else {
                anyhow::bail!("no word on connections")
            };
            observed(
                "no connection past the proxy",
                works == 1 && looks > 20 && seen == 0,
                (works, looks, seen),
            );
        }
        Ok(())
    }
}
