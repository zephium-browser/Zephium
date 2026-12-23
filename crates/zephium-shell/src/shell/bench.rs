//! The window over the real product, without a screen.
use super::*;
use crate::pages::StandIn;
use gpui::{size, AnyWindowHandle, HeadlessAppContext};

use zephium_host::{cards::Profile, ProfileDirectory};

pub(super) struct Bench {
    pub(super) cx: HeadlessAppContext,
    pub(super) shell: Entity<Shell>,
    pub(super) window: AnyWindowHandle,
    /// Puts things in the store that a window may not ask for.
    #[cfg(test)]
    /// None where the profile is kept as a person's own.
    pub(super) product: Option<zephium_host::product::Fixture>,
}

impl Bench {
    pub(super) fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> anyhow::Result<R> {
        let shell = self.shell.clone();
        self.cx.update_window(self.window, |_, w, cx| {
            shell.update(cx, |s, cx| f(s, w, cx))
        })
    }

    pub(super) fn read<R>(&mut self, f: impl FnOnce(&Shell) -> R) -> R {
        self.cx.read_entity(&self.shell, |s, _| f(s))
    }

    /// Lets saves come back until `done`, checking `always` at each step.
    pub(super) fn settle(
        &mut self,
        always: impl Fn(&Shell) -> bool,
        done: impl Fn(&Shell) -> bool,
    ) -> anyhow::Result<()> {
        let start = std::time::Instant::now();
        loop {
            self.cx.run_until_parked();
            let callbacks = self
                .cx
                .update_window(self.window, |_, w, cx| w.simulate_next_frame(cx))?;
            anyhow::ensure!(self.read(&always), "changed while saving");
            if self.read(&done) {
                return Ok(());
            }
            if start.elapsed() >= Duration::from_secs(20) {
                let (cards, waiting) =
                    self.read(|s| (s.cards().len(), s.waiting_edits.borrow().len()));
                anyhow::bail!("did not settle ({cards} cards, {waiting} pending replies)");
            }
            // The writer uses real threads and disk. Yielding can immediately
            // reschedule this same loop, simulating frames faster than it can save.
            if callbacks == 0 {
                std::thread::sleep(zephium_ui::motion::LOADER_FRAME / 2);
            }
        }
    }

    #[cfg(test)]
    /// What ⌘0 shows, once the view has arrived.
    pub(super) fn everything(&mut self) -> anyhow::Result<(Camera, camera::Area)> {
        self.update(|s, _, cx| s.show_all(cx))?;
        self.cx
            .update_window(self.window, |_, w, cx| w.draw(cx).clear(cx))?;
        let camera = self
            .cx
            .read_entity(&self.shell, |s, cx| s.canvas.read(cx).camera());
        Ok((camera, self.read(Shell::area)))
    }
}

type Renderer = fn() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>>;

/// The window a test runs in.
#[derive(Clone, Copy)]
pub(super) struct Stage {
    pub(super) wide: f32,
    pub(super) high: f32,
    pub(super) look: zephium_ui::Appearance,
    pub(super) renderer: Renderer,
    /// Its profile keeps what a person's own does, as history.
    pub(super) kept: bool,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            wide: 1280.,
            high: 820.,
            look: zephium_ui::Appearance::Light,
            renderer: || Ok(None),
            kept: false,
        }
    }
}

pub(super) fn run(test: impl FnOnce(&mut Bench) -> anyhow::Result<()>) -> anyhow::Result<()> {
    run_on(Stage::default(), test)
}

pub(super) fn run_on(
    stage: Stage,
    test: impl FnOnce(&mut Bench) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let (mut directory, temp) = ProfileDirectory::throwaway()?;
    if stage.kept {
        drop(directory);
        directory = ProfileDirectory::open(temp.path().to_owned())?;
    }
    let profile = runtime.block_on(Profile::prepare(directory))?;
    let (product, writer) = runtime
        .block_on(Product::connect(&profile))
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    #[cfg(test)]
    let fixture = profile.fixture();
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        std::sync::Arc::new(zephium_ui::Assets),
        stage.renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(stage.look, cx);
    });
    let pages: Rc<RefCell<Surfaces>> = Rc::new(RefCell::new(StandIn::new()));
    let mut made = None;
    let window = cx
        .open_window(
            size(stage.wide, stage.high).map(gpui::Pixels::from),
            |window, cx| {
                let shell = cx.new(|cx| Shell::new(product, pages, Chrome::Mac, window, cx));
                made = Some(shell.clone());
                cx.new(|cx| gpui_component::Root::new(shell, window, cx))
            },
        )?
        .into();
    let shell = made.ok_or_else(|| anyhow::anyhow!("no shell"))?;
    cx.update_window(window, |_, w, _| w.activate_window())?;
    cx.run_until_parked();
    let mut bench = Bench {
        cx,
        shell,
        window,
        #[cfg(test)]
        product: fixture,
    };
    let result = test(&mut bench);
    drop(bench);
    let saved = runtime.block_on(writer.finish());
    let closed = runtime.block_on(profile.close());
    result?;
    anyhow::ensure!(saved && closed, "could not finish saves");
    Ok(())
}

use std::cell::Cell;

thread_local! {
    pub(super) static SHELL: Cell<u32> = const { Cell::new(0) };
    pub(super) static SIDE: Cell<u32> = const { Cell::new(0) };
    pub(super) static FIELD: Cell<u32> = const { Cell::new(0) };
}
