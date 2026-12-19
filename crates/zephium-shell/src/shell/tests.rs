//! The window over the real product, without a screen.
use super::*;
use crate::pages::StandIn;
use gpui::{size, AnyWindowHandle, HeadlessAppContext};
use std::sync::Arc;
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
    let pages: Rc<RefCell<Surfaces>> = Rc::new(RefCell::new(StandIn::new()));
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
        // On Windows these are also the browser's keys for back and forward.
        b.cx.update(|cx| {
            cx.bind_keys([gpui::KeyBinding::new(
                "alt-right",
                crate::shell::actions::GoForward,
                Some("Shell"),
            )]);
        });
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
fn the_view_settling_leaves_the_keyboard_to_who_is_typing() -> anyhow::Result<()> {
    run(|b| {
        let typing = b.update(|s, w, cx| {
            s.type_in_field("wikipedia.org", w, cx);
            s.arrived(None, w, cx);
            s.field.focused(w, cx)
        })?;
        assert!(typing);
        // Coming back from a page is what hands it to the canvas.
        let typing = b.update(|s, w, cx| {
            s.place = Place::Closing(CardId::generate());
            s.arrived(None, w, cx);
            s.field.focused(w, cx)
        })?;
        assert!(!typing);
        Ok(())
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

#[test]
fn each_of_two_pages_answers_its_own_question() -> anyhow::Result<()> {
    use super::ask::{Answer, Question};
    run(|bench| {
        let (first, second) = (CardId::generate(), CardId::generate());
        bench.update(|s, w, cx| {
            s.place = Place::Open(first);
            s.put_beside(second, w, cx);
            for (card, id) in [(first, 1), (second, 2)] {
                s.ask(card, id, "a.example".into(), Question::Stuck, w, cx);
            }
            let left = |s: &Shell| s.asking.iter().map(|a| a.id).collect::<Vec<_>>();
            // The person is in the second page.
            assert_eq!(s.asked_page(), Some(second));
            s.answer_at(second, 1, Answer::Proceed, cx);
            assert_eq!(left(s), [1, 2]);
            s.answer(Answer::Cancel, cx);
            assert_eq!(left(s), [1]);
            // Only the other one still asks, and it is not left unseen.
            assert_eq!(s.asked_page(), Some(first));
            s.place = Place::Canvas;
        })
    })
}

fn pages(b: &mut Bench) -> anyhow::Result<(CardId, CardId)> {
    b.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        for url in ["https://a.example/", "https://b.example/"] {
            s.open_page(url.into(), Origin::Field);
        }
    })?;
    b.settle(|_| true, |s| s.cards().len() == 2)?;
    Ok(b.read(|s| (s.cards()[0].id, s.cards()[1].id)))
}

#[cfg(windows)]
#[test]
fn a_press_reaches_either_page_side_by_side() -> anyhow::Result<()> {
    use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
    run(|b| {
        let (first, second) = pages(b)?;
        b.update(|s, w, cx| {
            s.open_both(first, second, w, cx);
            s.top.jump(1.);
        })?;
        b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
        b.settle(|_| true, |s| s.place == Place::Open(first))?;
        b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
        let (origin, sides) = b.update(|s, w, cx| {
            s.focus.focus(w, cx);
            let well = s.well();
            (
                well.origin,
                s.sides(well.size.width.into(), well.size.height.into()),
            )
        })?;
        assert_eq!(sides.len(), 2);
        for (id, room) in sides {
            let position = origin + room.center();
            b.cx.update_window(b.window, |_, w, cx| {
                let down = MouseDownEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                let up = MouseUpEvent {
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })?;
            assert!(
                b.update(|s, w, cx| s.pages.borrow().has_keyboard(id, w, cx))?,
                "press missed the page at {position:?}"
            );
        }
        Ok(())
    })
}

#[test]
fn a_second_request_keeps_the_screen_and_the_window_it_started_with() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        b.update(|s, w, cx| {
            s.place = Place::Open(first);
            s.put_beside(second, w, cx);
            w.toggle_fullscreen();
            for (id, request) in [(first, 1), (second, 1), (second, 2)] {
                let pages = &mut Arc::make_mut(&mut s.store.state).pages;
                let cards = &mut Arc::make_mut(pages).cards;
                cards.clear();
                cards.insert(
                    id,
                    Arc::new(zephium_host::contract::PageState {
                        fills_screen: true,
                        screen_request: request,
                        ..Default::default()
                    }),
                );
                assert_eq!(s.follow_screen(w, cx), Some(id));
                assert!(!s.screen.is_leaving());
                assert!(s.leave_screen(cx));
            }
            Arc::make_mut(&mut s.store.state).pages = Default::default();
            assert_eq!(s.follow_screen(w, cx), None);
            assert!(w.is_fullscreen());
        })
    })
}

