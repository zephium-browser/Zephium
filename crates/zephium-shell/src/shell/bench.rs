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
        #[cfg(windows)]
        let mut start = start;
        // The Windows writer runs on real threads and commits each edit to a
        // FULL synchronous WAL. Track only tickets present at entry. Neither
        // repaints, retries nor new background work can renew the watchdog.
        #[cfg(windows)]
        let mut pending = self.read(|s| s.store.link.feeds().pending.clone());
        #[cfg(windows)]
        let mut outstanding: Vec<_> = pending
            .borrow_and_update()
            .entries
            .iter()
            .map(|p| p.ticket)
            .collect();
        loop {
            self.cx.run_until_parked();
            let _callbacks = self
                .cx
                .update_window(self.window, |_, w, cx| w.simulate_next_frame(cx))?;
            anyhow::ensure!(self.read(&always), "changed while saving");
            if self.read(&done) {
                return Ok(());
            }
            #[cfg(windows)]
            {
                let before = outstanding.len();
                {
                    let state = pending.borrow();
                    outstanding.retain(|ticket| state.entries.iter().any(|p| p.ticket == *ticket));
                }
                if outstanding.len() < before {
                    start = std::time::Instant::now();
                }
                anyhow::ensure!(
                    start.elapsed() < Duration::from_secs(20),
                    "did not settle ({} original saves left, {} cards, {} callbacks)",
                    outstanding.len(),
                    self.read(|s| s.cards().len()),
                    self.read(|s| s.waiting_edits.borrow().len())
                );
                // Wake on a save, but keep pumping frames for unrelated UI work.
                tokio::runtime::Handle::current().block_on(async {
                    let _ = tokio::time::timeout(Duration::from_millis(4), pending.changed()).await;
                });
            }
            #[cfg(not(windows))]
            {
                if start.elapsed() >= Duration::from_secs(20) {
                    let (cards, waiting) =
                        self.read(|s| (s.cards().len(), s.waiting_edits.borrow().len()));
                    anyhow::bail!("did not settle ({cards} cards, {waiting} pending replies)");
                }
                // The writer uses real threads and disk. Yielding can immediately
                // reschedule this same loop, simulating frames faster than it can save.
                if _callbacks == 0 {
                    std::thread::sleep(zephium_ui::motion::LOADER_FRAME / 2);
                }
            }
        }
    }

    #[cfg(test)]
    /// Does this in the store, past what a window may ask for.
    fn stores(&mut self, edit: m::Intent) -> anyhow::Result<Vec<zephium_core::product::Change>> {
        use zephium_host::product::{CanvasEdit, Error};
        let told = |e: Error| anyhow::anyhow!("{e:?}");
        let product = self.product.clone();
        let product = product.ok_or_else(|| anyhow::anyhow!("no product"))?;
        let scope = self.read(|s| s.store.scope().0);
        tokio::runtime::Handle::current().block_on(async {
            // What the window saves by itself may come in between.
            for _ in 0..20 {
                let base = product.snapshot(scope).await.map_err(told)?.revision;
                let edit = CanvasEdit::Intent(edit.clone());
                match product.edit(scope, base, edit).await {
                    Err(Error::Conflict) => {}
                    kept => return Ok(kept.map_err(told)?.changes),
                }
            }
            anyhow::bail!("others keep writing")
        })
    }

    #[cfg(test)]
    /// Opens something as `from` would, and says which it is.
    pub(super) fn opens(&mut self, content: m::Open, from: m::Origin) -> anyhow::Result<CardId> {
        use zephium_core::product::Change;
        let made = self.stores(m::Intent::Open {
            content,
            origin: from,
        })?;
        let mut cards = made.iter().filter_map(|change| match change {
            Change::Card(_, card) => Some(*card),
            _ => None,
        });
        let card = cards.next().ok_or_else(|| anyhow::anyhow!("no card"))?;
        self.settle(|_| true, |s| s.card(card).is_some())?;
        Ok(card)
    }

    #[cfg(all(test, feature = "life-check"))]
    /// The card of what a piece of work put up. It is only in this window.
    pub(super) fn parted(&mut self, of: CardId) -> anyhow::Result<CardId> {
        use std::sync::Arc;
        use zephium_core::product::{Card, ResourceId};
        let id = CardId::generate();
        self.update(|s, _, _| {
            let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
            let work = canvas.run_cards.get(&of).cloned()?;
            let made = Card {
                id,
                kind: CardKind::Answer(ResourceId::generate()),
                origin: m::Origin::Agent(of),
                ..work
            };
            Arc::make_mut(&mut canvas.run_cards).insert(id, made);
            Some(id)
        })?
        .ok_or_else(|| anyhow::anyhow!("no such work"))
    }

    #[cfg(test)]
    /// The card of a coding agent as the host makes it, without an agent
    /// behind it. It stands in the row of `row`, or of what it was given.
    pub(super) fn works(
        &mut self,
        title: &str,
        given: &[CardId],
        row: Option<CardId>,
    ) -> anyhow::Result<CardId> {
        use zephium_core::product::{Change, Owner};
        let known: Vec<CardId> = self.read(|s| s.run_cards().keys().copied().collect());
        let started = self.stores(m::Intent::StartRun {
            owner: Owner::Agent,
            title: title.to_owned(),
            cards: given.to_vec(),
        })?;
        let run = started.iter().find_map(|change| match change {
            Change::Task(id) => Some(*id),
            _ => None,
        });
        let origin = row.or(given.first().copied());
        self.stores(m::Intent::Open {
            content: m::Open::Reference {
                title: title.to_owned(),
                kind: CardKind::AgentSession(run.ok_or_else(|| anyhow::anyhow!("no run"))?),
            },
            origin: origin.map_or(m::Origin::Field, m::Origin::Card),
        })?;
        let new = |s: &Shell| s.run_cards().keys().find(|c| !known.contains(c)).copied();
        self.settle(|_| true, |s| new(s).is_some())?;
        self.read(new).ok_or_else(|| anyhow::anyhow!("no card"))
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
    run_window(stage, Chrome::Mac, false, test)
}

