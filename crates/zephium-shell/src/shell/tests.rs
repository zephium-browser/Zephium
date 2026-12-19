//! The window over the real product, without a screen.
use super::*;
use crate::pages::StandIn;
use gpui::{size, AnyWindowHandle, HeadlessAppContext};
use zephium_host::{cards::Profile, ProfileDirectory};

struct Bench {
    cx: HeadlessAppContext,
    shell: Entity<Shell>,
    window: AnyWindowHandle,
}

impl Bench {
    fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> anyhow::Result<R> {
        let shell = self.shell.clone();
        self.cx.update_window(self.window, |_, w, cx| {
            shell.update(cx, |s, cx| f(s, w, cx))
        })
    }

    fn read<R>(&mut self, f: impl FnOnce(&Shell) -> R) -> R {
        self.cx.read_entity(&self.shell, |s, _| f(s))
    }

    /// Lets saves come back until `done`, checking `always` at each step.
    fn settle(
        &mut self,
        always: impl Fn(&Shell) -> bool,
        done: impl Fn(&Shell) -> bool,
    ) -> anyhow::Result<()> {
        let start = std::time::Instant::now();
        loop {
            self.cx.run_until_parked();
            self.cx
                .update_window(self.window, |_, w, cx| w.simulate_next_frame(cx))?;
            anyhow::ensure!(self.read(&always), "changed while saving");
            if self.read(&done) {
                return Ok(());
            }
            anyhow::ensure!(start.elapsed() < Duration::from_secs(20), "did not settle");
            std::thread::yield_now();
        }
    }

    /// What ⌘0 shows, once the view has arrived.
    fn everything(&mut self) -> anyhow::Result<(Camera, camera::Area)> {
        self.update(|s, _, cx| s.show_all(cx))?;
        self.cx
            .update_window(self.window, |_, w, cx| w.draw(cx).clear(cx))?;
        let camera = self
            .cx
            .read_entity(&self.shell, |s, cx| s.canvas.read(cx).camera());
        Ok((camera, self.read(Shell::area)))
    }
}

fn run(test: impl FnOnce(&mut Bench) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let (directory, _temp) = ProfileDirectory::throwaway()?;
    let profile = runtime.block_on(Profile::prepare(directory))?;
    let (product, writer) = runtime
        .block_on(Product::connect(&profile))
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        std::sync::Arc::new(zephium_ui::Assets),
        || Ok(None),
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(zephium_ui::Appearance::Light, cx);
    });
    let pages: Rc<RefCell<dyn Pages>> = Rc::new(RefCell::new(StandIn::new()));
    let mut made = None;
    let window = cx
        .open_window(size(1280., 820.).map(gpui::Pixels::from), |window, cx| {
            let shell = cx.new(|cx| Shell::new(product, pages, Chrome::Mac, window, cx));
            made = Some(shell.clone());
            cx.new(|cx| gpui_component::Root::new(shell, window, cx))
        })?
        .into();
    let shell = made.ok_or_else(|| anyhow::anyhow!("no shell"))?;
    let mut bench = Bench { cx, shell, window };
    let result = test(&mut bench);
    drop(bench);
    let saved = runtime.block_on(writer.finish());
    let closed = runtime.block_on(profile.close());
    result?;
    anyhow::ensure!(saved && closed, "could not finish saves");
    Ok(())
}

fn notes(b: &mut Bench, count: usize) -> anyhow::Result<Vec<(CardId, Bounds)>> {
    b.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        for n in 0..count {
            s.new_note(format!("Note {n}"));
        }
    })?;
    b.settle(|_| true, |s| s.cards().len() == count)?;
    b.update(|s, w, cx| s.go_back(w, cx))?;
    b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
    b.settle(|_| true, |s| s.place == Place::Canvas)?;
    Ok(b.read(|s| s.cards().iter().map(|c| (c.id, c.bounds)).collect()))
}

fn put(s: &Shell, moves: &[(CardId, Bounds)], cx: &mut Context<Shell>) {
    let moves = moves
        .iter()
        .map(|(id, b)| (canvas_id(*id), b.rect()))
        .collect();
    s.canvas
        .update(cx, |_, cx| cx.emit(CanvasIntent::Place(moves)));
}

