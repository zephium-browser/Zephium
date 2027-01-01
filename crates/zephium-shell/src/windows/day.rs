//! The supervisor owns the clock and the local site. Only the window knows
//! which cards it drew and when it presented them.
use super::*;
use anyhow::{ensure, Context as _};
use gpui::{point, AsyncWindowContext, ScrollDelta, ScrollEvent};
use serde_json::{json, Value};
use std::io::{BufRead as _, Read as _};
use zephium_canvas::model::{Camera, Rect};
use zephium_canvas::{Canvas, Intent};
use zephium_host::contract::{Ask, Feeds, Outcome};
use zephium_shell::model::{CardId, WorkspaceId};
use zephium_shell::{search, Command};

pub(super) fn asked() -> bool {
    zephium_shell::check::windows::asked()
        && flags().any(|a| a == "--temporary")
        && std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("day")
        && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("day")
}

pub(super) fn start(desktop: &Desktop, product: &Product, cx: &mut gpui::App) -> Result<()> {
    let port: u16 = std::env::var("ZEPHIUM_CHECK_PORT")?.parse()?;
    let site = format!("http://127.0.0.1:{port}");
    ensure!(port != 0 && std::env::var("ZEPHIUM_SEARCH_ORIGIN")? == site);
    ensure!(product.link.temporary && product.link.current().canvas.cards.is_empty());
    let first = product.link.current().canvas.workspace.id;
    let feeds = product.link.feeds().clone();
    let create = zephium_shell::model::Intent::CreateWorkspace("Coast".into());
    let made = product.link.ask(Ask::Edit(create));
    let found = Rc::new(RefCell::new(None));
    let capture = found.clone();
    let watch = cx.observe_new::<Canvas>(move |_, _, cx| {
        capture.replace(Some(cx.weak_entity()));
    });
    let owner = desktop.clone();
    cx.spawn(async move |cx| {
        let _watch = watch;
        let result = async {
            let Outcome::Done(done) = made.settled.await? else {
                anyhow::bail!("workspace");
            };
            let second = done.workspace.context("workspace")?;
            ensure!(first != second);
            let mut day = Day {
                owner,
                site,
                found,
                feeds: Some(feeds),
                rooms: [first, second],
                cards: Vec::new(),
                searches: 0,
            };
            day.run(cx).await
        }
        .await;
        if let Err(error) = &result {
            println!("FAIL day {error:#}");
        }
        cx.update(zephium_shell::request_quit);
    })
    .detach();
    Ok(())
}

struct Day {
    owner: Desktop,
    site: String,
    found: Rc<RefCell<Option<WeakEntity<Canvas>>>>,
    feeds: Option<Feeds>,
    rooms: [WorkspaceId; 2],
    cards: Vec<CardId>,
    searches: usize,
}

#[cfg(windows)]
fn process_heap() -> Option<(usize, usize)> {
    use ::windows::core::{s, w, BOOL};
    use ::windows::Win32::Foundation::HANDLE;
    use ::windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use ::windows::Win32::System::Memory::{GetProcessHeap, HEAP_SUMMARY};

    let mut summary = HEAP_SUMMARY {
        cb: size_of::<HEAP_SUMMARY>() as u32,
        ..Default::default()
    };
    // SAFETY: the process heap and system module stay live. Older systems
    // may lack this entry point.
    unsafe {
        let module = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let address = GetProcAddress(module, s!("HeapSummary"))?;
        let read: unsafe extern "system" fn(HANDLE, u32, *mut HEAP_SUMMARY) -> BOOL =
            std::mem::transmute(address);
        read(GetProcessHeap().ok()?, 0, &mut summary)
            .as_bool()
            .then_some((summary.cbAllocated, summary.cbCommitted))
    }
}

#[cfg(windows)]
fn shared_storage(cx: &gpui::App, state: &mut Value) {
    use ::windows::core::w;
    use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;

    if let Some((allocated, committed)) = process_heap() {
        state["heap_allocated_bytes"] = json!(allocated);
        state["heap_committed_bytes"] = json!(committed);
    }
    // SAFETY: query loaded modules only. No handle is kept.
    unsafe {
        state["loader_loaded"] =
            json!(u8::from(GetModuleHandleW(w!("WebView2Loader.dll")).is_ok()));
        state["runtime_loaded"] = json!(u8::from(
            GetModuleHandleW(w!("EmbeddedBrowserWebView.dll")).is_ok()
        ));
    }
    let (mut cache, mut peak) = (0, 0);
    // SAFETY: both process counters need no connection. Keep the high-water mark.
    unsafe {
        use rusqlite::ffi;
        state["sqlite_bytes"] = json!(ffi::sqlite3_memory_used());
        if ffi::sqlite3_status64(
            ffi::SQLITE_STATUS_PAGECACHE_OVERFLOW,
            &mut cache,
            &mut peak,
            0,
        ) == ffi::SQLITE_OK
        {
            state["sqlite_page_heap_bytes"] = json!(cache);
        }
    }
    let (arena, bounds, wrappers) = cx.shared_draw_storage();
    state["arena_bytes"] = json!(arena);
    state["raster_bounds"] = json!(bounds);
    state["pooled_wrappers"] = json!(wrappers);
}

