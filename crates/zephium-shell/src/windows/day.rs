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
            ensure!(w.is_visible() && w.is_window_active());
            let app = link.app.upgrade().context("closed")?;
            let shell = app.read(cx).shell.clone();
            Ok(shell.update(cx, |s, cx| f(s, w, cx)))
        })?
    }

    async fn until(&self, cx: &mut AsyncApp, check: impl Fn(&gpui::App) -> bool) -> Result<()> {
        let start = Instant::now();
        while !cx.update(|cx| check(cx)) {
            ensure!(start.elapsed() < Duration::from_secs(25));
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        Ok(())
    }

    async fn ready(&self, cx: &mut AsyncApp) -> Result<Subscription> {
        let link = self.link()?;
        let start = Instant::now();
        while !link.host.borrow().core.ready()
            || !link
                .handle
                .update(cx, |_, w, _| w.is_visible() && w.is_window_active())?
        {
            ensure!(start.elapsed() < Duration::from_secs(120));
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
            link.host.borrow().scope().workspace == Some(room)
                && !view.travelling()
                && view.entered().is_none()
                && view.viewport().valid()
        })
        .await?;
        ensure!(self.update(cx, |s, _, _| s.over_scope().workspace)? == Some(room));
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
        let (subject, _) =
            tokio::spawn(async move { server.search_reading(request, |_| {}).await }).await??;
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

    async fn page(&mut self, cx: &mut AsyncApp) -> Result<()> {
        let n = self.cards.len();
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
        self.until(cx, |cx| {
            let view = feeds.canvas.borrow();
            let Some(id) = view.front() else {
                return false;
            };
            let c = canvas.read(cx);
            c.entered() == Some(card_key(id))
                && !c.travelling()
                && link.pages.borrow().presented(id)
                && feeds.pages.borrow().cards.get(&id).is_some_and(|p| {
                    p.url == url && p.title == title && !p.loading && !p.failed && !p.gone
                })
        })
        .await?;
        let id = feeds.canvas.borrow().front().context("page")?;
        ensure!(!self.cards.contains(&id));
        self.cards.push(id);
        Ok(())
    }

    async fn leave(&self, cx: &mut AsyncApp) -> Result<()> {
        let canvas = self.canvas()?;
        self.update(cx, |s, w, cx| s.command(Command::Escape, w, cx))?;
        self.until(cx, |cx| {
            let c = canvas.read(cx);
            c.entered().is_none() && !c.travelling() && c.opening() == 0.
        })
        .await
    }

    async fn arrange(&self, cx: &mut AsyncApp) -> Result<()> {
        ensure!(self.cards.len() == 38);
        let canvas = self.canvas()?;
        let size = cx.update(|cx| canvas.read(cx).viewport().size);
        let (w, h) = (size.x * 2., size.y * 2.);
        // Two readable pages across the top. Six pictures beneath them.
        let places: Vec<_> = self.cards[30..]
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let (x, y, wide, high) = if i < 2 {
                    (0.02 + i as f32 * 0.5, 0., 0.46, 0.58)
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
            places.iter().all(|&(key, rect)| c.shown(key) == Some(rect))
        })
        .await?;
        canvas.update(cx, |c, cx| c.set_camera(Camera::new(size, 0.5), cx));
        let link = self.link()?;
        self.until(cx, |cx| {
            let c = canvas.read(cx);
            !c.travelling() && two_live(&link, c, &self.cards[30..])
        })
        .await
    }

    fn state(&self, cx: &mut AsyncApp) -> Result<Value> {
        let link = self.link()?;
        let here = self.update(cx, |s, _, _| {
            self.cards
                .iter()
                .filter(|&&id| s.over_found(id).is_some())
                .count()
        })?;
        if let Some(feeds) = &self.feeds {
            let view = feeds.canvas.borrow();
            let pages = view
                .cards
                .iter()
                .filter(|c| view.addresses.contains_key(&c.id))
                .count();
            ensure!(pages == here);
        }
        let host = link.host.borrow();
        let resident = self.cards.iter().filter(|&&id| host.has_page(id)).count();
        let pages = link.pages.borrow();
        let live = self.cards.iter().filter(|&&id| pages.presented(id)).count();
        #[cfg(target_os = "macos")]
        let renderers = pages.day_renderers();
        #[cfg(windows)]
        let renderers = Vec::<i32>::new();
        Ok(json!({
            "cards_here": here, "pages_opened": self.cards.len(),
            "resident": resident, "presented": live, "renderers": renderers,
        }))
    }

    async fn close(&mut self, cx: &mut AsyncApp) -> Result<()> {
        drop(self.feeds.take());
        let id = self.link()?.handle;
        ensure!(cx.update(|cx| self.owner.request_close(id, cx)));
        self.until(cx, |cx| {
            let state = self.owner.0.borrow();
            let Some(s) = &state.session else {
                return false;
            };
            #[cfg(windows)]
            if !s.ready.as_ref().is_some_and(ready::Ready::icon_visible) {
                return false;
            }
            s.windows.is_empty() && s.retiring.is_empty() && s.clean && !cx.windows().contains(&id)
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
        println!("DAY ready");
        while let Ok(word) = rx.recv().await {
            let mut reply = json!({});
            match word.as_str() {
                "search" => self.search(cx).await?,
                "first" => self.switch(0, cx).await?,
                "second" => self.switch(1, cx).await?,
                "page" => self.page(cx).await?,
                "leave" => self.leave(cx).await?,
                "arrange" => self.arrange(cx).await?,
                "state" => reply = self.state(cx)?,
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
                    ensure!(self.cards.len() == 38);
                    let link = self.link()?;
                    let mut window = link.handle.update(cx, |_, w, cx| w.to_async(cx))?;
                    reply = motion(&link, &self.canvas()?, &self.cards[30..], &mut window).await?;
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

fn two_live(link: &Link, canvas: &Canvas, ids: &[CardId]) -> bool {
    let pages = link.pages.borrow();
    let view = canvas.viewport();
    ids.len() == 8
        && ids.iter().enumerate().all(|(i, &id)| {
            pages.presented(id) == (i < 2)
                && canvas
                    .shown(card_key(id))
                    .is_some_and(|r| canvas.camera().project(r, view).overlaps(view))
        })
}

async fn motion(
    link: &Link,
    canvas: &Entity<Canvas>,
    ids: &[CardId],
    cx: &mut AsyncWindowContext,
) -> Result<Value> {
    #[cfg(windows)]
    zephium_page_surface::MaterialCard::field_intersections();
    let (before, area, start) = cx.update(|w, cx| {
        let c = canvas.read(cx);
        (w.frame_duration_snapshot(), c.viewport(), c.camera())
    })?;
    let center = area.center();
    let position = point(px(center.x), px(center.y));
    let mut scrolled = None;
    for zoom in [false, true] {
        let began = Instant::now();
        let mut last = 0.;
        let mut moved = false;
        loop {
            let t = (began.elapsed().as_secs_f32() / 15.).min(1.);
            let wave = 1. - (t * std::f32::consts::TAU * 5.).cos();
            let at = (if zoom { 8. } else { -area.size.y * 0.075 }) * wave;
            let (tx, rx) = tokio::sync::oneshot::channel();
            cx.update(|w, cx| {
                let c = canvas.read(cx);
                ensure!(w.is_window_active() && c.viewport() == area && two_live(link, c, ids));
                moved |= if zoom {
                    c.camera().zoom() > start.zoom() * 1.03
                } else {
                    (c.camera().center.y - start.center.y).abs() > area.size.y * 0.1
                };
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
            rx.await?;
            last = at;
            if t == 1. {
                break;
            }
        }
        ensure!(moved);
        if !zoom {
            scrolled = Some(cx.update(|w, _| w.frame_duration_snapshot())?);
        }
    }
    let after = cx.update(|w, _| w.frame_duration_snapshot())?;
    let scrolled = scrolled.context("scroll")?;
    let mut report = json!({});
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
        hist.subtract(prior)?;
        ensure!(!hist.is_empty());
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
        let count = zephium_page_surface::MaterialCard::field_intersections();
        report["field_intersections"] = json!(count);
    }
    Ok(report)
}