#[test]
fn the_window_never_draws_a_departed_page_fullscreen() -> anyhow::Result<()> {
    run(|b| {
        let (id, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.place = Place::Open(id);
            let pages = &mut Arc::make_mut(&mut s.store.state).pages;
            Arc::make_mut(pages).cards.insert(
                id,
                Arc::new(zephium_host::contract::PageState {
                    fills_screen: true,
                    ..Default::default()
                }),
            );
            assert_eq!(s.follow_screen(w, cx), Some(id));
            s.leave_workspace(w, cx);
            assert_eq!(s.follow_screen(w, cx), None);
            assert!(!w.is_fullscreen());
        })
    })
}

#[test]
fn a_page_has_the_screen_until_it_or_the_person_ends_it() -> anyhow::Result<()> {
    use super::ask::Question;
    use zephium_host::contract::PageState;
    run(|bench| {
        let (first, second) = pages(bench)?;
        // What the page says of itself, and what the window makes of it.
        let frame = |b: &mut Bench, asks: Option<CardId>| {
            b.update(|s, _, cx| {
                let pages = &mut Arc::make_mut(&mut s.store.state).pages;
                let cards = &mut Arc::make_mut(pages).cards;
                for id in [first, second] {
                    let page = PageState {
                        fills_screen: asks == Some(id),
                        ..Default::default()
                    };
                    cards.insert(id, Arc::new(page));
                }
                cx.notify();
            })?;
            let full = b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.is_fullscreen()
            })?;
            anyhow::Ok((b.read(|s| s.screen.card()), full))
        };
        bench.update(|s, w, cx| {
            s.place = Place::Open(first);
            s.put_beside(second, w, cx);
        })?;
        let sidebar = bench.read(|s| s.sidebar.target());
        assert_eq!(frame(bench, None)?, (None, false));
        // Either of two pages, and the other is still beside it afterwards.
        for id in [first, second] {
            let other = if id == first { second } else { first };
            bench.update(|s, _, _| s.board.borrow_mut().needed = Some(other))?;
            assert_eq!(frame(bench, Some(id))?, (Some(id), true));
            assert_eq!(bench.read(Shell::front_card), Some(id));
            assert!(bench.read(|s| s.pages.borrow().presented(other)));
            bench.update(|s, _, _| s.board.borrow_mut().needed = None)?;
            assert_eq!(frame(bench, Some(id))?, (Some(id), true));
            assert!(!bench.read(|s| s.pages.borrow().presented(other)));
            frame(bench, None)?;
            assert_eq!(frame(bench, None)?, (None, false));
            assert!(bench.read(|s| s.front.beside.is_some()));
        }
        // Escape asks the page, which need not answer at all.
        frame(bench, Some(first))?;
        assert!(bench.update(|s, _, cx| s.leave_screen(cx))?);
        assert_eq!(frame(bench, Some(first))?, (Some(first), true));
        bench.cx.run_until_parked();
        bench.cx.advance_clock(Duration::from_secs(2));
        bench.cx.run_until_parked();
        for _ in 0..3 {
            frame(bench, Some(first))?;
        }
        assert_eq!(frame(bench, Some(first))?, (None, false));
        frame(bench, None)?;
        // The window's own things over the page end it: here, the field.
        assert_eq!(frame(bench, Some(first))?, (Some(first), true));
        bench.update(|s, w, cx| s.command(Command::Field, w, cx))?;
        frame(bench, Some(first))?;
        assert!(bench.read(|s| s.screen.is_leaving()));
        frame(bench, None)?;
        assert_eq!(frame(bench, None)?, (None, false));
        // A page that waits for an answer doesn't get it, nor one out of sight.
        bench.update(|s, w, cx| s.field.close(w, cx))?;
        bench.update(|s, w, cx| s.ask(first, 1, "a.example".into(), Question::Stuck, w, cx))?;
        assert_eq!(frame(bench, Some(first))?, (None, false));
        frame(bench, None)?;
        bench.update(|s, _, _| {
            s.asking.clear();
            s.place = Place::Canvas;
            s.front.beside = None;
        })?;
        assert_eq!(frame(bench, Some(second))?, (None, false));
        assert_eq!(bench.read(|s| s.sidebar.target()), sidebar);
        Ok(())
    })
}