impl Day {
    fn link(&self) -> Result<Link> {
        let state = self.owner.0.borrow();
        let session = state.session.as_ref().context("session")?;
        let [link] = session.windows.as_slice() else {
            anyhow::bail!("window");
        };
        ensure!(!link.private);
        Ok(link.clone())
    }

    fn canvas(&self) -> Result<Entity<Canvas>> {
        self.found
            .borrow()
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .context("canvas")
    }

    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> T,
    ) -> Result<T> {
        let link = self.link()?;
        link.handle.update(cx, |_, w, cx| {
            ensure!(
                w.is_visible() && w.is_window_active(),
                "visible={} active={}",
                w.is_visible(),
                w.is_window_active()
            );
            let app = link.app.upgrade().context("closed")?;
            let shell = app.read(cx).shell.clone();
            Ok(shell.update(cx, |s, cx| f(s, w, cx)))
        })?
    }

    async fn until<T>(
        &self,
        cx: &mut AsyncApp,
        check: impl Fn(&gpui::App) -> Result<T>,
    ) -> Result<T> {
        let start = Instant::now();
        #[cfg(windows)]
        let mut next = 1;
        loop {
            match cx.update(|cx| check(cx)) {
                Ok(value) => return Ok(value),
                Err(reason) if start.elapsed() >= Duration::from_secs(25) => return Err(reason),
                #[cfg(windows)]
                Err(reason) if start.elapsed().as_secs() >= next => {
                    // The supervisor can run out of time while the window is busy.
                    println!("WAIT day {reason}");
                    next += 2;
                }
                Err(_) => {}
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
    }

    async fn ready(&self, cx: &mut AsyncApp) -> Result<Subscription> {
        let link = self.link()?;
        let start = Instant::now();
        loop {
            let ready = link.host.borrow().core.ready();
            let (visible, active) = link
                .handle
                .update(cx, |_, w, _| (w.is_visible(), w.is_window_active()))?;
            if ready && visible && active {
                break;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(120),
                "ready={ready} visible={visible} active={active}"
            );
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        self.update(cx, |_, w, cx| {
            cx.observe_window_activation(w, |_, w, _| {
                if !w.is_window_active() {
                    println!("FAIL day foreground");
                }
            })
        })
    }

    async fn switch(&self, index: usize, cx: &mut AsyncApp) -> Result<()> {
        let room = self.rooms[index];
        self.update(cx, |s, w, cx| s.enter_workspace(room, w, cx))?;
        let link = self.link()?;
        let canvas = self.canvas()?;
        self.until(cx, |cx| {
            let view = canvas.read(cx);
            let workspace = link.host.borrow().scope().workspace == Some(room);
            #[cfg(windows)]
            {
                let app = link.app.upgrade().context("closed")?;
                let shell = app.read(cx).shell.read(cx);
                ensure!(
                    shell.over_scope().workspace == Some(room),
                    "room {index}: shell=false"
                );
            }
            let travelling = view.travelling();
            let entered = view.entered().is_some();
            let viewport = view.viewport().valid();
            ensure!(workspace && !travelling && !entered && viewport,
                "room {index}: workspace={workspace} travelling={travelling} entered={entered} viewport={viewport}");
            Ok(())
        })
        .await?;
        ensure!(
            self.update(cx, |s, _, _| s.over_scope().workspace)? == Some(room),
            "room {index}: shell=false"
        );
        Ok(())
    }

    async fn search(&mut self, cx: &mut AsyncApp) -> Result<()> {
        let words = ["coastal walks", "island ferries", "sandstone cliffs"];
        let query = *words.get(self.searches).context("search")?;
        let asked = search::Search {
            query: query.into(),
            mode: search::Mode::Everything,
        };
        self.update(cx, |s, _, cx| s.begin_search(asked.clone(), cx))?;
        // Ordinary searches can fall back to a public engine.
        let server = zephium_search::ConfiguredServer::new(&self.site)?;
        let mut request = zephium_search::Request::new(query, zephium_search::Mode::Everything);
        request.depth = zephium_search::Depth::Deeper;
        let results =
            tokio::spawn(async move { server.search_reading(request, |_| {}).await }).await?;
        #[cfg(windows)]
        let results = results
            .map_err(|_| anyhow::anyhow!("local search {}: results=false", self.searches + 1));
        let (subject, _) = results?;
        ensure!(!subject.hits().is_empty());
        self.update(cx, |s, _, cx| {
            s.search().update(cx, |layer, cx| {
                ensure!(layer.asked() == Some(&asked));
                layer.fill(None, Arc::new(subject), cx);
                layer.finish(None, cx);
                ensure!(layer.is_shown());
                anyhow::Ok(())
            })
        })??;
        self.searches += 1;
        Ok(())
    }

    async fn page(&mut self, n: usize, cx: &mut AsyncApp) -> Result<()> {
        ensure!(n <= 38);
        let url = format!("{}/page/{n}", self.site);
        let feeds = self.feeds.as_ref().context("closed")?;
        let open = zephium_shell::launcher::Deed::Go(zephium_find::What::Page(url.clone()));
        self.update(cx, |s, w, cx| {
            let _ = s.over_act(open, w, cx);
        })?;
        let link = self.link()?;
        let canvas = self.canvas()?;
        let title = format!("Ready {n}");
        let id = self
            .until(cx, |cx| {
                let front = feeds.canvas.borrow().front();
                let c = canvas.read(cx);
                let entered = front.is_some_and(|id| c.entered() == Some(card_key(id)));
                let travelling = c.travelling();
                let ready = page_ready(&link, feeds, front, &url, &title);
                if let Some(id) = front
                    && entered
                    && !travelling
                    && ready.is_ok()
                {
                    return Ok(id);
                }
                let status = ready.err().unwrap_or_else(|| "ready=true".into());
                anyhow::bail!(
                    "page {}: front={} entered={entered} travelling={travelling} {status}",
                    n + 1,
                    front.is_some()
                )
            })
            .await?;
        ensure!(!self.cards.contains(&id));
        self.cards.push(id);
        Ok(())
    }

    async fn leave(&self, cx: &mut AsyncApp) -> Result<()> {
        let canvas = self.canvas()?;
        self.update(cx, |s, w, cx| s.command(Command::Escape, w, cx))?;
        self.until(cx, |cx| {
            let c = canvas.read(cx);
            let entered = c.entered().is_some();
            let travelling = c.travelling();
            let opening = c.opening();
            ensure!(
                !entered && !travelling && opening == 0.,
                "leave: entered={entered} travelling={travelling} opening={opening}"
            );
            Ok(())
        })
        .await
    }

    #[cfg(windows)]
    async fn beside(&mut self, cx: &mut AsyncApp) -> Result<()> {
        ensure!(self.searches == 1 && self.cards.is_empty());
        let canvas = self.canvas()?;
        let layer = self.update(cx, |s, _, _| s.search())?;
        let (search, size) = self
            .until(cx, |cx| {
                let search = layer.read(cx);
                let reading = search.reading();
                let first = search.first_view().filter(|r| r.valid());
                let travelling = canvas.read(cx).travelling();
                if let Some(first) = first
                    && !reading
                    && !travelling
                {
                    return Ok((first, canvas.read(cx).viewport().size));
                }
                anyhow::bail!(
                    "search: laid={} reading={reading} travelling={travelling}",
                    first.is_some()
                )
            })
            .await?;
        let url = format!("{}/page/0", self.site);
        let open = zephium_shell::launcher::Deed::Behind(url.clone());
        let saved = self
            .update(cx, |s, w, cx| s.over_act(open, w, cx))?
            .context("no page request")?;
        println!("WAIT day beside: saved=false");
        ensure!(saved.await, "page not saved");
        let feeds = self.feeds.as_ref().context("closed")?;
        let id = self
            .until(cx, |cx| {
                let id = feeds
                    .canvas
                    .borrow()
                    .addresses
                    .iter()
                    .find_map(|(&id, a)| (a == &url).then_some(id))
                    .context("beside: saved=true address=false")?;
                ensure!(
                    canvas.read(cx).shown(card_key(id)).is_some(),
                    "beside: saved=true placed=false"
                );
                Ok(id)
            })
            .await?;
        // Leave the start of the search in view to the right of the page.
        let room = size.scaled(1. / 0.65);
        let left = search.origin.x - room.x * 0.6;
        let top = search.origin.y - room.y * 0.12;
        let card = Rect::new(
            (left + room.x * 0.04).round(),
            search.origin.y.round(),
            (room.x * 0.51).round(),
            (room.y * 0.76).round(),
        );
        let camera = Camera::new(Rect::new(left, top, room.x, room.y).center(), 0.65);
        canvas.update(cx, |_, cx| {
            cx.emit(Intent::Place(vec![(card_key(id), card)]))
        });
        self.until(cx, |cx| {
            ensure!(
                canvas.read(cx).shown(card_key(id)) == Some(card),
                "beside: moved=false"
            );
            Ok(())
        })
        .await?;
        canvas.update(cx, |c, cx| c.set_camera(camera, cx));
        self.cards.push(id);
        Ok(())
    }

    #[cfg(windows)]
    async fn targets(&self, cx: &mut AsyncApp) -> Result<Value> {
        let [id] = self.cards.as_slice() else {
            anyhow::bail!("expected one page")
        };
        let canvas = self.canvas()?;
        let link = self.link()?;
        let feeds = self.feeds.as_ref().context("closed")?;
        let url = format!("{}/page/0", self.site);
        let layer = self.update(cx, |s, _, _| s.search())?;
        let card = self
            .until(cx, |cx| {
                let c = canvas.read(cx);
                let view = c.viewport();
                let project = |r| c.camera().project(r, view);
                let card = project(c.shown(card_key(*id)).context("beside: card=false")?);
                let search = layer.read(cx);
                let beside = search.first_view().map(project).is_some_and(|r| {
                    r.overlaps(view) && !r.overlaps(card) && r.origin.y >= view.origin.y
                });
                let shown = search.is_shown();
                let reading = search.reading();
                let whole = inside(card, view);
                let entered = c.entered().is_some();
                let travelling = c.travelling();
                let ready = page_ready(&link, feeds, Some(*id), &url, "Ready 0");
                if beside && shown && !reading && whole && !entered && !travelling && ready.is_ok()
                {
                    return Ok(card);
                }
                let status = ready.err().unwrap_or_else(|| "ready=true".into());
                anyhow::bail!(
                    "beside={beside} search={shown} reading={reading} whole={whole} \
                     entered={entered} travelling={travelling} {status}"
                )
            })
            .await?;
        self.update(cx, |s, w, _| {
            ensure!(s.window_state().3.is_none(), "beside: open=true");
            let at = |x: f32| {
                let p = card.origin.x + card.size.x * x;
                [
                    (p * w.scale_factor()).round() as i32,
                    (card.center().y * w.scale_factor()).round() as i32,
                ]
            };
            anyhow::Ok(json!({"link": at(0.25), "field": at(0.75), "window": link.hwnd}))
        })?
    }

    async fn arrange(&self, start: usize, cx: &mut AsyncApp) -> Result<()> {
        ensure!(self.cards.len() == start + 8);
        let canvas = self.canvas()?;
        let size = cx.update(|cx| canvas.read(cx).viewport().size);
        let (w, h) = (size.x * 2., size.y * 2.);
        // Two readable pages across the top. Six pictures beneath them.
        let places: Vec<_> = self.cards[start..]
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let (x, y, wide, high) = if i < 2 {
                    if cfg!(windows) {
                        (0.025 + i as f32 * 0.5, 0.023, 0.45, 0.557)
                    } else {
                        (0.02 + i as f32 * 0.5, 0., 0.46, 0.58)
                    }
                } else {
                    let k = i - 2;
                    (
                        0.02 + (k % 3) as f32 * 0.33,
                        0.6 + (k / 3) as f32 * 0.2,
                        0.30,
                        0.18,
                    )
                };
                let rect = Rect::new(
                    (x * w).round(),
                    (y * h).round(),
                    (wide * w).round(),
                    (high * h).round(),
                );
                (card_key(id), rect)
            })
            .collect();
        canvas.update(cx, |_, cx| cx.emit(Intent::Place(places.clone())));
        self.until(cx, |cx| {
            let c = canvas.read(cx);
            let placed = places
                .iter()
                .filter(|&&(key, rect)| c.shown(key) == Some(rect))
                .count();
            ensure!(
                placed == places.len(),
                "arrange: placed={placed}/{}",
                places.len()
            );
            Ok(())
        })
        .await?;
        canvas.update(cx, |c, cx| c.set_camera(Camera::new(size, 0.5), cx));
        let link = self.link()?;
        self.until(cx, |cx| {
            let c = canvas.read(cx);
            let travelling = c.travelling();
            let seen = board(&link, c, &self.cards[start..]);
            ensure!(
                !travelling && seen.ready(),
                "arrange: travelling={travelling} {seen}"
            );
            Ok(())
        })
        .await
    }

    fn state(&self, cx: &mut AsyncApp) -> Result<Value> {
        let link = self.link()?;
        let mut state = json!({"pages_opened": self.cards.len()});
        let here = self.update(cx, |s, _window, _cx| {
            #[cfg(windows)]
            {
                shared_storage(_cx, &mut state);
                for (key, value) in s.measured_canvas_storage(_cx) {
                    state[key] = json!(value);
                }
                _window.measure_draw_storage(|key, value| state[key] = json!(value));
                if let Some((portals, masks, bytes)) =
                    zephium_page_surface::Surface::measured_composition(_window)
                {
                    state["page_portals"] = json!(portals);
                    state["mask_devices"] = json!(masks);
                    state["mask_surface_bytes"] = json!(bytes);
                }
                let (images, glyphs) = _window.atlas_texture_bytes();
                let pictures: usize = self
                    .cards
                    .iter()
                    .filter_map(|&id| s.over_picture(id))
                    .map(|image| image.as_bytes(0).map_or(0, <[u8]>::len))
                    .sum();
                state["atlas_image_bytes"] = json!(images);
                state["atlas_glyph_bytes"] = json!(glyphs);
                state["page_picture_bytes"] = json!(pictures);
            }
            self.cards
                .iter()
                .filter(|&&id| s.over_found(id).is_some())
                .count()
        })?;
        if let Some(feeds) = &self.feeds {
            #[cfg(windows)]
            {
                state["pending_writes"] = json!(feeds.pending.borrow().entries.len());
            }
            let view = feeds.canvas.borrow();
            let pages = view
                .cards
                .iter()
                .filter(|c| view.addresses.contains_key(&c.id))
                .count();
            ensure!(pages == here, "state: pages={pages} here={here}");
        }
        let host = link.host.borrow();
        let resident = self.cards.iter().filter(|&&id| host.has_page(id)).count();
        let pages = link.pages.borrow();
        let live = self.cards.iter().filter(|&&id| pages.presented(id)).count();
        #[cfg(target_os = "macos")]
        let renderers = pages.day_renderers();
        #[cfg(windows)]
        let renderers = Vec::<i32>::new();
        state["cards_here"] = json!(here);
        state["resident"] = json!(resident);
        state["presented"] = json!(live);
        state["renderers"] = json!(renderers);
        #[cfg(windows)]
        {
            let (queued, bytes) = host.measured_captures();
            state["picture_events"] = json!(queued);
            state["capture_bytes"] = json!(bytes);
        }
        #[cfg(windows)]
        if let Some(resources) = host.engine.measured_resources() {
            for (key, value) in resources {
                state[key] = json!(value);
            }
        }
        Ok(state)
    }

    #[cfg(windows)]
    async fn renderers(&self, cx: &mut AsyncApp) -> Result<Value> {
        use futures_util::future::{select, Either};

        let link = self.link()?;
        let (send, receive) = tokio::sync::oneshot::channel();
        let started = link
            .host
            .borrow()
            .measured_renderers(&self.cards, move |rows| {
                let _ = send.send(rows);
            });
        if started {
            let timeout = cx.background_executor().timer(Duration::from_secs(2));
            if let Either::Left((Ok(rows), _)) = select(receive, std::pin::pin!(timeout)).await {
                ensure!(rows.len() <= 128, "renderer count");
                return Ok(json!(rows));
            }
        }
        Ok(Value::Null)
    }

    #[cfg(windows)]
    fn rest(&self) -> Result<Value> {
        let link = self.link()?;
        let host = link.host.borrow();
        let pages = link.pages.borrow();
        let mut sleep = Vec::new();
        for (index, &id) in self.cards.iter().enumerate() {
            if host.has_page(id) {
                let sample = host.measured_sleep(id);
                let s = sample.as_ref();
                // Compare the two last canvas pages even when both report sleep.
                let canvas_pair =
                    matches!(index, 36 | 37) || (self.cards.len() <= 9 && matches!(index, 6 | 7));
                if let Some(sample) = s
                    && (sample.suspended != Some(true) || canvas_pair)
                {
                    // Keep even a full ring within the reader's line limit.
                    for events in sample.trace.chunks(32) {
                        println!("TRACE day {}", json!([index, events]));
                    }
                }
                sleep.push((
                    index,
                    s.map_or("unknown", |s| s.state),
                    s.and_then(|s| s.suspended),
                    s.and_then(|s| s.retry_seconds),
                    s.and_then(|s| s.visible),
                    s.and_then(|s| s.visible_before_try),
                    s.and_then(|s| s.last_try),
                    s.and_then(|s| s.last_show),
                    s.and_then(|s| s.capture),
                ));
            }
        }
        let live = self.cards.iter().filter(|&&id| pages.presented(id)).count();
        Ok(json!({"resident": sleep.len(), "presented": live, "sleep": sleep}))
    }

    async fn close(&mut self, cx: &mut AsyncApp) -> Result<()> {
        drop(self.feeds.take());
        let id = self.link()?.handle;
        ensure!(cx.update(|cx| self.owner.request_close(id, cx)));
        self.until(cx, |cx| {
            let state = self.owner.0.borrow();
            let s = state.session.as_ref().context("close: session=false")?;
            #[cfg(windows)]
            let tray = s.ready.as_ref().is_some_and(ready::Ready::icon_visible);
            #[cfg(not(windows))]
            let tray = true;
            let windows = s.windows.len();
            let retiring = s.retiring.len();
            let clean = s.clean;
            let open = cx.windows().contains(&id);
            ensure!(tray && windows == 0 && retiring == 0 && clean && !open,
                "close: tray={tray} windows={windows} retiring={retiring} clean={clean} open={open}");
            Ok(())
        })
        .await
    }

    async fn run(&mut self, cx: &mut AsyncApp) -> Result<()> {
        let (tx, rx) = async_channel::bounded(2);
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().take(4096).lines() {
                let Ok(word) = line else { break };
                if tx.send_blocking(word).is_err() {
                    break;
                }
            }
        });
        let mut guard = Some(self.ready(cx).await?);
        #[cfg(windows)]
        let mut opaque = false;
        self.switch(1, cx).await?;
        #[cfg(windows)]
        println!(
            "DAY ready {}",
            json!({"rest":true, "storage":true, "short_board":true, "moving":true, "trace":true})
        );
        #[cfg(not(windows))]
        println!("DAY ready");
        while let Ok(word) = rx.recv().await {
            let mut reply = json!({});
            match word.as_str() {
                // One byte per reading fits a full day in the input limit.
                #[cfg(windows)]
                "" => {
                    println!("DAY rest {}", self.rest()?);
                    continue;
                }
                "search" => self.search(cx).await?,
                #[cfg(windows)]
                "omit-previews" => {
                    ensure!(self.cards.is_empty());
                    self.link()?
                        .host
                        .borrow()
                        .engine
                        .measure_without_previews(true);
                }
                #[cfg(windows)]
                "beside" => self.beside(cx).await?,
                #[cfg(windows)]
                "targets" => reply = self.targets(cx).await?,
                #[cfg(windows)]
                "renderers" => reply = self.renderers(cx).await?,
                "first" => self.switch(0, cx).await?,
                "second" => self.switch(1, cx).await?,
                "page" => self.page(self.cards.len(), cx).await?,
                #[cfg(windows)]
                "short-page" => self.page(30 + self.cards.len(), cx).await?,
                "leave" => self.leave(cx).await?,
                "arrange" => self.arrange(30, cx).await?,
                #[cfg(windows)]
                "short-board" => self.arrange(0, cx).await?,
                "state" => reply = self.state(cx)?,
                #[cfg(windows)]
                "storage" => cx.update(|cx| shared_storage(cx, &mut reply)),
                "normal" | "no-cut" | "opaque" | "restore" => {
                    #[cfg(windows)]
                    {
                        use gpui::WindowBackgroundAppearance::{Blurred, Opaque};
                        let enabled = (word != "restore").then_some(word != "no-cut");
                        zephium_page_surface::MaterialCard::measure_field(enabled);
                        let next = word == "opaque";
                        self.update(cx, |_, w, _| {
                            if next != opaque {
                                w.set_background_appearance(if next { Opaque } else { Blurred });
                                opaque = next;
                            }
                            w.refresh();
                        })?;
                    }
                    #[cfg(not(windows))]
                    ensure!(matches!(word.as_str(), "normal" | "restore"));
                }
                "motion" => {
                    let start = if cfg!(windows) && self.cards.len() == 8 {
                        0
                    } else {
                        ensure!(self.cards.len() == 38);
                        30
                    };
                    let link = self.link()?;
                    let mut window = link.handle.update(cx, |_, w, cx| w.to_async(cx))?;
                    let cards = &self.cards[start..];
                    reply = motion(&link, &self.canvas()?, cards, &mut window).await?;
                }
                "close" => {
                    drop(guard.take());
                    self.close(cx).await?;
                }
                "reopen" => {
                    ensure!(guard.is_none());
                    self.owner.request(Request::Show(vec![]), None, cx).await;
                    guard = Some(self.ready(cx).await?);
                }
                "quit" => {
                    #[cfg(windows)]
                    self.link()?
                        .host
                        .borrow()
                        .engine
                        .measure_without_previews(false);
                    drop(guard);
                    println!("DAY quit");
                    return Ok(());
                }
                _ => anyhow::bail!("unknown step"),
            }
            println!("DAY {word} {reply}");
        }
        anyhow::bail!("missing quit")
    }
}

