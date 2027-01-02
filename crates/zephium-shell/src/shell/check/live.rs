//! The search as it really is: typed into the field, answered by the engine
//! itself and drawn in the window. It asks a few things at the pace of a
//! person, from a store that is thrown away and signed in nowhere.
use super::*;
use crate::shell::field::Pick;
use zephium_canvas_model::{Camera, Point};

/// How long someone looks at one search before the next.
const PACE: u64 = 9_000;

/// What came of a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Met {
    Results,
    /// The engine first wants to know about cookies.
    Consent,
    /// The engine takes it for a robot. Nothing more is asked of it.
    Challenge,
    /// Its own page stands there instead.
    OwnPage,
    Nothing,
}

fn met(url: &str) -> Met {
    let Ok(url) = url::Url::parse(url) else {
        return Met::Nothing;
    };
    match url.host_str() {
        Some("consent.google.com") => Met::Consent,
        Some("sorry.google.com") => Met::Challenge,
        _ if url.path().starts_with("/sorry") => Met::Challenge,
        _ => Met::OwnPage,
    }
}

impl<H: Capture> Check<'_, H> {
    fn standing(&self) -> Result<Option<Met>> {
        let page = self.shell.read_with(self.cx, |s, _| match s.place {
            Place::Open(id) => s.page_state(id).filter(|p| !p.loading).map(|p| met(&p.url)),
            _ => None,
        })?;
        Ok(page)
    }

    /// Types `words` as a person does and waits for what comes of them.
    async fn look_up(&mut self, n: usize, words: &str) -> Result<Met> {
        self.host()?.borrow_mut().hold_active();
        self.update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field(words, w, cx);
        })?;
        self.pause(700).await;
        self.picture(&format!("live-{n:02}-a-field"), None).await?;
        let start = Instant::now();
        // A site that is known stands first and would open; this goes on down
        // to the search.
        self.update(|s, w, cx| {
            let mut rows = s.field.rows.iter();
            let search = rows.position(|r| matches!(r.pick, Pick::Search { .. }));
            s.field.highlight = search.unwrap_or_default();
            s.accept_field(w, cx);
        })?;
        self.came_of(n, start).await
    }

    /// Holds the search in front against another one, with the keyboard: C,
    /// the words for the other one, and Return.
    async fn compare_with(&mut self, n: usize, words: &str) -> Result<()> {
        let map = self.update(|s, _, cx| s.search.read(cx).focus())?;
        self.cx.update(|w, cx| map.focus(w, cx))?;
        self.key("c")?;
        self.pause(700).await;
        self.update(|s, w, cx| s.write_in_field(words, w, cx))?;
        self.pause(700).await;
        self.picture(&format!("live-{n:02}-g-against"), None)
            .await?;
        let start = Instant::now();
        self.update(|s, w, cx| s.accept_field(w, cx))?;
        let came = self.came_of(n, start).await?;
        println!("SEEN search {n} against {came:?}");
        let both = self.update(|s, _, cx| s.search.read(cx).is_pair())?;
        record(&format!("live search {n} compared"), both);
        self.pause(1200).await;
        self.picture(&format!("live-{n:02}-h-both"), None).await?;
        ensure!(
            came != Met::Challenge,
            "the engine asked whether this is a person"
        );
        Ok(())
    }

    /// Chooses three pages with the keyboard, opens them beside each other,
    /// comes back and keeps the answer as a note.
    async fn go_on(&mut self, n: usize) -> Result<()> {
        let map = self.update(|s, _, cx| s.search.read(cx).focus())?;
        self.cx.update(|w, cx| map.focus(w, cx))?;
        for page in 0..3 {
            self.update(|s, _, cx| s.search.update(cx, |l, cx| l.go_to_page(page, cx)))?;
            self.key("space")?;
            self.pause(200).await;
        }
        self.picture(&format!("live-{n:02}-i-chosen"), None).await?;
        self.key("enter")?;
        let open = self
            .until(30, |s, _| {
                let pages = s.beside_cards();
                pages.len() == 3 && pages.iter().all(|id| s.pages.borrow().presented(*id))
            })
            .await;
        record("live pages beside each other", open);
        self.pause(5000).await;
        self.picture(&format!("live-{n:02}-j-three"), None).await?;
        self.back().await?;
        self.pause(700).await;
        self.cx.update(|w, cx| map.focus(w, cx))?;
        self.key("n")?;
        let noted = self
            .until(10, |s, _| {
                let mut cards = s.cards().iter();
                cards.any(|c| matches!(c.kind, zephium_host::product::CardKind::Note(_)))
            })
            .await;
        record("live answer kept as a note", noted);
        self.pause(1500).await;
        self.picture(&format!("live-{n:02}-k-noted"), None).await
    }

    /// Has the steps shown that the search offers, reads two of them with
    /// nothing else on the canvas, and goes back to the pages.
    async fn how(&mut self, n: usize) -> Result<()> {
        let start = Instant::now();
        self.update(|s, _, cx| s.search.update(cx, |l, cx| l.ask_steps(cx)))?;
        let read = self.until(30, |s, cx| s.search.read(cx).has_steps()).await;
        println!("STEPS_MS {n} {}", start.elapsed().as_millis());
        record(&format!("live steps {n}"), read);
        self.until(12, |s, cx| !s.search.read(cx).awaits_steps())
            .await;
        let shown = start.elapsed().as_millis();
        let (there, all) = self.update(|s, _, cx| s.search.read(cx).steps_pictured())?;
        println!("STEPS_PICTURES {n} {there} of {all} by {shown}");
        self.pause(1500).await;
        self.picture(&format!("live-{n:02}-l-steps"), None).await?;
        if !read {
            return Ok(());
        }
        record(&format!("live pictures of steps {n}"), there == all);
        self.update(|s, _, cx| s.search.update(cx, |l, cx| l.look_alone(None, cx)))?;
        self.pause(700).await;
        self.key("space")?;
        self.pause(700).await;
        self.picture(&format!("live-{n:02}-m-one"), None).await?;
        let alone = self.update(|s, _, cx| {
            let at = s.search.read(cx).alone_at();
            at == Some(1) && s.is_lit() && !s.has_tools(cx)
        })?;
        record(&format!("live step {n} alone, with the screen on"), alone);
        self.key("escape")?;
        self.pause(300).await;
        let all = self.update(|s, _, cx| {
            let layer = s.search.read(cx);
            layer.has_steps() && !layer.is_alone() && !s.is_lit()
        })?;
        self.key("escape")?;
        self.pause(700).await;
        let left = self.update(|s, _, cx| !s.search.read(cx).has_steps())?;
        record(&format!("live steps {n} left again"), all && left);
        self.picture(&format!("live-{n:02}-n-pages"), None).await
    }

    /// A search that is there again after the app was closed, without being
    /// asked again. In between the same is looked for in a private window, and
    /// another one is left the moment it is found.
    pub(super) async fn again(&mut self, asked: &str) -> Result<()> {
        self.host()?.borrow_mut().hold_active();
        let stage = std::env::var("ZEPHIUM_CHECK_AGAIN").unwrap_or_default();
        let told = self.out.with_file_name("found.txt");
        let mut asked = asked.split('|');
        let (one, other) = (asked.next().unwrap_or_default(), asked.next());
        match &*stage {
            "first" => {
                self.finds(one).await?;
                // The last of its pictures come after the words.
                let (titles, pictures) = self.shows("live-01-d-found", 6000).await?;
                record("something was found", !titles.is_empty());
                std::fs::write(told, format!("{pictures}\n{titles}"))?;
                let before = self.windows();
                self.update(|_, w, cx| w.dispatch_action(Box::new(actions::PrivateWindow), cx))?;
                let private = self.arrives("a private window", before).await?;
                let mut cx = private.0.update(self.cx, |_, w, cx| w.to_async(cx))?;
                let mut private = self.within(&private, &mut cx).await?;
                private.finds(one).await?;
                let (titles, _) = private.shows("live-02-d-private", 6000).await?;
                record("the same was found there", !titles.is_empty());
            }
            // Only when it is named: nobody there has answered the engine yet.
            #[cfg(target_os = "macos")]
            "own" => {
                let before = self.windows();
                self.update(|_, w, cx| w.dispatch_action(Box::new(actions::PrivateWindow), cx))?;
                let private = self.arrives("a private window", before).await?;
                let mut cx = private.0.update(self.cx, |_, w, cx| w.to_async(cx))?;
                let mut private = self.within(&private, &mut cx).await?;
                private.own_page().await?;
            }
            #[cfg(target_os = "macos")]
            "asks" => self.asks_about_cookies().await?,
            "left" => {
                self.finds(other.unwrap_or(one)).await?;
                let (titles, _) = self.shows("live-01-d-found", 0).await?;
                record("something was found", !titles.is_empty());
                std::fs::write(told, format!("0\n{titles}"))?;
            }
            _ => {
                let was = std::fs::read_to_string(&told)?;
                let (had, was) = was.split_once('\n').context("nothing was found before")?;
                let has = |s: &Shell, cx: &gpui::App| {
                    let layer = s.search.read(cx);
                    let there = layer.subject().is_some_and(|all| !all.hits().is_empty());
                    there && !layer.reading() && !layer.unseen()
                };
                let start = Instant::now();
                let there = self.until(20, has).await;
                println!("SEARCH_MS 1 shown {}", start.elapsed().as_millis());
                let (titles, pictures) = self.shows("live-01-d-found", 1200).await?;
                record("what was found is there", there && titles == was);
                record("its pictures are there", pictures > 0 || had == "0");
                let asks = self.update(|s, _, _| s.store.link.feeds().searches.borrow().len())?;
                record("nothing was asked again", asks == 0);
            }
        }
        Ok(())
    }

    /// Pages of ours that ask about cookies: what is pressed there, what is
    /// left to the person, and both switches.
    #[cfg(target_os = "macos")]
    async fn asks_about_cookies(&mut self) -> Result<()> {
        use zephium_core::permissions::PageOrigin;
        use zephium_host::{contract::Ask, sites::SiteAsk};
        // What was pressed, whether anything hidden stays so, and whether the
        // page moves.
        const SAID: &str = r##"(() => {
            const asks = document.querySelector("#onetrust-consent-sdk, .fixture-consent-7, .x1a");
            const title = frames.length ? frames[0].document.title || "no frame" : document.title;
            // A script can move a page that a person can't.
            const held = [document.documentElement, document.body].some((one) => /hidden|clip/.test(getComputedStyle(one).overflowY));
            return `${location.pathname} ${title}|${!!asks?.checkVisibility()}|${!held}`;
        })()"##;
        let words = |script: String| async move {
            super::windows::words_on("127.0.0.1", &script)
                .await
                .unwrap_or_default()
        };
        self.host()?.borrow_mut().hold_active();
        let port = std::env::var("ZEPHIUM_CHECK_PORT")?;
        let root = format!("http://127.0.0.1:{port}");
        self.enter(&format!("{root}/asks/none")).await?;
        self.pause(4000).await;
        let mut said = std::collections::BTreeMap::new();
        for kind in [
            "plain", "late", "unnamed", "framed", "floating", "product", "pay", "settings", "form",
            "other", "invited", "order", "friend", "mail", "terms", "app", "menu", "holding",
            "held",
        ] {
            words(format!("location.href = '/asks/{kind}'; ''")).await;
            self.pause(3500).await;
            let now = words(SAID.to_owned()).await;
            println!("SEEN asks {now}");
            said.insert(kind, now);
        }
        let is = |kind: &str, end: &str| said[kind] == format!("/asks/{kind} {end}");
        let refused = ["plain", "late", "unnamed", "framed"];
        // Without a plain refusal it is only out of sight, or left.
        let others = is("product", "I do not agree|false|true")
            && is("floating", "nothing|false|true")
            && is("settings", "nothing|false|true")
            && is("holding", "nothing|true|false")
            && is("pay", "nothing|true|true")
            && is("form", "nothing|true|true");
        let left = [
            "pay", "settings", "form", "other", "invited", "order", "friend", "mail", "terms",
        ];
        record(
            "only a plain question is refused",
            refused.iter().all(|k| said[k].contains(" Reject all|"))
                && others
                && left.iter().all(|k| said[k].contains(" nothing|"))
                && is("app", "nothing|false|false"),
        );
        record("a held page moves again", is("held", "nothing|false|true"));
        let origin = PageOrigin::from_url(&url::Url::parse(&root)?)?;
        let asked = |s: &Shell| {
            let view = s.everyday.view.as_ref();
            view.is_some_and(|v| v.sites.value.origin.is_some())
        };
        let inspect = Ask::Site(SiteAsk::Inspect(origin.clone()));
        self.update(|s, _, _| s.enqueue(inspect))?;
        ensure!(
            self.until(5, |s, _| asked(s)).await,
            "the site is not known"
        );
        for (name, refuse, here) in [
            ("one site may ask", false, true),
            ("one site may not", true, true),
            ("every site may ask", false, false),
            ("and no site again", true, false),
        ] {
            let origin = origin.clone();
            self.update(|s, _, cx| {
                if here {
                    // The page comes again by itself.
                    s.say_no_on_site(origin, refuse, cx);
                } else {
                    s.enqueue(Ask::Site(SiteAsk::Cookies(refuse)));
                }
            })?;
            let start = Instant::now();
            let wanted = format!("nothing|{}|{refuse}", !refuse);
            let (mut now, mut settled) = (String::new(), false);
            while !settled && start.elapsed() < Duration::from_secs(8) {
                self.pause(250).await;
                if !here && start.elapsed() > Duration::from_secs(2) {
                    words("location.reload(); ''".into()).await;
                    self.pause(1500).await;
                }
                now = words(SAID.to_owned()).await;
                settled = now.ends_with(&wanted);
            }
            println!("SEEN {name} {} {now}", start.elapsed().as_millis());
            record(name, settled);
        }
        // The first page of a view is covered like the next ones. Under a name
        // of its own, or the tab before it would answer.
        self.enter(&format!("http://localhost:{port}/asks/app"))
            .await?;
        self.pause(3500).await;
        let first = super::windows::words_on("localhost", SAID)
            .await
            .unwrap_or_default();
        println!("SEEN first page {first}");
        record(
            "a page in a tab of its own is covered",
            first == "/asks/app nothing|false|false",
        );
        self.picture("live-03-a-page", None).await?;
        self.update(|s, _, cx| s.show_settings(places::SettingsGroup::Privacy, cx))?;
        self.pause(700).await;
        self.picture("live-03-b-privacy", None).await?;
        Ok(())
    }

    /// The engine's own page, opened as one where nobody was before. It asks
    /// there as well.
    #[cfg(target_os = "macos")]
    async fn own_page(&mut self) -> Result<()> {
        // What can be seen of its question, how many there are, the answer.
        const ASKED: &str = r##"(() => {
            const all = [...document.querySelectorAll("#xe7COe, [role=dialog], dialog[open]")];
            const there = all.filter((el) => el.checkVisibility());
            const seen = there.filter((el) => el.checkVisibility({ opacityProperty: true }));
            const given = /(?:^|; )SOCS=(.{0,4})/.exec(document.cookie)?.[1];
            return `${seen.length} ${there.length} ${given ?? "-"}`;
        })()"##;
        self.host()?.borrow_mut().hold_active();
        // Nobody is asked anything before a page is seen to come up here.
        let port = std::env::var("ZEPHIUM_CHECK_PORT")?;
        self.enter(&format!("http://127.0.0.1:{port}/")).await?;
        self.update(|s, _, cx| {
            s.open_page("https://www.google.com/".into(), Origin::Field);
            cx.notify();
        })?;
        let start = Instant::now();
        let (mut said, mut seen) = (String::new(), false);
        while start.elapsed() < Duration::from_secs(8) {
            if let Some(now) = super::windows::words_on("www.google.com", ASKED).await
                && now != said
            {
                println!("SEEN own page {} {now}", start.elapsed().as_millis());
                seen |= !now.starts_with("0 ");
                said = now;
            }
            self.pause(50).await;
        }
        self.picture("live-02-a-own", None).await?;
        // It notes CAES for "Reject all" and CAIS for "Accept all".
        record(
            "its own page shows no question",
            !seen && said.starts_with("0 0 ") && !said.ends_with("CAIS"),
        );
        Ok(())
    }

    async fn finds(&mut self, words: &str) -> Result<()> {
        let mut came = self.look_up(1, words).await?;
        record(
            "no question about cookies",
            !matches!(came, Met::Consent | Met::OwnPage),
        );
        if matches!(came, Met::Consent | Met::OwnPage) {
            self.pause(1500).await;
            ensure!(reject_all(), "the engine's page is not there");
            self.until(20, |s, _| s.place == Place::Canvas).await;
            came = self.came_of(1, Instant::now()).await?;
        }
        println!("SEEN search {came:?}");
        ensure!(came == Met::Results, "nothing was found");
        Ok(())
    }

    /// The first titles of what was found, and how many pictures it has, a
    /// while later.
    async fn shows(&mut self, name: &str, later: u64) -> Result<(String, usize)> {
        self.pause(later).await;
        let (titles, pictures) = self.update(|s, _, cx| {
            let layer = s.search.read(cx);
            let hits = layer.subject().map(|all| all.hits()).unwrap_or_default();
            let titles = hits.iter().map(|hit| hit.first.item.title.as_str());
            // Its films are not kept, and come after the first pages.
            let titles = titles.take(3).collect::<Vec<_>>().join("\n");
            let pictures = layer.lend().map(|lent| lent.pictures());
            let pictures = pictures.map_or(0, |all| crate::shell::search::how_many_show(&all));
            (titles, pictures)
        })?;
        println!("SEEN {pictures} pictures");
        if later > 0 {
            self.picture(name, None).await?;
        }
        Ok((titles, pictures))
    }

    async fn came_of(&mut self, n: usize, start: Instant) -> Result<Met> {
        while start.elapsed() < Duration::from_secs(20) {
            if let Some(first) = self.update(|s, _, cx| s.search.read(cx).first_results)? {
                let first = first.duration_since(start).as_millis();
                println!("SEARCH_MS {n} first {first}");
                self.until(20, |s, cx| {
                    let layer = s.search.read(cx);
                    s.map_ended() && !layer.reading()
                })
                .await;
                if let Some(end) = self.update(|s, _, cx| s.search.read(cx).finished_map)? {
                    let end = end.duration_since(start).as_millis();
                    println!("SEARCH_MS {n} complete {end}");
                }
                return Ok(Met::Results);
            }
            if let Some(met) = self.standing()? {
                return Ok(met);
            }
            self.pause(50).await;
        }
        Ok(Met::Nothing)
    }

    pub(super) async fn live(&mut self, asked: &str) -> Result<()> {
        self.fresh().await?;
        let mut beside = false;
        for (i, words) in asked.split('|').enumerate() {
            let n = i + 1;
            if i > 0 {
                self.pause(PACE).await;
            }
            // "one + another" holds the two against each other.
            let (words, other) = match words.split_once(" + ") {
                Some((words, other)) => (words, Some(other)),
                None => (words, None),
            };
            // "one > images" has all of them shown, and one of them opened.
            let (words, wall) = match words.split_once(" > ") {
                Some((words, wall)) => (words, Some(wall)),
                None => (words, None),
            };
            // "-words" are such that nobody wrote.
            let (words, meant) = match words.strip_prefix('-') {
                Some(words) => (words, Met::Nothing),
                None => (words, Met::Results),
            };
            let mut came = self.look_up(n, words).await?;
            // It asks about cookies on a page of its own or over the results,
            // and only once.
            if i == 0 && matches!(came, Met::Consent | Met::OwnPage) {
                self.pause(1500).await;
                self.picture(&format!("live-{n:02}-b-asked"), None).await?;
                ensure!(reject_all(), "the engine's page is not there");
                // The search goes on by itself.
                let start = Instant::now();
                let on = self.until(20, |s, _| s.place == Place::Canvas).await;
                println!(
                    "SEARCH_MS {n} after the answer {}",
                    start.elapsed().as_millis()
                );
                record("live search goes on after the answer", on);
                came = self.came_of(n, start).await?;
            }
            println!("SEEN search {n} {came:?}");
            record(&format!("live search {n}"), came == meant);
            self.pause(1200).await;
            // What the pages that stand large share comes after their words.
            self.until(8, |s, cx| !s.search.read(cx).reading()).await;
            let shared = self.update(|s, _, cx| s.search.read(cx).shared_pictures())?;
            println!("SEEN search {n} shared pictures {shared}");
            self.picture(&format!("live-{n:02}-d-found"), None).await?;
            match came {
                Met::Results => {}
                Met::Challenge => anyhow::bail!("the engine asked whether this is a person"),
                // The others would come to the same end.
                _ if i == 0 => anyhow::bail!("the first search was not answered here"),
                _ => {
                    if self.update(|s, _, _| s.place != Place::Canvas)? {
                        self.back().await?;
                    }
                    continue;
                }
            }
            if let Some(wall) = wall {
                self.wall(n, wall).await?;
                continue;
            }
            // What does not fit in the window stands further down.
            let further = self.update(|s, _, cx| {
                let canvas = s.canvas.read(cx);
                let (camera, view) = (canvas.camera(), canvas.viewport());
                let end = s.search.read(cx).bounds()?.end().y;
                let low = camera.center.y + view.size.y / 2. / camera.zoom();
                (end > low + 40.).then(|| {
                    let down = (end - low + 60.).min(view.size.y * 0.8 / camera.zoom());
                    let center = Point::new(camera.center.x, camera.center.y + down);
                    Camera::new(center, camera.zoom())
                })
            })?;
            if let Some(further) = further {
                self.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.glide(further, cx)))?;
                self.pause(1200).await;
                self.picture(&format!("live-{n:02}-e-further"), None)
                    .await?;
            }
            if self.update(|s, _, cx| s.search.read(cx).offers_steps())? {
                self.how(n).await?;
            }
            let pages = self.update(|s, _, cx| s.search.read(cx).spoken_pages())?;
            if let Some(other) = other {
                self.pause(PACE).await;
                self.compare_with(n, other).await?;
            } else if !beside && pages.len() > 2 {
                beside = true;
                self.first_page(n).await?;
                self.go_on(n).await?;
            }
        }
        Ok(())
    }

    /// Shows all pictures or videos of what was found, opens the page of one
    /// with the keyboard, and goes back one step at a time.
    async fn wall(&mut self, n: usize, wall: &str) -> Result<()> {
        use zephium_search::form::Grow;
        let of = match wall {
            "videos" => Grow::Videos,
            _ => Grow::Images,
        };
        let map = self.update(|s, _, cx| s.search.read(cx).focus())?;
        self.cx.update(|w, cx| map.focus(w, cx))?;
        let start = Instant::now();
        let first = self.update(|s, _, cx| {
            s.search.update(cx, |l, cx| l.grow(of, cx));
            s.search.read(cx).wall_state().map(|(_, count)| count)
        })?;
        self.pause(450).await;
        self.picture(&format!("live-{n:02}-o-{wall}-first"), None)
            .await?;
        self.until(20, |s, cx| s.search.read(cx).wall_came().is_some())
            .await;
        let came = self.update(|s, _, cx| s.search.read(cx).wall_came())?;
        println!("WALL_MS {n} {}", start.elapsed().as_millis());
        self.pause(2500).await;
        let all = self.update(|s, _, cx| s.search.read(cx).wall_state())?;
        let all = all.map(|(_, count)| count);
        println!("SEEN search {n} {wall} {first:?} and then {all:?}, {came:?}");
        record(&format!("live {wall} of search {n}"), came == Some(true));
        self.picture(&format!("live-{n:02}-p-{wall}"), None).await?;
        self.key("down")?;
        self.key("down")?;
        if of == Grow::Images {
            self.key("enter")?;
            self.pause(2500).await;
            self.picture(&format!("live-{n:02}-q-{wall}-large"), None)
                .await?;
        }
        self.key("enter")?;
        let opened = self
            .until(20, |s, _| {
                let page = s.board.borrow().in_use;
                page.is_some_and(|id| s.pages.borrow().presented(id))
            })
            .await;
        record(&format!("live page of the {wall} {n}"), opened);
        self.pause(3000).await;
        self.picture(&format!("live-{n:02}-r-{wall}-page"), None)
            .await?;
        self.update(|s, w, cx| s.command(Command::Close, w, cx))?;
        self.pause(1200).await;
        let back = self.update(|s, _, cx| s.search.read(cx).is_spread())?;
        self.picture(&format!("live-{n:02}-s-{wall}-back"), None)
            .await?;
        for _ in 0..2 {
            self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
            self.pause(900).await;
        }
        let gone = self.update(|s, _, cx| s.search.read(cx).wall_state().is_none())?;
        record(&format!("live {wall} {n} left again"), back && gone);
        self.picture(&format!("live-{n:02}-t-{wall}-closed"), None)
            .await
    }

    /// Opens the first page of the list beside it, as a word to it does.
    async fn first_page(&mut self, n: usize) -> Result<()> {
        let there = self.update(|s, _, cx| {
            s.search.update(cx, |l, cx| {
                let pages = l.spoken_pages();
                l.spoken_result(1, &pages, cx)
            })
        })?;
        ensure!(there, "there is no page in the list");
        let opened = self
            .until(20, |s, _| {
                let page = s.board.borrow().in_use;
                page.is_some_and(|id| s.pages.borrow().presented(id))
            })
            .await;
        record("live page beside", opened);
        self.pause(3000).await;
        self.picture(&format!("live-{n:02}-f-beside"), None).await?;
        // Without room beside the list it stands whole.
        if self.update(|s, _, _| s.place != Place::Canvas)? {
            self.back().await?;
        }
        Ok(())
    }
}

