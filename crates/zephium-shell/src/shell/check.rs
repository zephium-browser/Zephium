//! A foreground journey through the real window. Only the local pages and
//! questions with system side effects are supplied by the harness.
use super::*;
mod a11y;
mod arrives;
mod card;
mod cost;
mod documents;
mod evening;
mod everyday_places;
#[cfg(feature = "measure")]
mod feel;
mod front;
#[cfg(target_os = "macos")]
mod hand;
mod home;
mod lasts;
mod left;
mod live;
mod look;
#[cfg(feature = "measure")]
pub(super) mod memory;
mod morning;
mod outside;
mod pages;
mod passwords;
mod profiles;
mod quit;
mod resize;
mod searches;
mod services;
mod sessions;
mod speaks;
mod stand;
mod start;
mod talk;
mod voice;
mod watches;
pub mod windows;
mod work;
use anyhow::{ensure, Context as _, Result};
use ask::{Access, Answer, Question, Why};
use gpui::{
    AsyncWindowContext, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
    WeakEntity,
};
use std::{cell::Cell, path::PathBuf, rc::Weak, sync::Arc, time::Instant};
use zephium_core::{ports::engine::NavigationPresentationId, product::PagePosition};
use zephium_ui::Appearance;

pub(super) type Target = Rc<Cell<Option<gpui::Point<gpui::Pixels>>>>;

pub(super) fn locate(button: impl gpui::IntoElement, target: Target) -> impl gpui::IntoElement {
    use gpui::{ParentElement, Styled};
    gpui::div().relative().flex_none().child(button).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, _, _| target.set(Some(bounds.center())),
        )
        .absolute()
        .inset_0(),
    )
}

pub(super) fn locate_segment(
    views: impl gpui::IntoElement,
    target: Target,
    index: usize,
    count: usize,
) -> impl gpui::IntoElement {
    use gpui::{ParentElement, Styled};
    gpui::div().relative().flex_none().child(views).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, _, _| {
                let mut at = bounds.center();
                at.x = bounds.left() + bounds.size.width * ((index as f32 + 0.5) / count as f32);
                target.set(Some(at));
            },
        )
        .absolute()
        .inset_0(),
    )
}

pub struct PixelsReady {
    pub id: CardId,
    pub navigation: NavigationPresentationId,
    pub receive: tokio::sync::oneshot::Receiver<Option<Vec<u8>>>,
}

pub struct Frame {
    pub id: CardId,
    pub navigation: NavigationPresentationId,
    pub pixels: Arc<gpui::RenderImage>,
    pub painted: Cell<bool>,
}

pub type Press = Box<dyn FnOnce() -> Result<()>>;

pub trait Capture {
    /// A picture of each page on screen, but not of `except`.
    fn previews(&self, except: Option<CardId>) -> Result<Vec<PixelsReady>>;
    /// Only whether the agent reader and workflow recorder got access.
    fn access(&self, id: CardId) -> Result<[tokio::sync::oneshot::Receiver<bool>; 2]>;
    fn shown(&self, except: Option<CardId>) -> Vec<(CardId, Option<NavigationPresentationId>)>;
    /// How it is with a page that has its place in the window and no document.
    fn still_comes(&self, except: Option<CardId>) -> Option<String>;
    fn freeze(&mut self, frames: Vec<Frame>) -> Result<()>;
    fn thaw(&mut self, cx: &mut gpui::App) -> bool;
    fn click(&self, id: CardId, url: &str, y: f64) -> Result<()>;
    fn click_at(&self, id: CardId, x: f64, y: f64) -> Result<()>;
    /// A press as the window gets it, which also moves the keyboard. It is
    /// made by calling it, once this is let go: it may draw at once.
    fn press(&self, id: CardId, url: Option<&str>, y: f64) -> Result<Option<Press>>;
    /// The same at a point of the window, on a page however it lies.
    fn press_at(&self, id: CardId, x: f64, y: f64) -> Result<Option<Press>>;
    fn product(&self) -> Result<zephium_host::product::Fixture>;
    /// The page itself, for a hand over it.
    #[cfg(target_os = "macos")]
    fn page(&self, id: CardId) -> Result<&zephium_page_surface::Surface>;
    fn move_page(&self, id: CardId, to: PagePosition) -> Result<()>;
    fn position(&self, id: CardId) -> Result<tokio::sync::oneshot::Receiver<Option<PagePosition>>>;
    /// Ends the page as choosing to end an unresponsive one does.
    fn end_page(&self, id: CardId) -> Result<()>;
    /// Acts as if the person were looking at the window, which the check
    /// cannot rely on while it runs beside other apps.
    fn hold_active(&mut self);
}

/// A page as it was drawn at one moment.
#[derive(Clone)]
struct Held {
    id: CardId,
    navigation: NavigationPresentationId,
    pixels: Arc<gpui::RenderImage>,
}

#[derive(Clone, Copy)]
struct PicturePointer {
    position: gpui::Point<gpui::Pixels>,
    pressed: bool,
}

impl PicturePointer {
    fn movement(position: gpui::Point<gpui::Pixels>, pressed: bool) -> PlatformInput {
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position,
            pressed_button: pressed.then_some(MouseButton::Left),
            modifiers: Default::default(),
        })
    }

    fn place(self, w: &mut Window, cx: &mut gpui::App) {
        w.dispatch_event(Self::movement(self.position, false), cx);
        if self.pressed {
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: self.position,
                    click_count: 1,
                    modifiers: Default::default(),
                    first_mouse: false,
                }),
                cx,
            );
            w.dispatch_event(Self::movement(self.position, true), cx);
        }
    }

    fn restore(self, previous: gpui::Point<gpui::Pixels>, w: &mut Window, cx: &mut gpui::App) {
        if self.pressed {
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: self.position,
                    click_count: 1,
                    modifiers: Default::default(),
                }),
                cx,
            );
        }
        w.dispatch_event(Self::movement(previous, false), cx);
    }
}

type Opened = (gpui::AnyWindowHandle, WeakEntity<Shell>);
thread_local! {
    /// Every window of this run, in the order they came.
    static WINDOWS: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn opened(window: &Window, cx: &mut Context<Shell>) {
    let here = (window.window_handle(), cx.weak_entity());
    WINDOWS.with_borrow_mut(|all| all.push(here));
}

pub fn is_first(window: &Window) -> bool {
    let here = window.window_handle();
    WINDOWS.with_borrow(|all| all.first().is_some_and(|(first, _)| *first == here))
}

struct Check<'a, H> {
    cx: &'a mut AsyncWindowContext,
    shell: WeakEntity<Shell>,
    host: Weak<RefCell<H>>,
    out: PathBuf,
    url: String,
}