fn card_key(id: CardId) -> u128 {
    u128::from_be_bytes(id.bytes())
}

fn page_ready(
    link: &Link,
    feeds: &Feeds,
    id: Option<CardId>,
    url: &str,
    title: &str,
) -> Result<(), String> {
    let presented = id.is_some_and(|id| link.pages.borrow().presented(id));
    let pages = feeds.pages.borrow();
    let page = id.and_then(|id| pages.cards.get(&id));
    let address = page.is_some_and(|p| p.url == url);
    let titled = page.is_some_and(|p| p.title == title);
    if presented && address && titled && page.is_some_and(|p| !p.loading && !p.failed && !p.gone) {
        return Ok(());
    }
    let state = match page {
        Some(p) => format!(
            "loading={} failed={} gone={} navigation={}",
            p.loading,
            p.failed,
            p.gone,
            p.navigation.is_some()
        ),
        None => "state=missing".into(),
    };
    let pictures = page
        .and_then(|p| p.title.strip_prefix("Pictures "))
        .and_then(|s| s.parse::<u8>().ok());
    drop(pages);
    let host = link.host.borrow();
    let view = feeds.canvas.borrow();
    let resident = view.cards.iter().filter(|c| host.has_page(c.id)).count();
    let target = view
        .addresses
        .iter()
        .find_map(|(&id, a)| (a == url).then_some(id));
    #[cfg(windows)]
    let detail = target.and_then(|id| host.resident(id)).map_or_else(
        || "target_resident=false".into(),
        |p| format!("target_resident=true {}", p.presentation_status()),
    );
    #[cfg(not(windows))]
    let detail = "";
    Err(format!(
        "target={} current={} presented={presented} address={address} title={titled} {state} \
         cards={} resident={resident} pictures={pictures:?} {detail}",
        target.is_some(),
        id.is_some() && id == target,
        view.cards.len()
    ))
}