#[test]
fn everything_fits_cards_whose_new_places_are_still_being_saved() -> anyhow::Result<()> {
    run(|b| {
        let moves: Vec<_> = notes(b, 40)?
            .into_iter()
            .zip(0..)
            .map(|((id, old), n)| {
                let (x, y) = (n % 6 * 400, n / 6 * 300);
                (id, Bounds { x, y, ..old })
            })
            .collect();
        let kept = |s: &Shell| {
            moves
                .iter()
                .all(|(id, to)| s.card(*id).is_some_and(|c| c.bounds == *to))
        };
        let saved = |s: &Shell| {
            s.cards()
                .iter()
                .all(|c| c.placed_by == m::PlacedBy::Person && !s.store.unsaved(c))
        };
        // The groups are saved first, from before the cards moved.
        b.update(|s, _, cx| {
            for group in moves.chunks(10) {
                s.group(group.iter().map(|m| m.0).collect());
            }
            put(s, &moves, cx);
        })?;
        assert!(!b.read(saved));
        let (early, area) = b.everything()?;
        for (id, to) in &moves {
            assert!(
                camera::shows(early, to.rect(), area),
                "{id:?} is off screen"
            );
        }
        b.settle(kept, saved)?;
        let (late, _) = b.everything()?;
        assert_eq!((early.center, early.zoom()), (late.center, late.zoom()));
        Ok(())
    })
}

#[test]
fn a_refused_place_returns_and_a_second_step_starts_from_the_first() -> anyhow::Result<()> {
    run(|b| {
        let (id, old) = notes(b, 1)?[0];
        let at = move |s: &Shell| s.card(id).map(|c| c.bounds);
        b.update(|s, _, cx| put(s, &[(id, Bounds { x: i32::MAX, ..old })], cx))?;
        b.settle(|_| true, |s| at(s) == Some(old))?;

        b.update(|s, w, cx| {
            s.focus_canvas(w, cx);
            s.canvas
                .update(cx, |c, _| c.selection.select(canvas_id(id), false));
        })?;
        for _ in 0..3 {
            let key = gpui::Keystroke::parse("alt-right")?;
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
        }
        let x = old.x + 24;
        b.settle(
            |s| at(s).is_some_and(|b| b.x == x),
            |s| s.card(id).is_some_and(|c| !s.store.unsaved(c)),
        )
    })
}

#[test]
fn a_view_that_comes_to_rest_leaves_the_keyboard_with_the_words() -> anyhow::Result<()> {
    run(|b| {
        let (id, _) = notes(b, 1)?[0];
        b.update(|s, w, cx| s.enter_card(id, w, cx))?;
        b.settle(|_| true, |s| s.notes.contains_key(&id))?;
        let writing = |s: &Shell, w: &Window, cx: &gpui::App| {
            let state = s.notes[&id].0.read(cx).state.read(cx);
            state.focus_handle(cx).is_focused(w)
        };
        b.update(|s, w, cx| {
            s.enter_card(id, w, cx);
            assert!(writing(s, w, cx));
            s.arrived(None, w, cx);
            assert!(writing(s, w, cx), "the note lost the keyboard");

            s.field.focus(w, cx);
            s.arrived(None, w, cx);
            assert!(s.field.focused(w, cx), "the field lost the keyboard");

            s.focus.focus(w, cx);
            s.arrived(None, w, cx);
            assert!(s.canvas.read(cx).focus_handle(cx).is_focused(w));
        })
    })
}

#[test]
fn letters_typed_after_a_new_note_go_into_it() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.new_note("Coastal walk".into());
        })?;
        b.settle(|_| true, |s| !s.notes.is_empty() && s.focus_note.is_none())?;
        for _ in 0..3 {
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            b.cx.run_until_parked();
        }
        let text = |b: &mut Bench| {
            b.update(|s, w, cx| {
                let (note, _) = s.notes.values().next().expect("a note");
                let state = note.read(cx).state.read(cx);
                (
                    state.focus_handle(cx).is_focused(w),
                    state.text().to_string(),
                )
            })
        };
        assert_eq!(text(b)?, (true, "Coastal walk".into()));
        let key = gpui::Keystroke::parse("s")?;
        b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
        assert_eq!(text(b)?.1, "Coastal walks");
        Ok(())
    })
}