/// Presses "Reject all" where the engine asks about its own cookies, and
/// nothing else anywhere else. The question has it in the language of the
/// place it is asked from. False without a page to press it on.
#[cfg(target_os = "macos")]
fn reject_all() -> bool {
    use objc2::rc::Retained;
    use objc2::{msg_send, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSView};
    use objc2_foundation::NSString;
    use objc2_web_kit::WKWebView;

    const PRESS: &str = r#"(() => {
        const asked = location.origin === "https://consent.google.com" ? document
            : location.origin === "https://www.google.com"
                ? document.querySelector('#xe7COe[role="dialog"][aria-modal="true"]') : null;
        if (!asked) return;
        const all = [...asked.querySelectorAll("button, input[type=submit]")];
        const said = (el) => (el.value || el.textContent || "").trim();
        const no = ["Reject all", "Odrzuć wszystko", "Tout refuser", "Alle ablehnen",
            "Rechazar todo", "Rifiuta tutto"];
        all.find((el) => no.includes(said(el)))?.click();
    })()"#;

    fn asking(view: &NSView) -> Option<Retained<WKWebView>> {
        for inner in view.subviews().iter() {
            let found = match inner.downcast::<WKWebView>() {
                Ok(page) => {
                    // SAFETY: a live view on the main thread, and a selector
                    // with this signature.
                    let url: Option<Retained<objc2_foundation::NSURL>> =
                        unsafe { msg_send![&*page, URL] };
                    let host = url.and_then(|url| url.host()).map(|host| host.to_string());
                    (matches!(
                        host.as_deref(),
                        Some("consent.google.com" | "www.google.com")
                    ) && !page.isHiddenOrHasHiddenAncestor())
                    .then_some(page)
                }
                Err(inner) => asking(&inner),
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let windows = NSApplication::sharedApplication(main).windows();
    let mut views = windows.iter().filter_map(|window| window.contentView());
    let Some(page) = views.find_map(|view| asking(&view)) else {
        return false;
    };
    let none: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: as above. The answer is not waited for.
    unsafe {
        let () = msg_send![&*page, evaluateJavaScript: &*NSString::from_str(PRESS), completionHandler: none];
    }
    true
}

#[cfg(not(target_os = "macos"))]
fn reject_all() -> bool {
    false
}

#[test]
fn a_page_of_the_engine_is_told_by_its_address() {
    for (url, want) in [
        ("https://consent.google.com/ml?continue=x", Met::Consent),
        (
            "https://www.google.com/sorry/index?continue=x",
            Met::Challenge,
        ),
        ("https://www.google.com/search?q=x", Met::OwnPage),
        ("no address", Met::Nothing),
    ] {
        assert_eq!(met(url), want, "{url}");
    }
}