pub(super) fn run_window(
    stage: Stage,
    chrome: Chrome,
    private: bool,
    test: impl FnOnce(&mut Bench) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        window_saved(stage, chrome, private, test)?,
        "could not finish saves"
    );
    Ok(())
}

pub(super) fn window_saved(
    stage: Stage,
    chrome: Chrome,
    private: bool,
    test: impl FnOnce(&mut Bench) -> anyhow::Result<()>,
) -> anyhow::Result<bool> {
    // No test and no picture can start a coding agent of this computer.
    zephium_host::cards::outside::protocol::only_in(vec![]);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let (mut directory, temp) = ProfileDirectory::throwaway()?;
    // A made-up life is written only into a profile that is thrown away.
    #[cfg(all(test, debug_assertions, feature = "life-check"))]
    let life = zephium_host::life::asked();
    #[cfg(not(all(test, debug_assertions, feature = "life-check")))]
    let life: Option<()> = None;
    if stage.kept && life.is_none() {
        drop(directory);
        directory = ProfileDirectory::open(temp.path().to_owned())?;
    }
    #[cfg(all(test, debug_assertions, feature = "life-check"))]
    if let Some(size) = life {
        runtime.block_on(zephium_host::life::furnish(size, &directory))?;
    }
    let profile = runtime.block_on(Profile::prepare(directory))?;
    #[cfg(all(test, debug_assertions, feature = "life-check"))]
    if life.is_some() {
        zephium_host::life::read_runs(&profile);
    }
    let (owner, profile, _private_dir) = if private {
        let (dir, guard) = ProfileDirectory::throwaway()?;
        let child = runtime.block_on(profile.private(dir))?;
        (Some(profile), child, Some(guard))
    } else {
        (None, profile, None)
    };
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
                let shell = cx.new(|cx| Shell::new(product, pages, chrome, window, cx));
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
    let owner_closed = owner.is_none_or(|owner| runtime.block_on(owner.close()));
    result?;
    anyhow::ensure!(closed && owner_closed, "could not close profile");
    Ok(saved)
}

use std::cell::Cell;

thread_local! {
    pub(super) static SHELL: Cell<u32> = const { Cell::new(0) };
    #[cfg(test)]
    pub(super) static ANSWER: Cell<u32> = const { Cell::new(0) };
    pub(super) static SIDE: Cell<u32> = const { Cell::new(0) };
    pub(super) static FIELD: Cell<u32> = const { Cell::new(0) };
}