fn without_camera() -> bool {
    cfg!(feature = "measure") && std::env::var("ZEPHIUM_CHECK_NO_CAMERA").as_deref() == Ok("1")
}

/// Where the system's own pointer is in the window. Lying still, it still sends
/// moves when something changes under it.
fn system_pointer(window: &Window) -> Option<(f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: GPUI owns this view and its window for this main-thread call.
        let view = unsafe { raw.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
        let at = view.window()?.mouseLocationOutsideOfEventStream();
        Some((at.x, view.bounds().size.height - at.y))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

fn record(label: &str, passed: bool) -> bool {
    println!("{} {label}", if passed { "PASS" } else { "FAIL" });
    passed
}

/// What the window shows, for a wait that gave up.
fn seen(s: &Shell, cx: &gpui::App) -> String {
    let pages = s.pages.borrow();
    #[cfg(windows)]
    let front = s.place.card().map(|id| pages.presentation_status(id));
    let cards = s.cards().iter().take(6).map(|card| {
        let (id, b) = (card.id, card.bounds);
        let shown = (pages.exists(id), pages.presented(id));
        format!(
            "card {id:?} {shown:?} at {},{} {}x{}, page {:?}",
            b.x,
            b.y,
            b.width,
            b.height,
            s.page_state(id).map(|p| (p.loading, p.failed, p.failure))
        )
    });
    let camera = s.canvas.read(cx).camera();
    // What an Escape goes to before it reaches the canvas.
    let over = [
        (!s.outside.is_empty(), "outside"),
        (s.places.open.is_some(), "panel"),
        (s.switcher.is_some(), "switcher"),
        (!s.asking.is_empty(), "question"),
        (s.field.open, "field"),
        (s.side.renaming.is_some(), "name"),
        (s.front.tools.reading.is_some(), "reading"),
        (s.front.beside.is_some(), "second page"),
        (matches!(s.place, Place::Closing(_)), "closing"),
        (s.cards().iter().any(|c| c.open), "saved as open"),
    ];
    let over: Vec<_> = over.iter().filter(|o| o.0).map(|o| o.1).collect();
    #[cfg(windows)]
    let details = format!("front {front:?}, top {}, ", s.top.value());
    #[cfg(not(windows))]
    let details = "";
    format!(
        "{details}over {over:?}, line {:?}, decision {}, place {}, view {:?} {:.2}, cards {:?}",
        s.run_line().map(|line| (line.word(), line.step())),
        s.flow.stop.is_some(),
        if s.place == Place::Canvas {
            "canvas"
        } else {
            "card"
        },
        camera.center,
        camera.zoom(),
        cards.collect::<Vec<_>>(),
    )
}

impl<H: Capture> Check<'_, H> {
    fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> Result<R> {
        self.shell.update_in(self.cx, f)
    }
    fn host(&self) -> Result<Rc<RefCell<H>>> {
        self.host.upgrade().context("window closed")
    }
    async fn pause(&self, ms: u64) {
        self.cx
            .background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }
    async fn wait(&self, label: &str, condition: impl Fn(&Shell) -> bool) -> Result<bool> {
        self.within_seconds(label, 8, condition).await
    }
    async fn within_seconds(
        &self,
        label: &str,
        seconds: u64,
        condition: impl Fn(&Shell) -> bool,
    ) -> Result<bool> {
        let start = Instant::now();
        while !self.shell.read_with(self.cx, |s, _| condition(s))? {
            if start.elapsed() > Duration::from_secs(seconds) {
                println!("SEEN {}", self.shell.read_with(self.cx, seen)?);
                return Ok(record(label, false));
            }
            self.pause(35).await;
        }
        Ok(record(label, true))
    }
    fn key(&mut self, key: &'static str) -> Result<()> {
        let mut key = Keystroke::parse(key)?;
        self.cx.update(|w, cx| {
            // A shortcut arrives as the keyboard in use reports it: a digit or
            // a sign with Shift is the sign it writes, and no Shift.
            if key.modifiers.platform || key.modifiers.control {
                let here = places::keyboard::here(&key.key, key.modifiers.shift);
                key.key = here.inner().key.clone();
                key.modifiers.shift = here.inner().modifiers.shift;
            }
            w.dispatch_keystroke(key, cx)
        })?;
        Ok(())
    }
    async fn picture(&mut self, name: &str, live: Option<CardId>) -> Result<()> {
        self.picture_with(name, live, None, None).await
    }
    async fn picture_with(
        &mut self,
        name: &str,
        live: Option<CardId>,
        held: Option<Held>,
        pointer: Option<PicturePointer>,
    ) -> Result<()> {
        self.pause(400).await;
        for (theme, appearance) in [("light", Appearance::Light), ("dark", Appearance::Dark)] {
            let file = format!("{name}-{theme}");
            #[cfg(feature = "measure")]
            if without_camera() {
                println!("MEASURE view {file}");
            } else {
                println!("MEASURE photo {file}");
            }
            if let Err(why) = self
                .capture(&file, appearance, live, held.clone(), pointer)
                .await
            {
                println!("SEEN picture {file} unavailable ({why})");
                record(&format!("picture {file}"), false);
            }
            #[cfg(feature = "measure")]
            if !without_camera() {
                println!("MEASURE resumed");
            }
        }
        Ok(())
    }
    /// The pages on screen now. While an agent reads, one can leave or come
    /// as its picture is taken, and then all of them are looked at again.
    async fn held(&self, except: Option<CardId>) -> Result<Vec<Held>> {
        let mut pages = self.held_now(except).await?;
        for _ in 0..2 {
            let shown = self.host()?.borrow().shown(except);
            let have = pages.iter().map(|p| (p.id, Some(p.navigation)));
            if shown == have.collect::<Vec<_>>() {
                break;
            }
            pages = self.held_now(except).await?;
        }
        Ok(pages)
    }
    async fn held_now(&self, except: Option<CardId>) -> Result<Vec<Held>> {
        let mut pages = vec![];
        // A page on its way to the screen has no picture until it is there.
        let since = std::time::Instant::now();
        let previews = loop {
            let host = self.host()?;
            let (previews, comes) = (
                host.borrow().previews(except),
                host.borrow().still_comes(except),
            );
            let late = since.elapsed() > Duration::from_secs(2);
            if late && let Some(how) = &comes {
                println!("SEEN a page has nothing to show yet ({how})");
            }
            if late || previews.is_ok() && comes.is_none() {
                break previews?;
            }
            self.pause(35).await;
        };
        for p in previews {
            let got = tokio::time::timeout(Duration::from_secs(3), p.receive).await;
            let why = match &got {
                Err(_) => "no answer in time",
                Ok(Err(_)) => "the page went away",
                Ok(Ok(None)) => "nothing to show",
                Ok(Ok(Some(_))) => "not a picture",
            };
            if let Ok(Ok(Some(bytes))) = got
                && let Some(pixels) =
                    tokio::task::spawn_blocking(move || media::screen_page(&bytes)).await?
            {
                pages.push(Held {
                    id: p.id,
                    navigation: p.navigation,
                    pixels: Arc::new(pixels),
                });
            } else {
                println!("SEEN page {:?} gave no picture of itself: {why}", p.id);
            }
        }
        Ok(pages)
    }
    async fn capture(
        &mut self,
        file: &str,
        appearance: Appearance,
        live: Option<CardId>,
        held: Option<Held>,
        pointer: Option<PicturePointer>,
    ) -> Result<()> {
        self.update(|s, w, cx| {
            stand::set_appearance(appearance, cx);
            s.set_look(cx.look(), cx);
            w.refresh();
        })?;
        self.pause(100).await;
        if without_camera() {
            return Ok(());
        }
        let mut pages = self.held(held.as_ref().map(|h| h.id)).await?;
        pages.extend(held);
        ensure!(
            live.is_none_or(|id| pages.iter().any(|p| p.id == id)),
            "no preview"
        );
        let frames = pages
            .into_iter()
            .map(|p| Frame {
                id: p.id,
                navigation: p.navigation,
                pixels: p.pixels,
                painted: Cell::new(false),
            })
            .collect();
        // What the live page's readback holds: the check's own page is green,
        // the top of its own document a dark slate.
        let colour: [u8; 3] = match live {
            Some(id) if self.update(|s, _, _| s.local_pdf(id))? => [26, 54, 61],
            _ => [23, 76, 66],
        };
        // Native surfaces do not appear in the renderer's readback. Paint
        // their current previews in the same slots for just this draw.
        let host = self.host()?;
        let (image, tree) = self.cx.update(|w, cx| -> Result<_> {
            host.borrow_mut().freeze(frames)?;
            let previous = w.mouse_position();
            if let Some(pointer) = pointer {
                pointer.place(w, cx);
            }
            w.refresh();
            w.draw(cx).clear(cx);
            let image = w.render_to_image();
            if let Some(pointer) = pointer {
                pointer.restore(previous, w, cx);
            }
            #[cfg(feature = "measure")]
            if let Ok(frame) = &image {
                println!("MEASURE readback {}", frame.as_raw().len());
            }
            let complete = host.borrow_mut().thaw(cx);
            w.refresh();
            ensure!(complete);
            Ok((image?, w.debug_a11y_tree_json()))
        })??;
        let path = self.out.join(format!("{file}.png"));
        // Where the system material shows through, the readback is clear;
        // its stand-in is the sidebar colour used without the material.
        let under: gpui::Rgba = self
            .cx
            .update(|_, cx| cx.look().palette.surface.chrome)?
            .into();
        tokio::task::spawn_blocking(move || -> Result<()> {
            a11y::record(&path, tree.as_deref());
            drop(tree);
            let mut image = image;
            let (width, height) = image.dimensions();
            ensure!(width > 0 && height > 0);
            let under = [under.r, under.g, under.b].map(|c| c * 255.);
            for px in image.pixels_mut() {
                let a = f32::from(px[3]) / 255.;
                if a < 1. {
                    for i in 0..3 {
                        px[i] = (f32::from(px[i]) + under[i] * (1. - a)).round().min(255.) as u8;
                    }
                    px[3] = 255;
                }
            }
            // A live search is looked at as sharp as it was.
            let only = std::env::var("ZEPHIUM_CHECK_ONLY");
            let sharp = matches!(only.as_deref(), Ok("live" | "asks"));
            let wide = if sharp { width } else { 1500 };
            let frame = resize::resize(image, wide, height * wide / width);
            // Kept even when a condition below fails, so it can be looked at.
            frame.save(path)?;
            ensure!(frame.pixels().any(|p| p != frame.get_pixel(0, 0)));
            if live.is_some() {
                ensure!(
                    frame
                        .pixels()
                        .filter(|p| (0..3).all(|i| p[i].abs_diff(colour[i]) < 12))
                        .take(1000)
                        .count()
                        == 1000
                );
            }
            Ok(())
        })
        .await??;
        Ok(())
    }
    async fn back(&mut self) -> Result<()> {
        self.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
        self.wait("back to canvas", |s| {
            s.place == Place::Canvas && s.cards().iter().all(|c| !c.open)
        })
        .await?;
        Ok(())
    }
    async fn open(&mut self, id: CardId) -> Result<bool> {
        self.update(|s, w, cx| s.open(id, w, cx))?;
        self.wait_open(id).await
    }
    async fn wait_open(&self, id: CardId) -> Result<bool> {
        self.wait("open page", |s| {
            s.place == Place::Open(id)
                && s.top.value() == 1.
                && s.card(id).is_some_and(|c| c.open)
                && s.pages.borrow().ready_for_input(id)
        })
        .await
    }
    async fn press(&mut self, id: u64, index: usize) -> Result<bool> {
        self.pause(90).await;
        let Some(position) = self.shell.read_with(self.cx, |s, _| {
            s.asking
                .iter()
                .find(|q| s.place == Place::Open(q.card))
                .filter(|q| q.id == id)
                .and_then(|q| q.buttons.get(index)?.get())
        })?
        else {
            return Ok(false);
        };
        self.click(position).await?;
        self.pause(60).await;
        self.shell
            .read_with(self.cx, |s, _| !s.asking.iter().any(|q| q.id == id))
    }
    /// Replaying a mouse down bypasses the system's window activation, so
    /// Windows gets it here. On a Mac someone may be working while the check
    /// runs: it never takes the front there, and only looks where it needs it.
    async fn before_press(&mut self) -> Result<()> {
        #[cfg(windows)]
        {
            self.cx.update(|w, cx| {
                cx.activate(true);
                w.activate_window();
            })?;
            // GPUI queues activation on the foreground executor. Put one task
            // behind it, without a timer, polling or a second activation.
            self.cx.foreground_executor().spawn(async {}).await;
            self.in_front()?;
        }
        Ok(())
    }

    fn in_front(&mut self) -> Result<()> {
        if !windows::foreground(self.cx.window_handle(), self.cx)? {
            record("another window is in front", false);
            anyhow::bail!("another window is in front");
        }
        Ok(())
    }

    async fn send_press(&mut self, send: Press) -> Result<()> {
        self.before_press().await?;
        send()
    }

    async fn click_page(&mut self, page: CardId, url: &str, y: f64) -> Result<()> {
        self.before_press().await?;
        self.host()?.borrow().click(page, url, y)
    }

    /// A press of the left button, as a person makes it.
    async fn click(&mut self, position: gpui::Point<gpui::Pixels>) -> Result<()> {
        self.before_press().await?;
        self.cx.update(|w, cx| {
            let button = MouseButton::Left;
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    modifiers: Default::default(),
                    first_mouse: false,
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    modifiers: Default::default(),
                }),
                cx,
            );
        })
    }
    /// Presses at the first point, goes over the others with the button down,
    /// and lets go at the last, a frame after every step as by hand.
    async fn drag(&mut self, way: &[gpui::Point<gpui::Pixels>]) -> Result<()> {
        self.drag_seen(way, None).await
    }
    /// The same, with a picture after every step.
    async fn drag_seen(
        &mut self,
        way: &[gpui::Point<gpui::Pixels>],
        mut film: Option<&mut Vec<image::RgbaImage>>,
    ) -> Result<()> {
        let (Some(&first), Some(&last)) = (way.first(), way.last()) else {
            return Ok(());
        };
        self.before_press().await?;
        let button = MouseButton::Left;
        let down = PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: first,
            click_count: 1,
            modifiers: Default::default(),
            first_mouse: false,
        });
        let moves = way[1..].iter().map(|&position| {
            PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position,
                pressed_button: Some(button),
                modifiers: Default::default(),
            })
        });
        let up = PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: last,
            click_count: 1,
            modifiers: Default::default(),
        });
        for event in std::iter::once(down).chain(moves).chain([up]) {
            self.cx.update(|w, cx| {
                w.dispatch_event(event, cx);
            })?;
            self.pause(80).await;
            if let Some(film) = &mut film {
                self.pause(400).await;
                film.push(self.cx.update(|w, _| w.render_to_image())??);
            }
        }
        Ok(())
    }
    async fn sheets(&mut self, page: CardId) -> Result<()> {
        let answers = Rc::new(RefCell::new(None));
        let result = answers.clone();
        let _subscription = self.update(|_, _, cx| {
            cx.subscribe(&cx.entity(), move |_, _, a: &ask::Answered, _| {
                result.replace(Some((a.card, a.id, a.answer.clone())));
            })
        })?;
        let cases = [
            (
                "camera",
                Question::Access(Access::Camera),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "microphone",
                Question::Access(Access::Microphone),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "camera-microphone",
                Question::Access(Access::CameraAndMicrophone),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "location",
                Question::Access(Access::Location),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "notifications",
                Question::Access(Access::Notifications),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "clipboard",
                Question::Access(Access::Clipboard),
                Answer::Deny,
                Some(Answer::Allow),
            ),
            (
                "download",
                Question::Download {
                    name: "Journal.pdf".into(),
                    size: Some(24000),
                    why: Why::ByItself,
                },
                Answer::Cancel,
                Some(Answer::Save),
            ),
            (
                "files",
                Question::Files {
                    multiple: true,
                    kinds: vec![],
                },
                Answer::Cancel,
                Some(Answer::Choose),
            ),
            (
                "certificate",
                Question::Certificate {
                    problem: "Unknown issuer".into(),
                    can_continue: true,
                },
                Answer::Back,
                Some(Answer::Proceed),
            ),
            (
                "stuck",
                Question::Stuck,
                Answer::Cancel,
                Some(Answer::Proceed),
            ),
            (
                "leave",
                Question::Dialog {
                    text: "Leave the walk?".into(),
                    confirm: false,
                    leaving: true,
                },
                Answer::Cancel,
                Some(Answer::Proceed),
            ),
            (
                "alert",
                Question::Dialog {
                    text: "New walk".into(),
                    confirm: false,
                    leaving: false,
                },
                Answer::Cancel,
                Some(Answer::Proceed),
            ),
            (
                "site-sign-in",
                Question::Credentials {
                    proxy: false,
                    insecure: true,
                    retry: false,
                },
                Answer::Cancel,
                None,
            ),
            (
                "accounts",
                Question::SignIn {
                    accounts: vec!["Local reader".into()],
                },
                Answer::Cancel,
                Some(Answer::Account(0)),
            ),
        ];
        let mut serial = u64::MAX;
        for (name, q, no, yes) in cases {
            for (accept, expected) in [Some(no), yes].into_iter().enumerate() {
                let Some(expected) = expected else { continue };
                serial -= 1;
                self.update(|s, w, cx| s.ask(page, serial, "127.0.0.1".into(), q.clone(), w, cx))?;
                if accept == 0 {
                    // That one stands in the page's place, so none of it shows.
                    let covered = matches!(q, Question::Certificate { .. });
                    self.picture(name, (!covered).then_some(page)).await?;
                }
                let reverse = matches!(
                    q,
                    Question::Certificate { .. } | Question::Stuck | Question::SignIn { .. }
                );
                let button = if matches!(expected, Answer::Account(0)) {
                    2
                } else {
                    usize::from((accept == 0) ^ reverse)
                };
                let closed = self.press(serial, button).await?;
                record(
                    &format!(
                        "{name} {}",
                        if accept == 0 { "refusal" } else { "acceptance" }
                    ),
                    closed && answers.take() == Some((page, serial, expected)),
                );
                if !closed {
                    self.update(|s, _, cx| s.withdraw(page, serial, cx))?;
                }
            }
        }
        Ok(())
    }
    async fn dialogs(&mut self, page: CardId, url: &str) -> Result<()> {
        for (name, y, no, yes) in [
            ("confirm", 344., "Discarded", "Kept"),
            ("prompt", 404., "Skipped", "Cliffs"),
        ] {
            for (refuse, title) in [(true, no), (false, yes)] {
                self.pause(200).await;
                // WebKit cannot picture a page while its script waits for a
                // dialog. The page stands still until then, so its picture
                // from just before the click is what is on screen.
                let before = if refuse && !without_camera() {
                    self.held(None).await?.into_iter().find(|p| p.id == page)
                } else {
                    None
                };
                self.click_page(page, url, y).await?;
                let matches = |a: &ask::Asking| {
                    a.card == page
                        && match &a.question {
                            Question::Dialog {
                                confirm: true,
                                text,
                                ..
                            } => name == "confirm" && text == "Keep this walk?",
                            Question::Prompt { text, .. } => {
                                name == "prompt" && text == "Name this walk"
                            }
                            _ => false,
                        }
                };
                if !self.wait(name, |s| s.asking.iter().any(matches)).await? {
                    continue;
                }
                let id = self
                    .shell
                    .read_with(self.cx, |s, _| {
                        s.asking.iter().find(|q| matches(q)).map(|q| q.id)
                    })?
                    .context("question lost")?;
                if refuse {
                    self.picture_with(name, Some(page), before, None).await?;
                }
                if !self.press(id, usize::from(refuse)).await? {
                    record("dialog button", false);
                    self.update(|s, _, cx| s.dismiss_question(cx))?;
                }
                self.wait(title, |s| s.card(page).is_some_and(|c| c.title == title))
                    .await?;
            }
        }
        Ok(())
    }
    async fn browse(&mut self, press_only: bool) -> Result<()> {
        if !press_only {
            self.update(|s, w, cx| s.type_in_field("netflix", w, cx))?;
            self.picture("site-name", None).await?;
            let home = self.update(|s, _, _| {
                matches!(s.field.rows.get(s.field.highlight).map(|r| &r.pick),
                    Some(field::Pick::Go(url) | field::Pick::Site(url)) if url == "https://www.netflix.com/")
            })?;
            ensure!(record("site home selected", home));
            self.update(|s, w, cx| s.type_in_field("amazon", w, cx))?;
            let name = self.update(|s, _, _| {
                matches!(
                    s.field.rows.get(s.field.highlight).map(|r| &r.pick),
                    Some(field::Pick::Search { .. })
                )
            })?;
            record("name searched", name);
            self.update(|s, w, cx| s.type_in_field("coastal walk !videos", w, cx))?;
            self.picture("video-shortcut", None).await?;
            let shortcut = self.update(|s, _, _| {
                matches!(s.field.rows.get(s.field.highlight).map(|r| &r.pick),
                    Some(field::Pick::Site(url)) if url == "https://www.google.com/search?tbm=vid&q=coastal%20walk")
            })?;
            ensure!(record("video shortcut selected", shortcut));
        }
        let url = self.url.clone();
        self.update(|s, w, cx| s.type_in_field(&url, w, cx))?;
        self.picture("02-field", None).await?;
        let correct = self.update(|s, w, cx| {
            let pick = s.field.rows.get(s.field.highlight).map(|r| &r.pick);
            s.field.focused(w, cx) && matches!(pick,Some(field::Pick::Go(u)) if u == &url)
        })?;
        ensure!(record("loopback address", correct));
        let start = Instant::now();
        self.key("enter")?;
        ensure!(
            self.wait("address card", |s| {
                s.cards().iter().any(|c| {
                    c.origin == Origin::Field && s.store.address(c.id).is_some_and(|u| u == url)
                })
            })
            .await?
        );
        let page = self
            .shell
            .read_with(self.cx, |s, _| {
                s.cards()
                    .iter()
                    .find(|c| s.store.address(c.id).is_some_and(|u| u == url))
                    .map(|c| c.id)
            })?
            .context("missing card")?;
        let ready = |s: &Shell| {
            s.pages.borrow().presented(page)
                && s.store
                    .state
                    .pages
                    .cards
                    .get(&page)
                    .is_some_and(|i| i.url == url && !i.failed && !i.loading)
                && s.card(page).is_some_and(|c| c.title == "Field notes")
        };
        ensure!(record(
            "typed address went straight to the page",
            self.update(|s, _, cx| s.place == Place::Open(page)
                && s.canvas.read(cx).entered() == Some(canvas_id(page))
                && !s.canvas.read(cx).travelling())?
        ));
        ensure!(self.wait("document ready", ready).await?);
        println!("PAGE_MS {}", start.elapsed().as_millis());
        let presentation = |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
            let canvas = s.canvas.read(cx);
            (
                s.open_page_id(),
                s.beside_card(cx),
                canvas.opening(),
                canvas.home(),
                s.has_tools(cx),
                s.top.value(),
                s.pages.borrow().page_stage(page),
            )
        };
        let address = self.update(presentation)?;
        self.picture("04-page", Some(page)).await?;
        self.back().await?;
        // Exactly where it was if the page is in sight there, else beside it.
        let (kept, was_seen, seen) = self.update(|s, _, cx| {
            let now = s.canvas.read(cx).camera();
            let rect = s.card(page).map(|c| c.bounds.rect());
            let shows = |at| rect.is_some_and(|r| camera::shows(at, r, s.area()));
            (
                Some(now) == address.3,
                address.3.is_some_and(shows),
                shows(now),
            )
        })?;
        if !record("page kept the canvas", seen && kept == was_seen) {
            println!("SEEN canvas kept {kept}, page in sight before {was_seen}, now {seen}");
        }
        self.picture("03-card", Some(page)).await?;
        ensure!(self.open(page).await?);
        ensure!(record(
            "same page from address and card",
            {
                // Where the canvas stands was judged above.
                let mut card = self.update(presentation)?;
                card.3 = address.3;
                address == card
            } && address.0 == Some(page)
                && address.1 == 0.
                && address.2 == 1.
                && !address.4
                && address.6.is_some()
        ));
        if !press_only {
            self.sheets(page).await?;
        }
        self.dialogs(page, &url).await?;
        for (path, y, title) in [
            ("link", 224., "Coastal journal"),
            ("window", 284., "Walking map"),
        ] {
            if self
                .shell
                .read_with(self.cx, |s, _| s.place != Place::Open(page))?
            {
                ensure!(self.open(page).await?);
            }
            self.pause(300).await;
            // A page may open another one only from the window in front.
            #[cfg(target_os = "macos")]
            self.in_front()?;
            self.click_page(page, &url, y).await?;
            let child_url = format!("{url}{path}");
            self.wait(path, |s| {
                s.cards().iter().any(|c| {
                    c.origin == Origin::Card(page)
                        && c.title == title
                        && s.card(page).is_some_and(|p| p.group == c.group)
                        && s.store
                            .state
                            .pages
                            .cards
                            .get(&c.id)
                            .is_some_and(|i| i.url == child_url && !i.failed && !i.loading)
                })
            })
            .await?;
            self.picture(path, None).await?;
            self.back().await?;
        }
        self.update(|s, _, cx| s.show_everything(cx))?;
        self.wait("grouped children", |s| {
            s.cards()
                .iter()
                .filter(|c| c.origin == Origin::Card(page))
                .count()
                == 2
                && s.store.state.canvas.groups.len() == 1
        })
        .await?;
        self.picture("05-group", None).await?;
        Ok(())
    }
    /// The same alone, with a page there and a note that is older.
    async fn notes_among_others(&mut self) -> Result<()> {
        self.enter(&format!("{}pond", self.url)).await?;
        self.back().await?;
        self.update(|s, _, _| s.new_note("An older note".into()))?;
        ensure!(self.wait("older note", |s| s.cards().len() == 2).await?);
        self.notes().await
    }

    async fn notes(&mut self) -> Result<()> {
        self.update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field("Coastal walk", w, cx);
        })?;
        self.pause(150).await;
        // The engine's own page is the last row, a note the one before it.
        self.key("up")?;
        self.key("up")?;
        let selected = self.shell.read_with(self.cx, |s, _| {
            matches!(
                s.field.rows.get(s.field.highlight).map(|r| &r.pick),
                Some(field::Pick::Note(_))
            )
        })?;
        ensure!(record("note suggestion", selected));
        self.key("enter")?;
        let note = |s: &Shell, text: &str| {
            s.cards()
                .iter()
                .find(|c| {
                    s.board.borrow().faces.get(&c.id).is_some_and(|f| {
                        f.body.as_ref().map(|note| note.text.as_str()) == Some(text)
                    })
                })
                .map(|c| c.id)
        };
        ensure!(
            self.wait("new note", |s| note(s, "Coastal walk").is_some())
                .await?
        );
        self.pause(600).await;
        self.key("s")?;
        self.wait("typing", |s| note(s, "Coastal walks").is_some())
            .await?;
        self.picture("06-note", None).await?;
        self.key(key!("z"))?;
        self.wait("undo typing", |s| note(s, "Coastal walk").is_some())
            .await?;
        // The one just written: there may be others, close beside something
        // that they would give way to.
        let (id, original) = self
            .shell
            .read_with(self.cx, |s, _| {
                let id = note(s, "Coastal walk")?;
                Some((id, s.card(id)?.bounds))
            })?
            .context("missing note")?;
        let moved = Bounds {
            x: original.x + 85,
            y: original.y + 62,
            ..original
        };
        self.update(|s, w, cx| {
            s.focus_canvas(w, cx);
            s.canvas.update(cx, |_, cx| {
                cx.emit(CanvasIntent::Place(vec![(canvas_id(id), moved.rect())]))
            });
        })?;
        if self
            .wait("personal placement", |s| {
                s.card(id)
                    .is_some_and(|c| c.bounds == moved && c.placed_by == m::PlacedBy::Person)
            })
            .await?
        {
            self.picture("07-moved", None).await?;
            self.key(key!("z"))?;
            self.wait("undo placement", |s| {
                s.card(id).is_some_and(|c| c.bounds == original)
            })
            .await?;
        }
        let other = self
            .shell
            .read_with(self.cx, |s, _| {
                s.cards()
                    .iter()
                    .find(|c| matches!(c.kind, CardKind::Page(_)))
                    .map(|c| c.id)
            })?
            .context("missing page")?;
        self.update(|s, _, cx| {
            s.canvas.update(cx, |canvas, cx| {
                canvas.selection.select(canvas_id(other), false);
                canvas.selection.select(canvas_id(id), true);
                cx.notify();
            })
        })?;
        self.pause(80).await;
        self.key(key!("g"))?;
        self.wait("group selection", |s| {
            s.card(id)
                .zip(s.card(other))
                .is_some_and(|(a, b)| a.group == b.group)
        })
        .await?;
        self.picture("07-group-selection", None).await?;
        Ok(())
    }
    async fn workspaces(&mut self, today: WorkspaceId) -> Result<()> {
        let cards = self.shell.read_with(self.cx, |s, _| {
            s.cards().iter().map(|c| c.id).collect::<Vec<_>>()
        })?;
        for target in [0., 1.] {
            self.update(|s, w, cx| s.command(Command::Sidebar, w, cx))?;
            self.wait("sidebar", |s| {
                s.tools.kept.part() == target && !s.tools.kept.moving()
            })
            .await?;
            if target == 0. {
                self.picture("08-hidden-sidebar", None).await?;
            }
        }
        self.update(Shell::create_workspace)?;
        self.wait("new workspace", |s| {
            let c = &s.store.state.canvas;
            c.workspace.id != today && c.workspace.day.is_none() && c.cards.is_empty()
        })
        .await?;
        self.picture("09-new-workspace", None).await?;
        self.update(|s, w, cx| {
            s.escape(w, cx);
            s.switch_workspace(today, w, cx);
        })?;
        self.wait("Today", |s| {
            s.workspace() == Some(today)
                && s.store.state.canvas.workspace.day.is_some()
                && !cards.is_empty()
                && cards.iter().all(|id| s.card(*id).is_some())
        })
        .await?;
        self.picture("10-today", None).await?;
        Ok(())
    }
}