fn inside(r: Rect, view: Rect) -> bool {
    r.origin.x >= view.origin.x
        && r.origin.y >= view.origin.y
        && r.end().x <= view.end().x
        && r.end().y <= view.end().y
}

#[derive(Default)]
struct Board {
    visible: usize,
    whole: usize,
    live: [bool; 2],
    extra: usize,
}

impl Board {
    fn ready(&self) -> bool {
        self.visible == 8
            && (!cfg!(windows) || self.whole == 2)
            && self.live == [true; 2]
            && self.extra == 0
    }
}

impl std::fmt::Display for Board {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "visible={}/8 whole={}/2 live={:?} extra={}",
            self.visible, self.whole, self.live, self.extra
        )
    }
}

fn board(link: &Link, canvas: &Canvas, ids: &[CardId]) -> Board {
    let pages = link.pages.borrow();
    let view = canvas.viewport();
    let mut seen = Board::default();
    for (i, &id) in ids.iter().enumerate() {
        if let Some(live) = seen.live.get_mut(i) {
            *live = pages.presented(id);
        } else if pages.presented(id) {
            seen.extra += 1;
        }
        if let Some(card) = canvas.shown(card_key(id)) {
            let r = canvas.camera().project(card, view);
            seen.visible += usize::from(r.overlaps(view));
            seen.whole += usize::from(i < 2 && inside(r, view));
        }
    }
    seen
}