fn place(s: &Shell, id: CardId, w: &mut Window, cx: &mut Context<Shell>) {
    let at = s.well();
    let live = crate::pages::Live {
        bounds: at,
        clip: at,
        radius: 0.,
        foot: true,
        scale: 1.,
        laid: None,
        order: 0,
    };
    s.pages.borrow_mut().place(id, live, w, cx);
}

#[test]
fn a_new_page_takes_the_keyboard_on_its_first_frame() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, _| s.open_page("https://a.example/".into(), Origin::Field))?;
        b.settle(|_| true, |s| s.cards().len() == 1)?;
        let id = b.read(|s| s.cards()[0].id);
        b.update(|s, w, cx| {
            s.pages.borrow_mut().begin_place(vec![id], w);
            s.arrived(Some(id), w, cx);
            place(s, id, w, cx);
            s.pages.borrow_mut().end_frame(w, cx);
        })?;
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        b.update(|s, w, cx| assert!(s.pages.borrow().has_keyboard(id, w, cx)))
    })
}

#[test]
fn a_late_page_cannot_take_the_keyboard_back() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        b.update(|s, w, cx| {
            for next in [Place::Canvas, Place::Open(second), Place::Open(first)] {
                s.place = Place::Open(first);
                s.focus.focus(w, cx);
                s.pages.borrow_mut().begin_place(vec![first], w);
                s.pages.borrow_mut().focus(first, w, cx);
                place(s, first, w, cx);
                s.place = next;
                if next == Place::Open(first) {
                    s.side.focus.focus(w, cx);
                }
                let before = w.focused(cx);
                s.give_keyboard(w, cx);
                assert!(w.focused(cx) == before);
            }
        })
    })
}

#[test]
fn a_page_no_longer_wanted_cannot_take_the_keyboard_when_it_returns() -> anyhow::Result<()> {
    run(|b| {
        let (id, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.place = Place::Open(id);
            s.focus.focus(w, cx);
            s.pages.borrow_mut().begin_place(vec![id], w);
            s.pages.borrow_mut().focus(id, w, cx);
            s.pages.borrow_mut().begin_place(vec![], w);
            s.pages.borrow_mut().begin_place(vec![id], w);
            place(s, id, w, cx);
            s.give_keyboard(w, cx);
            assert!(s.focus.is_focused(w));
        })
    })
}

#[test]
fn a_slow_second_page_leaves_the_keyboard_to_who_writes_in_the_field() -> anyhow::Result<()> {
    run(|bench| {
        let (first, second) = pages(bench)?;
        // The second page is on screen, and the window follows.
        let there = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
            place(s, second, w, cx);
            s.follow_sides(w, cx);
            s.front.beside.as_ref().is_some_and(|b| b.arrives())
        };
        bench.update(|s, w, cx| {
            s.place = Place::Open(first);
            s.put_beside(second, w, cx);
            s.command(Command::Field, w, cx);
            assert!(s.field.focused(w, cx));
            assert!(there(s, w, cx), "it took the keyboard");
            assert!(s.field.focused(w, cx));
            // The field was put away: now the page may have it.
            s.field.close(w, cx);
            assert!(!there(s, w, cx));
            // Nobody writes: it has the keyboard as soon as it is there.
            s.put_beside(second, w, cx);
            assert!(!there(s, w, cx));
            // Going to the other page or the sidebar cancels the hand-off.
            for sidebar in [false, true] {
                s.put_beside(second, w, cx);
                if sidebar {
                    s.side.focus.focus(w, cx);
                } else {
                    place(s, first, w, cx);
                    s.pages.borrow_mut().focus(first, w, cx);
                }
                let before = w.focused(cx);
                assert!(!there(s, w, cx));
                assert!(w.focused(cx) == before);
            }
            s.front.beside = None;
            s.place = Place::Canvas;
        })
    })
}