async fn live<H: Capture>(check: &mut Check<'_, H>) {
    if let Ok(stage) = std::env::var("ZEPHIUM_CHECK_TALKS") {
        let said = check.speaks(&stage).await;
        if let Err(e) = &said {
            println!("SEEN {e:#}");
        }
        record(&format!("conversation {stage}"), said.is_ok());
        return;
    }
    // Only these questions, one on each line, each seen near and from afar.
    if let Ok(asked) = std::env::var("ZEPHIUM_CHECK_ASK") {
        // Nobody is here to answer an engine that wants to see a person, and
        // theirs is never to doubt them because of a check.
        let engine = check.update(|s, _, cx| {
            s.set(
                zephium_core::preferences::Preference::Engine,
                zephium_core::preferences::PreferenceValue::Text("duckduckgo".into()),
                cx,
            )
        });
        record("questions go to another engine", engine.is_ok());
        for (i, words) in asked.lines().enumerate() {
            let asked = check.asked(words, i).await;
            if let Err(e) = &asked {
                println!("SEEN {e:#}");
            }
            record(&format!("question {i}"), asked.is_ok());
        }
        return;
    }
    for (words, n) in [
        (
            "How does GPUI compare with Tauri for a canvas application?",
            22,
        ),
        ("Find me noise-cancelling headphones under $300", 30),
        ("Plan a weekend in Lisbon in March for two, under €800", 40),
    ] {
        if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| !words.contains(only.as_str())) {
            continue;
        }
        if let Err(e) = check.live_agent(words, n).await {
            if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                eprintln!("CHECK {e:#}");
            }
            record(&format!("live agent {n} interrupted"), false);
        }
    }
    // Memory is sampled once the runs have settled.
    println!("REST");
    check
        .cx
        .background_executor()
        .timer(Duration::from_secs(15))
        .await;
}