#[cfg(windows)]
struct Trace(bool);

#[cfg(windows)]
impl Drop for Trace {
    fn drop(&mut self) {
        if self.0 {
            gpui::set_trace_enabled(false);
        }
    }
}

#[cfg(windows)]
fn frame_counts(w: &Window) -> (u64, u64) {
    let mut draws = 0;
    let mut presents = 0;
    for group in w.frame_duration_snapshot().by_refresh_interval {
        draws += group.frames_drawn;
        presents += group.frames_on_time + group.frames_late + group.frames_unmeasured;
    }
    (draws, presents)
}

#[cfg(windows)]
fn timings(samples: &mut [Duration]) -> Value {
    samples.sort_unstable();
    let n = samples.len();
    let ms = |i: usize| samples[i].as_secs_f64() * 1000.;
    let over = |limit| n - samples.partition_point(|&d| d <= limit);
    json!({
        "count": n, "median_ms": (ms((n - 1) / 2) + ms(n / 2)) / 2.,
        "p95_ms": ms((n * 95).div_ceil(100) - 1),
        "p99_ms": ms((n * 99).div_ceil(100) - 1), "worst_ms": ms(n - 1),
        "over_16.7_ms": over(Duration::from_micros(16_700)),
        "over_33_ms": over(Duration::from_millis(33)),
    })
}

