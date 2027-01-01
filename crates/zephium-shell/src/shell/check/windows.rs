//! More than one window, in the app itself: two of one profile, a private
//! one, another profile's, and leaving with all of them open. Each part is a
//! start of its own; the pages, the proxies and the look at the disk are the
//! harness's.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};
use std::io::{Read, Write};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::{contract::Ask, settings::SettingChange};

#[cfg(target_os = "macos")]
mod across;
#[cfg(windows)]
mod band;
mod by_hand;
#[cfg(windows)]
mod erasure;
mod extensions;
mod leaving;
#[cfg(windows)]
mod native;
mod private;
mod profiles;
mod store;
#[cfg(target_os = "macos")]
pub(super) use store::native::words as words_on;
mod system;
#[cfg(target_os = "macos")]
pub(super) use system::foreground;
mod two;

#[cfg(windows)]
pub(super) fn foreground(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<bool> {
    system::check_foreground(handle, cx, true)
}

#[cfg(windows)]
impl<H: Capture> Check<'_, H> {
    pub(super) async fn caption_buttons(&mut self) -> Result<()> {
        use gpui::{point, px};
        use zephium_ui::tokens::size;

        self.check_band("window controls").await?;
        let (width, maximized) = self
            .cx
            .update(|w, _| (w.viewport_size().width, w.is_maximized()))?;
        let middle = (size::rim() + size::field_bar()) / 2.;
        let at = |n: f32| point(width - size::caption_button() * n, middle);
        let handle = self.cx.window_handle();
        for (name, n, expected) in [
            ("minimize", 2.5, 8),
            ("maximize", 1.5, 9),
            ("close", 0.5, 20),
        ] {
            let center = at(n);
            let hits = [
                system::caption_hit(handle, center, self.cx)?,
                system::caption_hit(handle, point(center.x, px(1.)), self.cx)?,
            ];
            // HTTOP owns the restored frame, including the strip over each button.
            let top = if maximized { expected } else { 12 };
            observed(name, hits == [expected, top], hits);
        }

        for (name, position) in [("maximize", at(1.5)), ("close", at(0.5))] {
            for (state, pressed) in [("hover", false), ("pressed", true)] {
                self.picture_with(
                    &format!("caption-{name}-{state}"),
                    None,
                    None,
                    Some(PicturePointer { position, pressed }),
                )
                .await?;
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Opened {
    #[cfg(windows)]
    opened_at: Instant,
    handle: AnyWindowHandle,
    shell: WeakEntity<Shell>,
    pages: Weak<RefCell<Surfaces>>,
}
thread_local! {
    static OPENED: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
}

fn observed(label: &str, passed: bool, found: impl std::fmt::Debug) -> bool {
    if !passed {
        println!("SEEN {label} {found:?}");
    }
    record(label, passed)
}

fn part() -> Option<String> {
    std::env::var("ZEPHIUM_CHECK_PART").ok()
}

/// Whether this start walks through windows instead of one window's journey.
pub fn asked() -> bool {
    part().is_some()
        && std::env::args_os()
            .take_while(|a| a != "--")
            .any(|a| a == "--check-app")
}

pub fn opened(handle: AnyWindowHandle, shell: WeakEntity<Shell>, pages: &Rc<RefCell<Surfaces>>) {
    if asked() {
        let pages = Rc::downgrade(pages);
        OPENED.with_borrow_mut(|all| {
            all.push(Opened {
                #[cfg(windows)]
                opened_at: Instant::now(),
                handle,
                shell,
                pages,
            });
        });
    }
}

struct Eye {
    handle: AnyWindowHandle,
    cx: AsyncWindowContext,
    shell: WeakEntity<Shell>,
    pages: Weak<RefCell<Surfaces>>,
}

struct Walk<'a> {
    cx: &'a mut AsyncApp,
    out: PathBuf,
    url: String,
    /// The windows in the order they came; one that closed keeps its number.
    eyes: Vec<Eye>,
}

pub async fn walk(cx: &mut AsyncApp) {
    if let Err(error) = walk_part(cx).await {
        println!(
            "SEEN interrupted {:?} after {} windows ({error})",
            part(),
            OPENED.with_borrow(Vec::len)
        );
        record("windows interrupted", false);
        cx.update(crate::request_quit);
    }
}

async fn walk_part(cx: &mut AsyncApp) -> Result<()> {
    let port = std::env::var("ZEPHIUM_CHECK_PORT")?.parse::<u16>()?;
    let out = PathBuf::from(std::env::var_os("ZEPHIUM_CHECK_OUT").context("missing destination")?);
    ensure!(port != 0 && out.is_absolute());
    let mut walk = Walk {
        cx,
        out,
        url: format!("http://127.0.0.1:{port}/"),
        eyes: vec![],
    };
    walk.arrive("first window").await?;
    #[cfg(windows)]
    if part().as_deref() == Some("first") {
        let handle = walk.eyes[0].handle;
        handle.update(walk.cx, |_, w, _| w.activate_window())?;
        let start = Instant::now();
        while !system::foreground(handle, walk.cx)?
            || !handle.update(walk.cx, |_, w, _| w.is_window_active())?
        {
            if start.elapsed() > Duration::from_secs(4) {
                record("the check needs the window in front", false);
                println!("QUITTING");
                walk.cx.update(crate::request_quit);
                return Ok(());
            }
            walk.pause(35).await;
        }
    }
    match part().as_deref() {
        #[cfg(windows)]
        Some("pages") => walk.hidden_pages(port).await,
        #[cfg(windows)]
        Some("ready" | "ready-off") => walk.ready(part().as_deref() == Some("ready")).await,
        #[cfg(windows)]
        Some(which @ ("erase" | "erase-reopen" | "erase-locked")) => {
            walk.erasure(which).await?;
            record("native complete", true);
            walk.cx.update(crate::request_quit);
            Ok(())
        }
        #[cfg(windows)]
        Some(which @ ("resume" | "private" | "notices" | "limits" | "band")) => {
            walk.front(0).await?;
            match which {
                "band" => walk.band().await?,
                "resume" => walk.two().await?,
                "private" => walk.private_close().await?,
                "notices" => walk.notifications(port).await?,
                _ => walk.extension_limits().await?,
            }
            record("native complete", true);
            walk.cx.update(crate::request_quit);
            Ok(())
        }
        #[cfg(target_os = "macos")]
        Some("across") => walk.across().await,
        Some("first") => walk.first(port).await,
        Some("second") => walk.second().await,
        Some("third") => walk.third().await,
        Some("extensions") => walk.extensions().await,
        Some("walk") => walk.by_hand().await,
        _ => anyhow::bail!("unknown part"),
    }
}

/// One scene may fail without hiding what the others show.
fn scene(label: &str, done: Result<()>) {
    if let Err(why) = done {
        println!("SEEN {label} interrupted ({why})");
        record(&format!("{label} interrupted"), false);
    }
}

impl Walk<'_> {
    fn at(&mut self, window: usize) -> Check<'_, Surfaces> {
        let eye = &mut self.eyes[window];
        Check {
            cx: &mut eye.cx,
            shell: eye.shell.clone(),
            host: eye.pages.clone(),
            out: self.out.clone(),
            url: self.url.clone(),
        }
    }

    async fn pause(&self, ms: u64) {
        let timer = self.cx.background_executor();
        timer.timer(Duration::from_millis(ms)).await;
    }

    /// The next window that opens, once its shell shows a workspace.
    async fn arrive(&mut self, label: &str) -> Result<usize> {
        let start = Instant::now();
        // The first one waits for the blocker, which a new folder prepares.
        let limit = Duration::from_secs(if self.eyes.is_empty() { 120 } else { 15 });
        let new = loop {
            let known = |o: &Opened| self.eyes.iter().any(|e| e.handle == o.handle);
            let new = OPENED.with_borrow(|all| all.iter().find(|o| !known(o)).cloned());
            if let Some(new) = new {
                break new;
            }
            if start.elapsed() > limit {
                println!(
                    "SEEN {label} after {:?}, {} windows encountered",
                    start.elapsed(),
                    self.eyes.len()
                );
                record(label, false);
                anyhow::bail!("no window came");
            }
            self.pause(35).await;
        };
        let cx = new
            .handle
            .update(self.cx, |_, window, cx| window.to_async(cx))?;
        self.eyes.push(Eye {
            handle: new.handle,
            cx,
            shell: new.shell,
            pages: new.pages,
        });
        let window = self.eyes.len() - 1;
        while !self.at(window).host()?.borrow().policy_ready() {
            if start.elapsed() >= limit {
                anyhow::bail!("window {window} policy not ready after {limit:?}");
            }
            self.pause(35).await;
        }
        let there = |s: &Shell| s.search_source().is_some();
        ensure!(self.at(window).wait(label, there).await?);
        self.pause(300).await;
        Ok(window)
    }

    /// Puts one window entirely behind another, where nobody sees it for as
    /// long as what comes back is held.
    async fn cover(&mut self, from: usize, to: usize) -> Result<system::Cover> {
        system::place(self.eyes[from].handle, [40., 40., 920., 620.], self.cx)?;
        system::place(self.eyes[to].handle, [0., 0., 1200., 900.], self.cx)?;
        self.front(to).await?;
        #[cfg(windows)]
        return Ok(system::Cover);
        #[cfg(target_os = "macos")]
        {
            let cover = system::Cover::over(self.eyes[from].handle, self.cx)?;
            let start = Instant::now();
            while self.at(from).update(|_, w, _| w.is_visible())?
                && start.elapsed() < Duration::from_secs(3)
            {
                self.pause(35).await;
            }
            let covered = !self.at(from).update(|_, w, _| w.is_visible())?;
            record("source fully covered", covered);
            Ok(cover)
        }
    }

    /// Brings a window to the front, as a press on it does.
    async fn front(&mut self, window: usize) -> Result<()> {
        let handle = self.eyes[window].handle;
        handle.update(self.cx, |_, w, cx| {
            cx.activate(true);
            w.activate_window();
        })?;
        let start = Instant::now();
        while !handle.update(self.cx, |_, w, _| w.is_window_active())? {
            if start.elapsed() > Duration::from_secs(4) {
                println!("SEEN window {window} still inactive");
                record("window in front", false);
                anyhow::bail!("the window did not come to the front");
            }
            self.pause(35).await;
        }
        self.pause(150).await;
        Ok(())
    }

    fn frame(&mut self, window: usize) -> Result<[f32; 4]> {
        let handle = self.eyes[window].handle;
        handle.update(self.cx, |_, w, _| {
            let b = w.bounds();
            let (at, size) = (b.origin, b.size);
            [at.x, at.y, size.width, size.height].map(f32::from)
        })
    }

    /// Waits until the window is gone.
    async fn gone(&mut self, window: usize, label: &str) -> Result<()> {
        let handle = self.eyes[window].handle;
        let start = Instant::now();
        while handle.update(self.cx, |_, _, _| ()).is_ok() {
            if start.elapsed() > Duration::from_secs(12) {
                println!(
                    "SEEN {label} after {:?}, {} windows encountered",
                    start.elapsed(),
                    self.eyes.len()
                );
                record(label, false);
                anyhow::bail!("the window did not close");
            }
            self.pause(35).await;
        }
        record(label, true);
        Ok(())
    }

    async fn set(&mut self, window: usize, key: Preference, value: &str) -> Result<()> {
        let value = PreferenceValue::Text(value.to_owned());
        let next = value.clone();
        self.at(window).update(move |s, _, _| {
            s.enqueue(Ask::Set(SettingChange::Set(key, next)));
        })?;
        let set = |s: &Shell| s.store.state.settings.value.value(key) == value;
        ensure!(self.at(window).wait("setting kept", set).await?);
        Ok(())
    }

    /// What the harness saw, by a plain request that no proxy and no page
    /// carries.
    async fn told(&self, what: &str) -> Result<String> {
        let host = self.url.trim_start_matches("http://").trim_end_matches('/');
        let (host, what) = (host.to_owned(), what.to_owned());
        tokio::task::spawn_blocking(move || -> Result<String> {
            let token = std::env::var("ZEPHIUM_BUNDLE_CHECK")?;
            ensure!(token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
            let mut stream =
                std::net::TcpStream::connect_timeout(&host.parse()?, Duration::from_secs(3))?;
            stream.set_write_timeout(Some(Duration::from_secs(3)))?;
            stream.set_read_timeout(Some(Duration::from_secs(20)))?;
            write!(
                stream,
                "GET /check/{what} HTTP/1.0\r\nX-Check: {token}\r\n\r\n"
            )?;
            let mut reply = String::new();
            stream.take(8193).read_to_string(&mut reply)?;
            ensure!(
                reply.len() <= 8192 && reply.starts_with("HTTP/1.0 200 "),
                "bad harness reply"
            );
            let body = reply.split_once("\r\n\r\n").context("no answer")?.1;
            Ok(body.to_owned())
        })
        .await?
    }
}

/// What the check's page says about itself in its title.
fn said(title: &str, what: &str) -> String {
    let mut words = title.split_whitespace();
    words.find(|word| *word == what);
    words.next().unwrap_or_default().to_owned()
}

fn title(s: &Shell, page: CardId) -> String {
    s.page_state(page)
        .map(|p| p.title.clone())
        .unwrap_or_default()
}

// set_value suppresses InputEvent::Change, including the draft writer.
fn draft(s: &mut Shell, text: &str, window: &mut Window, cx: &mut Context<Shell>) {
    s.new_field(window, cx);
    s.field.input.update(cx, |input, cx| {
        input.replace_all(text.to_owned(), window, cx);
    });
}

fn words(s: &Shell, cx: &gpui::App) -> String {
    s.field.input.read(cx).value().to_string()
}