pub async fn run<H: Capture>(
    shell: WeakEntity<Shell>,
    host: Weak<RefCell<H>>,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let start = Instant::now();
    let port = std::env::var("ZEPHIUM_CHECK_PORT")?.parse::<u16>()?;
    let out = PathBuf::from(std::env::var_os("ZEPHIUM_CHECK_OUT").context("missing destination")?);
    ensure!(port != 0 && out.is_absolute());
    let mut check = Check {
        cx,
        shell,
        host,
        out,
        url: format!("http://127.0.0.1:{port}/"),
    };
    let today = check
        .shell
        .read_with(check.cx, |s, _| s.workspace())?
        .context("no workspace")?;
    #[cfg(feature = "measure")]
    println!("MEASURE scenes");
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("lasts") {
        check.lasts().await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("documents") {
        check.documents().await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("migration") {
        use zephium_host::migration::{MigrationAsk, MigrationState};
        ensure!(
            check
                .within_seconds("previous profile found", 45, |s| {
                    s.everyday
                        .view
                        .as_ref()
                        .is_some_and(|v| matches!(v.bringing.as_ref(), MigrationState::Interrupted))
                })
                .await?
        );
        check.update(|s, w, cx| {
            s.show_start(places::StartStep::Bring, w, cx);
        })?;
        check.picture("migration-retry", None).await?;
        check.update(|s, _, cx| {
            s.browse(zephium_host::contract::Ask::Bring(MigrationAsk::Review), cx);
        })?;
        ensure!(
            check
                .within_seconds("previous profile reviewed", 90, |s| {
                    s.everyday
                        .view
                        .as_ref()
                        .is_some_and(|v| matches!(v.bringing.as_ref(), MigrationState::Review(_)))
                })
                .await?
        );
        check.picture("migration-review", None).await?;
        check.update(|s, _, cx| {
            s.browse(zephium_host::contract::Ask::Bring(MigrationAsk::Bring), cx);
        })?;
        ensure!(check.within_seconds("previous profile imported", 90, |s| {
            s.starting() && s.everyday.view.as_ref().is_some_and(|v| {
                matches!(v.bringing.as_ref(), MigrationState::Done(n)
                    if (n.profiles, n.pages, n.bookmarks, n.visits, n.extensions_to_reinstall) == (1, 2, 2, 1, 1))
                    && v.profiles.value.profiles.iter().any(|p| p.name == "Field notes")
            })
        }).await?);
        check.picture("migration-imported", None).await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("quit") {
        let profile = check.update(|s, _, _| s.store.scope().0.profile)?;
        if !cfg!(windows) || std::env::var_os("ZEPHIUM_CHECK_REOPEN").is_none() {
            ensure!(zephium_page_surface::check_fixture(profile, port));
        }
        check.quit_with(port).await?;
        // The caller goes straight to App::close and request_quit.
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("voice") {
        let profile = check.update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(zephium_page_surface::check_fixture(profile, port));
        if let Err(why) = check.voice(port).await {
            check.voice_seen("interrupted")?;
            record("voice interrupted", false);
            return Err(why);
        }
        println!("PASS journey complete");
        return Ok(());
    }
    macro_rules! scene {
        ($name:ident, $work:expr) => {{
            #[cfg(feature = "measure")]
            println!("MEASURE scene {}", stringify!($name));
            let result = $work.await;
            #[cfg(feature = "measure")]
            check.update(|s, w, cx| {
                memory::sample(stringify!($name), cx.windows().len());
                let (images, glyphs) = w.atlas_texture_bytes();
                let (cards, snapshots) = s.board.borrow().media.picture_bytes();
                let answers = s.answer_layer.read(cx).picture_bytes();
                let map = s.search.read(cx).picture_bytes();
                println!(
                    "MEASURE end {} {images} {glyphs} {cards} {snapshots} {answers} {map}",
                    stringify!($name)
                );
            })?;
            result
        }};
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("arrives") {
        check.what_one_arrives_at().await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("cost") {
        let profile = check.update(|s, _, _| s.store.scope().0.profile)?;
        ensure!(zephium_page_surface::check_fixture(profile, port));
        check.cost().await?;
        println!("PASS journey complete");
        return Ok(());
    }
    scene!(start, check.picture("01-start", None))?;
    // Only these searches, read from the selected engine.
    if let Ok(asked) = std::env::var("ZEPHIUM_CHECK_SEARCHES") {
        let only = std::env::var("ZEPHIUM_CHECK_ONLY").unwrap_or_default();
        if ["live", "again"].contains(&&*only) {
            let part = match &*only {
                "live" => check.live(&asked).await,
                _ => check.again(&asked).await,
            };
            part?;
            println!("PASS journey complete");
            return Ok(());
        }
        check.searches(&asked).await?;
        println!("PASS journey complete");
        return Ok(());
    }
    // Only the real questions, for work on the agent itself.
    let made =
        std::env::var("ZEPHIUM_CHECK_TALKS").is_ok_and(|s| ["made", "back", "on"].contains(&&*s));
    if (made || std::env::var_os("ZEPHIUM_MODEL_ORIGIN").is_some())
        && std::env::var_os("ZEPHIUM_CHECK_LIVE_ONLY").is_some()
    {
        live(&mut check).await;
        println!("PASS journey complete");
        return Ok(());
    }
    let profile = check.update(|s, _, _| s.store.scope().0.profile)?;
    ensure!(zephium_page_surface::check_fixture(profile, port));
    if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| only == "watch") {
        check.watch().await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| only == "talk") {
        check.talk(port).await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("press") {
        check.browse(true).await?;
        check.walk_front(true).await?;
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("services") {
        if let Err(why) = check.services().await {
            println!("SEEN services stopped ({why:#})");
            println!("SEEN {}", check.shell.read_with(check.cx, seen)?);
            record("services interrupted", false);
            check.picture("services-interrupted", None).await?;
        } else {
            println!("PASS journey complete");
        }
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("pages") {
        if let Err(why) = check.page_keys().await {
            println!("SEEN pages interrupted ({why:#})");
            println!("SEEN {}", check.shell.read_with(check.cx, seen)?);
            record("part interrupted", false);
            check.picture("pages-stopped", None).await?;
        }
        println!("PASS journey complete");
        return Ok(());
    }
    // Only the page in front, for work on it.
    if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| only == "front") {
        if check.front().await.is_err() {
            record("front interrupted", false);
        }
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| only == "passwords") {
        if check.password_journey().await.is_err() {
            check.sign_in_seen()?;
            record("saved passwords", false);
        }
        println!("PASS journey complete");
        return Ok(());
    }
    if std::env::var("ZEPHIUM_CHECK_ONLY").is_ok_and(|only| only == "profiles") {
        if check.profiles().await.is_err() {
            record("profiles interrupted", false);
        }
        println!("PASS journey complete");
        return Ok(());
    }
    // One part alone, for work on it.
    if let Ok(
        only @ ("browse" | "card" | "stand" | "workflow" | "agent" | "morning" | "places" | "map"
        | "outside" | "evening" | "start" | "sessions" | "feel" | "hand" | "kept" | "left"
        | "notes"),
    ) = std::env::var("ZEPHIUM_CHECK_ONLY").as_deref()
    {
        let part = match only {
            "places" => check.everyday_places().await,
            "kept" => check.kept_goes().await,
            "left" => check.left_as_it_was(port).await,
            "notes" => check.notes_among_others().await,
            "card" => check.card().await,
            "stand" => check.stand().await,
            "morning" => check.morning().await,
            "evening" => check.evening().await,
            "start" => check.start().await,
            "map" => check.map().await,
            "browse" => check.browse(false).await,
            "agent" => check.agent(port, today).await,
            "outside" => check.outside(port).await,
            "sessions" => check.sessions().await,
            #[cfg(target_os = "macos")]
            "hand" => check.hand_at_length().await,
            #[cfg(feature = "measure")]
            "feel" => check.feel().await,
            #[cfg(not(feature = "measure"))]
            "feel" => Err(anyhow::anyhow!("not the measuring build")),
            _ => check.workflow().await,
        };
        if let Err(why) = part {
            println!("SEEN {only} interrupted ({why:#})");
            record("part interrupted", false);
            check.update(|s, w, cx| {
                let system = system_pointer(w);
                println!("SEEN card {}, system pointer {system:?}", s.how_card(w, cx));
            })?;
            check.picture("part-stopped", None).await?;
        }
        println!("PASS journey complete");
        return Ok(());
    }
    // A name nobody answers to is not the whole journey: that one takes the
    // front, and presses things only a person may answer for.
    if let Ok(only) = std::env::var("ZEPHIUM_CHECK_ONLY") {
        anyhow::bail!("no part is called {only}");
    }
    if scene!(needs_you, check.needs_you()).is_err() {
        record("needs you interrupted", false);
    }
    if let Err(why) = scene!(browse, check.browse(false)) {
        println!("SEEN browsing interrupted ({why:#})");
        record("browsing interrupted", false);
    }
    if scene!(front, check.front()).is_err() {
        record("front interrupted", false);
    }
    #[cfg(target_os = "macos")]
    if let Err(why) = scene!(hand, check.hand()) {
        println!("SEEN hand interrupted ({why:#})");
        record("hand interrupted", false);
    }
    if zephium_host::passwords::FORMS && scene!(password_journey, check.password_journey()).is_err()
    {
        check.sign_in_seen()?;
        record("saved passwords", false);
    }
    if scene!(profiles, check.profiles()).is_err() {
        record("profiles interrupted", false);
    }
    if scene!(notes, check.notes()).is_err() {
        record("notes interrupted", false);
    }
    scene!(workspaces, check.workspaces(today))?;
    let search = std::env::var("ZEPHIUM_SEARCH_ORIGIN")?;
    ensure!(
        search == check.url.trim_end_matches('/')
            || (std::env::var_os("ZEPHIUM_MODEL_ORIGIN").is_some()
                && search == "http://127.0.0.1:8787")
    );
    if let Err(why) = scene!(agent, check.agent(port, today)) {
        println!("SEEN agent interrupted ({why:#})");
        record("agent interrupted", false);
    }
    if scene!(talk, check.talk(port)).is_err() {
        record("talk interrupted", false);
    }
    if scene!(workflow, check.workflow()).is_err() {
        record("workflow interrupted", false);
    }
    if scene!(pages, check.pages()).is_err() {
        record("pages interrupted", false);
    }
    if scene!(places, check.places()).is_err() {
        record("places interrupted", false);
    }
    if scene!(home, check.home()).is_err() {
        record("home interrupted", false);
    }
    if let Err(why) = scene!(map, check.map()) {
        println!("SEEN map interrupted ({why:#})");
        record("map interrupted", false);
    }
    if std::env::var_os("ZEPHIUM_MODEL_ORIGIN").is_some() {
        live(&mut check).await;
    }
    if scene!(look, check.look()).is_err() {
        record("look interrupted", false);
    }
    if let Some(remaining) = Duration::from_secs(61).checked_sub(start.elapsed()) {
        check.cx.background_executor().timer(remaining).await;
    }
    println!("PASS journey complete");
    Ok(())
}