async fn motion(
    link: &Link,
    canvas: &Entity<Canvas>,
    ids: &[CardId],
    cx: &mut AsyncWindowContext,
) -> Result<Value> {
    ensure!(ids.len() == 8, "motion: cards={}/8", ids.len());
    #[cfg(windows)]
    zephium_page_surface::MaterialCard::field_intersections();
    let mut report = json!({});
    #[cfg(windows)]
    let (area, start) = cx.update(|w, cx| {
        let refresh = w.refresh_interval(cx);
        report["refresh_hz"] = json!(refresh.map(|d| d.as_secs_f64().recip().round()));
        let c = canvas.read(cx);
        (c.viewport(), c.camera())
    })?;
    #[cfg(not(windows))]
    let (before, area, start) = cx.update(|w, cx| {
        let c = canvas.read(cx);
        (w.frame_duration_snapshot(), c.viewport(), c.camera())
    })?;
    let center = area.center();
    let position = point(px(center.x), px(center.y));
    #[cfg(not(windows))]
    let mut scrolled = None;
    #[cfg(windows)]
    let _trace = Trace(gpui::set_trace_enabled(true));
    #[cfg(windows)]
    let (mut intervals, mut draws) = (Vec::new(), Vec::new());
    for zoom in [false, true] {
        let phase = if zoom { "zoom" } else { "scroll" };
        #[cfg(windows)]
        zephium_page_surface::Surface::take_placement_counts();
        // Keep the pointer in the gutter. At most 6% down or 4.1% closer.
        let amplitude = match (cfg!(windows), zoom) {
            (true, true) => 5.,
            (true, false) => area.size.y * 0.03,
            (false, true) => 8.,
            (false, false) => -area.size.y * 0.075,
        };
        #[cfg(windows)]
        let mut deadline = std::pin::pin!(cx.background_executor().timer(Duration::from_secs(20)));
        #[cfg(windows)]
        let counts = cx.update(|w, _| frame_counts(w))?;
        #[cfg(windows)]
        let mut events = gpui::FrameTimingCollector::new();
        // Both ends of an interval must be in this movement.
        #[cfg(windows)]
        let (mut previous, mut presents, mut drawn) = (None, 0_u64, 0_u64);
        let began = Instant::now();
        let mut last = 0.;
        let mut peak = 0_f32;
        let mut frames = 0;
        let mut moved = false;
        #[cfg(windows)]
        let (mut missing, mut first_miss) = (0, None);
        #[cfg(not(windows))]
        let (missing, first_miss) = (0, None::<(i32, [bool; 2])>);
        loop {
            let t = (began.elapsed().as_secs_f32() / 15.).min(1.);
            let wave = 1. - (t * std::f32::consts::TAU * 5.).cos();
            let at = amplitude * wave;
            let (tx, rx) = tokio::sync::oneshot::channel();
            cx.update(|w, cx| {
                let c = canvas.read(cx);
                let active = w.is_window_active();
                let viewport = c.viewport() == area;
                ensure!(active && viewport,
                    "{phase}: active={active} viewport={viewport} frames={frames} missing={missing}");
                if frames == 0 || !cfg!(windows) {
                    let seen = board(link, c, ids);
                    ensure!(seen.ready(), "{phase}: frames={frames} {seen}");
                }
                if zoom {
                    moved |= c.camera().zoom() > start.zoom() * 1.03;
                    peak = peak.max(c.camera().zoom() / start.zoom() - 1.);
                } else {
                    let distance = (c.camera().center.y - start.center.y).abs();
                    moved |= distance > area.size.y * 0.1;
                    peak = peak.max(distance / area.size.y);
                }
                w.dispatch_event(
                    gpui::PlatformInput::Scroll(ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.), px(at - last))),
                        modifiers: gpui::Modifiers {
                            control: zoom,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    cx,
                );
                w.on_next_frame(move |_, _| {
                    let _ = tx.send(());
                });
                anyhow::Ok(())
            })??;
            #[cfg(windows)]
            {
                use futures_util::future::{select, Either};
                match select(rx, deadline.as_mut()).await {
                    Either::Left((next, _)) => next.with_context(|| {
                        format!("{phase}: frame cancelled frames={frames} missing={missing}")
                    })?,
                    Either::Right(_) => anyhow::bail!(
                        "{phase}: next_frame=false frames={frames} missing={missing} peak={peak}"
                    ),
                }
                frames += 1;
                for event in events.collect_unseen() {
                    match event {
                        gpui::FrameEvent::Present(p) if p.window_id == link.handle.window_id() => {
                            if let Some(last) = previous.replace(p.present_end) {
                                intervals.push(p.present_end.duration_since(last));
                            }
                            presents += 1;
                        }
                        gpui::FrameEvent::Draw(d) if d.window_id == link.handle.window_id() => {
                            draws.push(d.draw_duration());
                            drawn += 1;
                        }
                        _ => {}
                    }
                }
                let (active, viewport, seen) = cx.update(|w, cx| {
                    let c = canvas.read(cx);
                    (
                        w.is_window_active(),
                        c.viewport() == area,
                        board(link, c, ids),
                    )
                })?;
                if seen.live != [true; 2] {
                    missing += 1;
                    first_miss.get_or_insert((frames, seen.live));
                }
                ensure!(active && viewport && seen.visible == 8 && seen.whole == 2 && seen.extra == 0,
                    "{phase}: active={active} viewport={viewport} frames={frames} missing={missing} {seen}");
            }
            #[cfg(not(windows))]
            {
                rx.await?;
                frames += 1;
            }
            last = at;
            if t == 1. {
                break;
            }
        }
        let need = if zoom { 0.03 } else { 0.1 };
        ensure!(moved && missing == 0,
            "{phase}: moved={moved} peak={peak} need={need} frames={frames} missing={missing} first={first_miss:?}");
        #[cfg(windows)]
        {
            // The collector can silently lose events when its buffer wraps.
            let after = cx.update(|w, _| frame_counts(w))?;
            ensure!(
                (counts.0 + drawn, counts.1 + presents) == after,
                "{phase}: dropped events draws={drawn} presents={presents} \
                 before={counts:?} after={after:?}"
            );
            ensure!(
                drawn > 0 && presents >= 2,
                "{phase}: draws={drawn} presents={presents}"
            );
            report[format!("{phase}_samples")] = json!(frames);
            report[format!("{phase}_missing")] = json!(missing);
            for (name, count) in zephium_page_surface::Surface::take_placement_counts() {
                report[format!("{phase}_{name}")] = json!(count);
            }
            if !zoom {
                report["scroll_frame"] = timings(&mut intervals);
                report["scroll_draw"] = timings(&mut draws);
            }
        }
        #[cfg(not(windows))]
        if !zoom {
            scrolled = Some(cx.update(|w, _| w.frame_duration_snapshot())?);
        }
    }
    #[cfg(not(windows))]
    let after = cx.update(|w, _| w.frame_duration_snapshot())?;
    #[cfg(not(windows))]
    let scrolled = scrolled.context("scroll")?;
    #[cfg(not(windows))]
    for (name, mut hist, prior) in [
        (
            "frame",
            after.present_interval_histogram,
            &before.present_interval_histogram,
        ),
        (
            "draw",
            after.draw_duration_histogram,
            &before.draw_duration_histogram,
        ),
        (
            "scroll_frame",
            scrolled.present_interval_histogram,
            &before.present_interval_histogram,
        ),
        (
            "scroll_draw",
            scrolled.draw_duration_histogram,
            &before.draw_duration_histogram,
        ),
    ] {
        hist.subtract(prior)
            .with_context(|| format!("{name}: histogram subtraction"))?;
        ensure!(!hist.is_empty(), "{name}: count=0");
        let ms = |q| hist.value_at_quantile(q) as f64 / 1e6;
        report[name] = json!({
            "count": hist.len(), "median_ms": ms(0.5), "p95_ms": ms(0.95),
            "p99_ms": ms(0.99), "worst_ms": ms(1.),
            "over_16.7_ms": hist.len() - hist.count_between(0, 16_700_000),
            "over_33_ms": hist.len() - hist.count_between(0, 33_000_000),
        });
    }
    #[cfg(windows)]
    {
        report["frame"] = timings(&mut intervals);
        report["draw"] = timings(&mut draws);
        let count = zephium_page_surface::MaterialCard::field_intersections();
        report["field_intersections"] = json!(count);
    }
    Ok(report)
}
