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

pub(super) fn with_map(
    check: impl FnOnce(
        &mut search::SearchLayer,
        &mut Context<search::SearchLayer>,
    ) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    run(|b| b.update(|s, _, cx| s.search.update(cx, check))?)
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
fn a_workspace_keeps_its_pictures_while_another_is_shown() -> anyhow::Result<()> {
    run(|b| {
        let id = notes(b, 1)?[0].0;
        let first = b.read(|s| s.workspace());
        let pictured = move |s: &Shell| s.board.borrow().media.picture(id).is_some();
        b.update(|s, w, cx| {
            let picture = media::render(image::RgbaImage::new(2, 2));
            let mut board = s.board.borrow_mut();
            board.media.set_picture(id, picture.into(), cx);
            drop(board);
            s.create_workspace(w, cx);
        })?;
        b.settle(pictured, |s| s.workspace() != first)?;
        b.update(|s, w, cx| s.switch_workspace(first.unwrap(), w, cx))?;
        b.settle(pictured, |s| s.workspace() == first && s.card(id).is_some())?;
        // One that is taken away takes its picture with it.
        b.update(|s, w, cx| s.remove(vec![id], w, cx))?;
        b.settle(|_| true, |s| s.card(id).is_none())?;
        assert!(!b.read(pictured));
        Ok(())
    })
}

#[test]
fn escape_turns_round_a_page_that_was_just_asked_for() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.type_in_field("https://wikipedia.org", w, cx);
        })?;
        let enter = gpui::Keystroke::parse("enter")?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(enter, cx)
        })?;
        assert!(!b.update(|s, w, cx| s.field.focused(w, cx))?);
        b.settle(|_| true, |s| !s.cards().is_empty())?;
        let id = b.read(|s| s.cards()[0].id);
        let place = b.update(|s, w, cx| {
            s.set_travel(Duration::from_secs(4), cx);
            s.open(id, w, cx);
            s.command(Command::Escape, w, cx);
            s.place
        })?;
        assert!(place == Place::Closing(id));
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
fn the_second_page_comes_and_goes_without_a_jump() -> anyhow::Result<()> {
    run(|b| {
        let ids = notes(b, 2)?;
        let (first, second) = (ids[0].0, ids[1].0);
        // In one step, so that no frame of the window moves them as well.
        b.update(|s, w, cx| {
            let wide = s.well().size.width;
            let mut now = std::time::Instant::now();
            let mut walk = |s: &mut Shell, frames: usize| {
                let mut seen = vec![s.first_width(wide)];
                for _ in 0..frames {
                    now += motion::open() / 16;
                    s.move_sides(now);
                    seen.push(s.first_width(wide));
                }
                seen
            };
            s.place = Place::Open(first);
            s.put_beside(second, cx);
            let coming = walk(s, 6);
            assert_eq!(coming[0], wide);
            assert!(coming.windows(2).all(|w| w[1] < w[0]));
            assert_eq!(
                s.first_laid(wide).map(|f| (f.wide, f.comes)),
                Some((wide, true))
            );
            // Turned round on the way it goes back from where it is.
            s.end_beside(w, cx);
            let going = walk(s, 80);
            assert_eq!((going[0], going[80]), (coming[6], wide));
            assert_eq!(s.first_laid(wide), None);
            assert_eq!(s.sides(wide.into(), wide.into()).len(), 1);
        })
    })
}

#[test]
fn each_of_two_pages_answers_its_own_question() -> anyhow::Result<()> {
    use super::ask::{Answer, Question};
    run(|bench| {
        let (first, second) = (CardId::generate(), CardId::generate());
        bench.update(|s, w, cx| {
            s.place = Place::Open(first);
            s.put_beside(second, cx);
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

#[test]
fn late_search_details_leave_the_same_targets_under_the_pointer() -> anyhow::Result<()> {
    use zephium_search::{
        Detail, HiddenPage, PageFailure, Reading, ResultsPage, ResultsSource, Source,
    };
    struct Page;
    impl ResultsSource for Page {
        fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
            Box::pin(async move {
                Ok(ResultsPage {
                    url,
                    html: include_str!("../../../zephium-map/tests/fixtures/results/google.html")
                        .into(),
                    truncated: false,
                })
            })
        }
    }
    run(|b| {
        let page = HiddenPage {
            reader: &Page,
            engine: zephium_core::search::SearchEngine::Google,
        };
        let request =
            zephium_search::Request::new("rust async runtime", zephium_search::Mode::Everything);
        let subject =
            std::sync::Arc::new(tokio::runtime::Handle::current().block_on(page.search(
                request,
                zephium_search::Access::Ordinary,
                |_| {},
            ))?);
        for narrow in [false, true] {
            b.update(|s, _, cx| {
                s.search.update(cx, |layer, cx| {
                    layer.begin(connect::maps::asked(&subject), Point::default(), narrow, cx);
                    layer.fill(None, subject.clone(), Default::default(), cx);
                    layer.finish(None, cx);
                    let places = |layer: &search::SearchLayer| {
                        subject
                            .hits()
                            .iter()
                            .filter_map(|h| layer.slot_of(search::key(&h.first.item.id)))
                            .collect::<Vec<_>>()
                    };
                    let before = places(layer);
                    assert!(before.len() >= 2);
                    for hit in subject.hits().iter().rev() {
                        let detail = Detail {
                            site: Some("A very long site name".into()),
                            price: Some(zephium_search::Money {
                                amount: "12".into(),
                                currency: "USD".into(),
                            }),
                            picture: Some(zephium_search::Picture {
                                url: hit.first.item.url.clone(),
                                width: Some(640),
                                height: Some(480),
                                shape: None,
                            }),
                            ..Default::default()
                        };
                        layer.receive_detail(hit.first.item.url.clone(), Some(detail), cx);
                        assert_eq!(places(layer), before);
                    }
                })
            })?;
        }
        Ok(())
    })
}
