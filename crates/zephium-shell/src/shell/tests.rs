use super::bench::{run, Bench};
use super::conversation::ask::PassageNotice;
use super::conversation::dialogue::{Came, TalkIntent};
use super::*;
use std::sync::Arc;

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
    // A card can reach the projection one frame before its save callback.
    // Wait for note_saved to finish moving the camera before setting a test view.
    b.settle(
        |_| true,
        |s| s.cards().len() == count && s.waiting_edits.borrow().is_empty(),
    )?;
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
fn the_field_keeps_site_destinations_and_refuses_invalid_shortcuts() -> anyhow::Result<()> {
    use super::field::Pick;
    run(|b| {
        b.update(|s, w, cx| {
            // A name is looked up, and its site is one key away.
            s.type_in_field("amazon", w, cx);
            assert!(matches!(
                &s.field.rows[..],
                [field::Row { pick: Pick::Search { .. }, .. }, field::Row { pick: Pick::Go(url), .. }, ..]
                    if url == "https://www.amazon.com/"
            ));
            // What one goes to in order to use it is opened.
            s.type_in_field("github", w, cx);
            assert!(matches!(s.field.rows[0].pick, Pick::App(_) | Pick::Go(_)));
            let query = "coastal walk !videos";
            let video = Pick::Site("https://www.google.com/search?tbm=vid&q=coastal%20walk".into());
            s.type_in_field(query, w, cx);
            assert_eq!(s.field.rows.len(), 1);
            assert_eq!(s.field.rows[0].pick, video);
            assert_eq!(s.spoken_site(query), Some(video));
            for rejected in ["gv /Users/me/Documents", r"!maps C:\notes"] {
                s.type_in_field(rejected, w, cx);
                assert!(s.field.rows.is_empty(), "{rejected}");
                assert!(s.spoken_site(rejected).is_none());
            }
            for long in ["why ".repeat(70), "a".repeat(3000)] {
                s.type_in_field(long.trim(), w, cx);
                assert!(!s.field.rows.is_empty(), "{} bytes", long.len());
            }
        })
    })
}

/// The words of the field may take several lines, and still the arrows go
/// along what is found, as fingers know it.
#[test]
fn the_arrows_go_along_what_the_words_lead_to() -> anyhow::Result<()> {
    use super::field::Pick;
    run(|b| {
        b.cx.update(bind_keys);
        b.update(|s, w, cx| {
            s.new_field(w, cx);
            s.type_in_field("Coastal walk", w, cx);
        })?;
        let press = |b: &mut Bench, key: &'static str| -> anyhow::Result<usize> {
            draw(b)?;
            let key = gpui::Keystroke::parse(key)?;
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
            Ok(b.read(|s| s.field.highlight))
        };
        let rows = b.read(|s| s.field.rows.len());
        assert_eq!(press(b, "up")?, rows - 1);
        assert!(b.read(|s| matches!(s.field.rows[rows - 1].pick, Pick::Engine(_))));
        assert_eq!(press(b, "up")?, rows - 2);
        assert!(b.read(|s| matches!(s.field.rows[rows - 2].pick, Pick::Note(_))));
        press(b, "down")?;
        assert_eq!(press(b, "down")?, 0);
        // Tab turns to the agent and back, and writes nothing.
        press(b, "tab")?;
        assert!(b.read(|s| s.field.agent == Some(true)));
        press(b, "tab")?;
        assert!(b.read(|s| s.field.agent != Some(true)));
        b.update(|s, _, cx| assert_eq!(s.field.text(cx), "Coastal walk"))?;
        // In several lines for the agent they belong to the words.
        b.update(|s, w, cx| {
            s.turn_agent(true, w, cx);
            s.write_in_field("One line\nand another", w, cx);
        })?;
        for _ in 0..3 {
            draw(b)?;
        }
        let at = b.read(|s| s.field.highlight);
        assert_eq!(press(b, "up")?, at);
        Ok(())
    })
}

#[test]
fn explicit_destinations_do_not_become_web_queries() -> anyhow::Result<()> {
    use super::field::Pick;
    run(|b| {
        b.update(|s, w, cx| {
            s.field.agent = Some(true);
            s.type_in_field("apple.com/support", w, cx);
            assert!(matches!(
                &s.field.rows[..],
                [field::Row { pick: Pick::Go(url), .. }] if url == "https://apple.com/support"
            ));
            for key in ["yt", "w", "gh"] {
                s.type_in_field(&format!("{key} "), w, cx);
                assert!(matches!(s.field.rows[0].pick, Pick::Site(_)));
                s.type_in_field(key, w, cx);
                assert!(!matches!(s.field.rows[0].pick, Pick::Site(_)));
            }
            s.type_in_field("12 mi in km", w, cx);
            assert!(matches!(s.field.rows[0].pick, Pick::Copy(_)));
        })
    })
}

#[test]
fn arriving_frames_an_unseen_map_only_once() -> anyhow::Result<()> {
    run(|b| {
        draw(b)?;
        let far = Camera::new(Point::new(-9000., -9000.), 1.);
        let subject = zephium_search::replay(
            zephium_search::Request::new(
                "rust programming language",
                zephium_search::Mode::Everything,
            ),
            [include_bytes!("../../../zephium-search/tests/fixtures/rust.sse").as_slice()],
            |_| {},
        )?;
        let id = CardId::generate();
        let arrive = |s: &mut Shell, cx: &mut Context<Shell>| {
            s.canvas.update(cx, |c, cx| c.set_camera(far, cx));
            s.left = s.workspace();
            s.come_in(cx);
        };
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.begin_search(
                search::Search {
                    query: "rust programming language".into(),
                    mode: search::Mode::Everything,
                },
                cx,
            );
            s.search.update(cx, |l, cx| {
                l.fill(Some(id), Arc::new(subject), cx);
                l.finish(None, cx);
            });
            // The workspace transition replaces the pending map glide before a frame.
            assert!(s.search.read(cx).unseen());
            arrive(s, cx);
            let r = s.search.read(cx).bounds().unwrap();
            let camera = s.canvas.read(cx).camera();
            assert!(
                camera::shows(camera, r, s.area()),
                "{camera:?} {r:?} free {:?} unseen {} travel {}",
                s.area().free,
                s.search.read(cx).unseen(),
                s.canvas.read(cx).travelling()
            );
        })?;
        draw(b)?;
        draw(b)?;
        b.update(|s, _, cx| {
            assert!(!s.search.read(cx).unseen());
            arrive(s, cx);
            assert_eq!(s.canvas.read(cx).camera(), far);
        })
    })
}

/// The person goes to another workspace and comes back.
#[test]
fn a_search_is_open_again_after_a_visit_elsewhere() -> anyhow::Result<()> {
    use zephium_core::home::SearchId;
    let words = "rust programming language";
    let subject = Arc::new(zephium_search::replay(
        zephium_search::Request::new(words, zephium_search::Mode::Everything),
        [include_bytes!("../../../zephium-search/tests/fixtures/rust.sse").as_slice()],
        |_| {},
    )?);
    let search = || search::Search {
        query: words.into(),
        mode: search::Mode::Everything,
    };
    // Left before it was found, and left once it was read.
    for read in [false, true] {
        run(|b| {
            draw(b)?;
            let id = CardId::generate();
            // The host keeps it, whether or not anyone looks.
            let kept = |s: &mut Shell| {
                let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
                let card = m::Card {
                    id,
                    kind: CardKind::Search(SearchId::generate()),
                    title: words.into(),
                    origin: Origin::Field,
                    group: m::GroupId::generate(),
                    bounds: Bounds {
                        x: 0,
                        y: 0,
                        width: 360,
                        height: 200,
                    },
                    placed_by: m::PlacedBy::System,
                    open: false,
                    changed: 1,
                };
                canvas.cards = vec![Arc::new(card)].into();
                Arc::make_mut(&mut canvas.bindings).cards.insert(id, 1);
                Arc::make_mut(&mut canvas.searches).insert(id, subject.clone());
            };
            let mut left = None;
            b.update(|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.begin_search(search(), cx);
                if read {
                    kept(s);
                    s.search.update(cx, |l, cx| {
                        l.fill(Some(id), subject.clone(), cx);
                        l.finish(None, cx);
                    });
                }
            })?;
            for _ in 0..3 {
                draw(b)?;
            }
            b.update(|s, w, cx| {
                assert_eq!(s.search.read(cx).unseen(), !read);
                left = Some(s.search.read(cx).bounds());
                s.disconnect_workspace(w, cx);
                assert!(!s.search.read(cx).is_shown());
            })?;
            draw(b)?;
            b.update(|s, _, cx| {
                if !read {
                    kept(s);
                }
                s.restore_map(cx);
                s.settle_rows(cx);
                s.frame_cards(cx);
                s.left = s.workspace();
                s.come_in(cx);
            })?;
            // What was seen of its pages comes first.
            b.settle(|_| true, |s| s.connected.map.current == Some(id))?;
            for _ in 0..3 {
                draw(b)?;
            }
            b.update(|s, _, cx| {
                let layer = s.search.read(cx);
                assert_eq!(layer.card(), Some(id), "read before {read}");
                assert!(s.current_search(id) && !layer.unseen());
                let (camera, open) = (s.canvas.read(cx).camera(), layer.bounds());
                assert!(open.is_some_and(|r| camera::shows(camera, r, s.area())));
                if read {
                    // It stands where it stood, as large as it was.
                    assert_eq!(Some(open), left);
                }
            })
        })?;
    }
    Ok(())
}

/// The engine asks the person something on its own page before it answers.
#[test]
fn a_search_goes_on_once_the_engine_was_answered() -> anyhow::Result<()> {
    let asked = || SearchAsked {
        depth: zephium_search::Depth::Engine,
        query: "rust language".into(),
        mode: search::Mode::Everything,
    };
    let results = "https://www.google.com/search?q=rust+language";
    run(|b| {
        draw(b)?;
        b.update(|s, _, cx| {
            let leave = |s: &mut Shell, waits, cx: &mut Context<Shell>| {
                s.leave_for_engine(results.parse().unwrap(), waits, cx);
                assert!(!s.search.read(cx).is_shown());
            };
            // Nothing was wanted, or it is still wanted, or they looked for
            // something else there.
            for (waits, page) in [
                (None, results),
                (
                    Some(asked()),
                    "https://consent.google.com/ml?q=rust+language",
                ),
                (Some(asked()), "https://www.google.com/search?q=go+language"),
            ] {
                leave(s, waits, cx);
                assert!(s.answered_engine(page).is_none(), "{page}");
            }
            leave(s, Some(asked()), cx);
            // It waits only on the page that was opened for it.
            assert!(!s.waits_on(CardId::generate()));
            let answered = s.answered_engine(results).expect("it was answered");
            s.ask_again(&answered, cx);
            assert!(s.search.read(cx).is_shown());
            // The page they went to instead asks nothing.
            leave(s, Some(asked()), cx);
            for (page, asks) in [
                ("https://consent.google.com/ml?q=rust+language", true),
                ("https://www.google.com/sorry/index", true),
                ("https://example.com/", false),
                ("https://google.com.example/", false),
            ] {
                assert_eq!(s.asks_first(page), asks, "{page}");
            }
            // Once is enough.
            leave(s, None, cx);
            assert!(s.answered_engine(results).is_none());
        })
    })
}

/// The engine sent them to its own page, and they closed it: the day is there
/// again, not an empty canvas around a search nobody sees.
#[test]
fn a_search_that_found_nothing_leaves_nothing_behind() -> anyhow::Result<()> {
    let page = "https://www.google.com/search?q=orchards";
    run(|b| {
        draw(b)?;
        let (scope, revision) = b.update(|s, _, cx| {
            assert!(s.only_day(cx));
            s.store.scope()
        })?;
        // The host makes its card, as it does for every search.
        let open = zephium_host::product::CanvasEdit::Intent(Intent::Open {
            content: Open::Search("orchards".into()),
            origin: Origin::Field,
        });
        let product = b.product.as_ref().unwrap();
        let made = tokio::runtime::Handle::current().block_on(product.edit(scope, revision, open));
        assert!(made.is_ok());
        b.settle(|_| true, |s| s.cards().len() == 1)?;
        b.update(|s, _, cx| {
            let words = zephium_search::Request::new("orchards", zephium_search::Mode::Everything);
            let empty = b"event: start\ndata: {\"search\":\"s\",\"expect\":[]}\n\nevent: done\ndata: {\"cost\":{}}\n\n";
            let nothing = zephium_search::replay(words, [empty.as_slice()], |_| {}).unwrap();
            let nothing = Arc::new(nothing);
            let id = s.cards()[0].id;
            s.begin_search(
                search::Search {
                    query: "orchards".into(),
                    mode: search::Mode::Everything,
                },
                cx,
            );
            s.search.update(cx, |l, cx| l.fill(Some(id), nothing, cx));
            s.leave_for_engine(page.parse().unwrap(), None, cx);
        })?;
        let opened = |s: &Shell| {
            let mut cards = s.cards().iter();
            s.cards().len() == 1 && cards.all(|c| matches!(c.kind, CardKind::Page(_)))
        };
        b.settle(|_| true, opened)?;
        b.update(|s, _, _| {
            let id = s.cards()[0].id;
            s.enqueue(m::Ask::Remove(vec![id]));
        })?;
        b.settle(|_| true, |s| s.cards().is_empty())?;
        b.update(|s, _, cx| assert!(s.only_day(cx)))
    })
}

/// The launcher draws what the window under it shows. This window hears what
/// the workspace answers in its own window all the same, and goes on hearing
/// it when the other one has closed.
#[test]
fn a_window_that_looks_at_this_one_takes_nothing_from_it() -> anyhow::Result<()> {
    use gpui::{IntoElement, Render};
    struct Looks(Entity<Shell>);
    impl Render for Looks {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let _ = self.0.read(cx).over_front();
            gpui::Empty
        }
    }
    run(|b| {
        pages(b)?;
        let shell = b.shell.clone();
        let side = zephium_ui::tokens::size::find();
        let size = gpui::size(side, side);
        let other: gpui::AnyWindowHandle =
            b.cx.open_window(size, |_, cx| cx.new(|_| Looks(shell)))?
                .into();
        b.cx.update_window(other, |_, w, cx| w.draw(cx).clear(cx))?;
        let heard = std::rc::Rc::new(std::cell::Cell::new(None));
        let hears = heard.clone();
        b.update(|_, w, cx| {
            cx.spawn_in(w, async move |this, cx| {
                hears.set(this.update_in(cx, |_, w, _| w.window_handle()).ok());
            })
            .detach();
        })?;
        b.cx.run_until_parked();
        assert_eq!(heard.get(), Some(b.window));
        b.cx.update_window(other, |_, w, _| w.remove_window())?;
        b.update(|s, _, _| s.open_page("https://c.example/".into(), Origin::Field))?;
        b.settle(
            |_| true,
            |s| s.cards().len() == 3 && s.waiting_edits.borrow().is_empty(),
        )
    })
}

/// The address key takes all that is in the field, also what was left there,
/// and takes it again when it is pressed again.
#[test]
fn the_address_key_selects_what_is_left_in_the_field() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        for page in [true, false] {
            b.update(|s, w, cx| {
                if page {
                    s.show_page(first, w, cx);
                } else {
                    s.leave_card(true, w, cx);
                }
                s.command(Command::Field, w, cx);
                s.write_in_field("left here", w, cx);
                s.field.close(w, cx);
                for _ in 0..2 {
                    s.command(Command::Field, w, cx);
                    s.field.input.update(cx, |input, cx| {
                        assert_eq!(input.value().as_ref(), "left here", "page {page}");
                        assert_eq!(input.selected_range(), 0..9, "page {page}");
                        input.set_selected_range_with_direction(4..4, false, cx);
                    });
                }
            })?;
        }
        Ok(())
    })
}

/// A document's card holds only its file, so an address typed over it opens
/// beside it. Nothing that was asked for ends without a word.
#[test]
fn an_address_the_open_page_refuses_opens_a_page_of_its_own() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(first, w, cx);
            s.command(Command::Field, w, cx);
            // No page is behind a stand-in, so it takes no address.
            s.pick(field::Pick::Go("https://c.example/".into()), w, cx);
        })?;
        b.settle(
            |_| true,
            |s| s.cards().len() == 3 && s.waiting_edits.borrow().is_empty(),
        )
    })
}

/// A search tells of its card before the workspace does.
#[test]
fn a_search_stays_open_until_its_card_is_there() -> anyhow::Result<()> {
    use zephium_core::home::SearchId;
    let words = "rust programming language";
    let subject = zephium_search::replay(
        zephium_search::Request::new(words, zephium_search::Mode::Everything),
        [include_bytes!("../../../zephium-search/tests/fixtures/rust.sse").as_slice()],
        |_| {},
    )?;
    run(|b| {
        draw(b)?;
        let id = CardId::generate();
        let search = search::Search {
            query: words.into(),
            mode: search::Mode::Everything,
        };
        let open = |s: &Shell, cx: &gpui::App| s.search.read(cx).card() == Some(id);
        b.update(|s, _, cx| {
            s.begin_search(search, cx);
            s.fill_search(
                &s.search.clone(),
                id,
                search::reads::Prepared::new(subject),
                cx,
            );
            s.search.update(cx, |l, cx| l.finish(None, cx));
            assert!(open(s, cx), "it closed before its card came");
            // Something else changes meanwhile.
            s.restore_map(cx);
            assert!(open(s, cx) && s.current_search(id));
        })?;
        draw(b)?;
        b.update(|s, _, cx| {
            let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
            canvas.cards = vec![Arc::new(m::Card {
                id,
                kind: CardKind::Search(SearchId::generate()),
                title: words.into(),
                origin: Origin::Field,
                group: m::GroupId::generate(),
                bounds: Bounds {
                    x: 0,
                    y: 0,
                    width: 360,
                    height: 200,
                },
                placed_by: m::PlacedBy::System,
                open: false,
                changed: 1,
            })]
            .into();
            Arc::make_mut(&mut canvas.bindings).cards.insert(id, 1);
            s.link_search(cx);
            s.restore_map(cx);
            assert!(open(s, cx));
            // Now it is closed for good.
            let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
            canvas.cards = vec![].into();
            Arc::make_mut(&mut canvas.bindings).cards.remove(&id);
            s.link_search(cx);
            assert!(!s.search.read(cx).is_shown());
        })
    })
}

#[test]
fn late_memory_keeps_the_selected_site_or_search() -> anyhow::Result<()> {
    use super::field::Pick;
    use zephium_core::product::{FieldEntry, FieldTarget};
    use zephium_host::{
        memory::{Memory, Mind},
        owner::State,
    };

    const HOME: &str = "https://www.amazon.com/";
    run(|b| {
        b.update(|s, w, cx| {
            let scope = s.store.scope().0;
            let card = CardId::generate();
            let target = FieldTarget::Card(scope.space, scope.workspace.unwrap(), card);
            let mut frame = s.store.link.latest();
            let mut publish =
                |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>, url: Option<&str>| {
                    let rows = url
                        .into_iter()
                        .map(|address| FieldEntry {
                            title: "Amazon".into(),
                            address: address.to_owned(),
                            target: target.clone(),
                        })
                        .collect::<Vec<_>>();
                    let revision = frame.memory.revision + 1;
                    Arc::make_mut(&mut frame).memory = Arc::new(State {
                        revision,
                        value: Arc::new(Mind {
                            pages: Arc::new(Memory::new(rows, vec![])),
                            ..Default::default()
                        }),
                        error: None,
                    });
                    s.browser_changed(&frame, w, cx);
                };
            for (url, search) in [(HOME, false), (HOME, true), ("https://amazon.com/", false)] {
                publish(s, w, cx, None);
                s.type_in_field("amazon", w, cx);
                assert!(matches!(s.field.rows[0].pick, Pick::Search { .. }));
                assert_eq!(s.field.rows[1].pick, Pick::Go(HOME.into()));
                s.field.highlight = usize::from(!search);
                let before = s.field.rows[s.field.highlight].pick.clone();
                publish(s, w, cx, Some(url));
                assert!(s.field.rows.iter().any(|row| row.pick == Pick::Card(card)));
                assert_eq!(s.field.rows[s.field.highlight].pick, before);
                s.type_in_field("amazon", w, cx);
                assert_eq!(s.field.rows[0].pick, Pick::Card(card));
            }
        })
    })
}

#[test]
fn refreshing_the_field_keeps_return_on_the_visible_destination() -> anyhow::Result<()> {
    use super::field::Pick;
    use zephium_host::{memory::Mind, owner::State};
    run(|b| {
        b.update(|s, w, cx| {
            // Start before the app matches arrive, even when the real reader
            // has already delivered them without a frame.
            let latest = s.store.link.latest();
            let mut initial = latest.clone();
            Arc::make_mut(&mut initial).memory = Arc::new(State {
                revision: 0,
                value: Arc::new(Mind::default()),
                error: None,
            });
            s.browser_changed(&initial, w, cx);
            s.type_in_field("you", w, cx);
            assert!(matches!(s.field.rows[0].pick, Pick::Search { .. }));
            let site = s.field.rows[1].pick.clone();
            assert!(matches!(&site, Pick::Go(url) if url == "https://www.youtube.com/"));
            // A refresh can add a row above the previously selected first one.
            s.field.rows.remove(0);
            s.recalled(cx);
            assert_eq!(s.field.rows[s.field.highlight].pick, site);
            s.field_escape(w, cx);
            assert!(s.field.folded);
            s.accept_field(w, cx);
            assert!(s.field.open && !s.field.folded);
            assert_eq!(s.field.rows[s.field.highlight].pick, site);
            s.browser_changed(&latest, w, cx);
            assert_eq!(s.field.rows[s.field.highlight].pick, site);
        })
    })
}

#[test]
fn a_question_about_a_search_carries_it_and_its_words() -> anyhow::Result<()> {
    run(|b| {
        let card = notes(b, 1)?[0].0;
        b.update(|s, w, cx| {
            s.type_in_field("something else", w, cx);
            s.ask_about(card, "best kettle", w, cx);
            assert!(s.field.open);
            assert_eq!(
                (s.field.agent, &s.field.attached),
                (Some(true), &vec![card])
            );
            // Return asks them, and the first letter takes their place.
            let input = s.field.input.read(cx);
            assert_eq!(input.value(), "best kettle");
            assert_eq!(input.selected_range(), 0.."best kettle".len());
        })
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
        // Coming back from a page is what hands it to the canvas, from a field
        // that was put away as the page was left. One opened since keeps it.
        for open in [true, false] {
            let typing = b.update(|s, w, cx| {
                if !open {
                    s.field.close(w, cx);
                }
                s.place = Place::Closing(CardId::generate());
                s.arrived(None, w, cx);
                s.field.focused(w, cx)
            })?;
            assert_eq!(typing, open);
        }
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
fn a_closed_page_leads_back_to_what_was_seen_before_it() -> anyhow::Result<()> {
    use super::search::tests::{found, KETTLES};
    fn press(b: &mut Bench, key: &'static str) -> anyhow::Result<()> {
        let key = gpui::Keystroke::parse(key)?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(key, cx)
        })?;
        Ok(())
    }
    fn visit(b: &mut Bench, address: &str) -> anyhow::Result<CardId> {
        let before = b.read(|s| s.place.card());
        b.update(|s, w, cx| s.type_in_field(address, w, cx))?;
        press(b, "enter")?;
        let is_there = |s: &Shell| matches!(s.place, Place::Open(id) if Some(id) != before);
        b.settle(|_| true, is_there)?;
        draw(b)?;
        b.read(|s| s.place.card())
            .ok_or_else(|| anyhow::anyhow!("no page"))
    }
    /// The view, and what of the searches is in it.
    fn seen(b: &mut Bench) -> anyhow::Result<(Camera, usize)> {
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        while b.update(|s, _, cx| s.canvas.read(cx).travelling())? {
            draw(b)?;
        }
        draw(b)?;
        b.update(|s, _, cx| {
            let now = s.canvas.read(cx).camera();
            let there = s.rows.laid.rows.iter().map(|row| row.rect);
            let there = there.filter(|r| camera::sees(now, *r, s.area()));
            (now, there.count())
        })
    }
    run(|b| {
        b.cx.update(bind_keys);
        for words in ["obsidian", "inception", "tesla", "lisbon"] {
            let subject = found(words, KETTLES)?;
            super::pictures::search::show(b, words, (*subject).clone(), None, false)?;
        }
        let before = seen(b)?;
        assert!(before.1 >= 1, "{before:?}");
        let close = if cfg!(windows) { "ctrl-w" } else { "cmd-w" };
        for way in [close, "escape", "back"] {
            let page = visit(b, "https://wikipedia.org")?;
            match way {
                // The button that leaves a page.
                "back" => b.update(|s, w, cx| s.go_back(w, cx))?,
                key => press(b, key)?,
            }
            let now = seen(b)?;
            // One that still stands is come back to, where what they saw before
            // it does not show it.
            let is_at_it = b.read(|s| {
                let at = s.rows.laid.things.get(&canvas_id(page));
                at.is_some_and(|at| camera::sees(now.0, *at, s.area()))
            });
            let is_back = now.0 == before.0 || way != close && is_at_it;
            assert!(is_back && now.1 >= 1, "{way} {now:?} {before:?}");
            // One that was only left still stands, and is not needed again.
            b.update(|s, w, cx| {
                if s.card(page).is_some() {
                    s.remove(vec![page], w, cx);
                }
            })?;
            b.settle(|_| true, |s| s.card(page).is_none())?;
        }
        // One after another, and both at once.
        let before = seen(b)?;
        visit(b, "https://wikipedia.org")?;
        press(b, close)?;
        assert_eq!(seen(b)?.0, before.0);
        let first = visit(b, "https://wikipedia.org")?;
        let second = visit(b, "https://example.org")?;
        press(b, close)?;
        b.settle(|_| true, |s| s.card(second).is_none())?;
        b.settle(|_| true, |s| s.place == Place::Open(first))?;
        press(b, close)?;
        assert_eq!(seen(b)?.0, before.0);
        // What was looked at since is what they come back to.
        let page = visit(b, "https://wikipedia.org")?;
        press(b, "escape")?;
        seen(b)?;
        let stands = b.read(|s| s.rows.laid.things.get(&canvas_id(page)).copied());
        let stands = stands.unwrap_or_default().center();
        let since = Camera::new(stands + Point::new(40., -90.), 0.8);
        b.update(|s, w, cx| {
            s.canvas.update(cx, |c, cx| c.set_camera(since, cx));
            s.open(page, w, cx);
        })?;
        b.settle(|_| true, |s| s.place == Place::Open(page))?;
        press(b, close)?;
        assert_eq!(seen(b)?.0, since);
        // Nobody comes back to a place where nothing is.
        let empty = Camera::new(before.0.center + Point::new(90_000., 0.), 1.);
        b.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.set_camera(empty, cx)))?;
        visit(b, "https://wikipedia.org")?;
        press(b, close)?;
        assert!(seen(b)?.1 >= 1);
        Ok(())
    })
}

#[test]
fn the_keys_mean_the_page_just_opened_from_a_search() -> anyhow::Result<()> {
    use super::search::tests::{found, KETTLES};
    run(|b| {
        b.cx.update(bind_keys);
        let subject = found("descale a kettle", KETTLES)?;
        let (search, _) =
            super::pictures::search::show(b, "kettle", (*subject).clone(), None, false)?;
        let old = notes_here(b)?;
        for key in [if cfg!(windows) { "ctrl-w" } else { "cmd-w" }, "escape"] {
            let result =
                b.update(|s, _, cx| s.search.read(cx).key_of("Descale it with vinegar"))?;
            let result = result.ok_or_else(|| anyhow::anyhow!("nothing found"))?;
            let leaves = key == "escape";
            let there = b.read(|s| s.cards().len());
            b.update(|s, _, cx| {
                // Something else was chosen before.
                s.select(old, cx);
                let page = Open::Page {
                    url: "https://one.example/a".into(),
                    title: "Descale it with vinegar".into(),
                };
                s.save_result(search, result, super::search::Wish::Open, page, None);
            })?;
            b.settle(|_| true, |s| s.cards().len() > there)?;
            b.settle(|_| true, |s| s.board.borrow().in_use.is_some())?;
            let page = b.read(|s| s.board.borrow().in_use);
            let page = page.ok_or_else(|| anyhow::anyhow!("no page"))?;
            draw(b)?;
            b.update(|s, w, cx| {
                s.set_travel(Duration::ZERO, cx);
                w.refresh();
            })?;
            b.settle(|_| true, |s| s.pages.borrow().presented(page))?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| {
                assert!(s.pages.borrow().has_keyboard(page, w, cx));
            })?;
            let key = gpui::Keystroke::parse(key)?;
            b.cx.update_window(b.window, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(key, cx)
            })?;
            if leaves {
                // It is left where it stands, and what was found is seen again.
                b.settle(|_| true, |s| s.board.borrow().in_use.is_none())?;
                draw(b)?;
                b.update(|s, w, cx| {
                    assert!(s.card(page).is_some() && s.search.read(cx).has(search));
                    let found = s.search.read(cx).bounds().unwrap();
                    let now = s.canvas.read(cx).heading();
                    assert!(camera::sees(now, found, s.area()));
                    s.remove(vec![page], w, cx);
                })?;
            }
            b.settle(|_| true, |s| s.card(page).is_none())?;
            assert!(b.read(|s| s.card(search).is_some() && s.card(old).is_some()));
            draw(b)?;
            // With nothing open and nothing chosen it closes nothing.
            b.update(|s, w, cx| {
                assert_eq!(s.board.borrow().in_use, None);
                s.command(Command::Close, w, cx);
            })?;
            assert!(b.read(|s| s.card(search).is_some() && s.card(old).is_some()));
        }
        Ok(())
    })
}

/// Also where one of them was opened before and stands there already.
#[test]
fn pages_chosen_in_a_search_open_beside_each_other() -> anyhow::Result<()> {
    use super::search::tests::{found, KETTLES};
    run(|b| {
        b.cx.update(bind_keys);
        let subject = found("descale a kettle", KETTLES)?;
        super::pictures::search::show(b, "kettle", (*subject).clone(), None, false)?;
        b.update(|s, _, cx| {
            s.search.update(cx, |l, cx| {
                let pages = l.spoken_pages();
                assert!(l.spoken_result(1, &pages, cx));
            });
        })?;
        b.settle(|_| true, |s| s.board.borrow().in_use.is_some())?;
        b.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            w.refresh();
        })?;
        let page = b.read(|s| s.board.borrow().in_use).unwrap();
        b.settle(|_| true, |s| s.pages.borrow().presented(page))?;
        draw(b)?;
        draw(b)?;
        let focus = b.update(|s, _, cx| s.search.read(cx).focus())?;
        let press = |b: &mut Bench, name: &'static str| {
            let key = gpui::Keystroke::parse(name).unwrap();
            let focus = focus.clone();
            b.cx.update_window(b.window, move |_, w, cx| {
                focus.focus(w, cx);
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(key, cx)
            })
        };
        // The page has the keys until then.
        press(b, "down")?;
        for page in 0..3 {
            b.update(|s, _, cx| s.search.update(cx, |l, cx| l.go_to_page(page, cx)))?;
            press(b, "space")?;
        }
        press(b, "enter")?;
        b.settle(|_| true, |s| s.beside_cards().len() == 3)?;
        Ok(())
    })
}

/// A note that lies on the canvas, for what must stay as it is.
fn notes_here(b: &mut Bench) -> anyhow::Result<CardId> {
    let there = b.read(|s| s.cards().len());
    b.update(|s, _, _| s.new_note("Kept".into()))?;
    b.settle(
        |_| true,
        |s| s.cards().len() > there && s.waiting_edits.borrow().is_empty(),
    )?;
    b.update(|s, w, cx| s.go_back(w, cx))?;
    draw(b)?;
    b.settle(|_| true, |s| s.place == Place::Canvas)?;
    let notes = |s: &Shell| s.cards().iter().map(|c| c.id).max_by_key(|id| id.bytes());
    b.read(notes).ok_or_else(|| anyhow::anyhow!("no note"))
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
                let note = note.read(cx);
                (note.is_written(w, cx), note.text().to_string())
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
fn a_note_added_out_of_sight_has_the_keyboard_once_it_is_reached() -> anyhow::Result<()> {
    run(|b| {
        b.cx.update(bind_keys);
        b.update(|s, _, cx| {
            s.set_travel(motion::open(), cx);
            let far = Camera::new(Point::new(40_000., 40_000.), 1.);
            s.canvas.update(cx, |c, cx| c.set_camera(far, cx));
        })?;
        b.update(|s, _, _| s.new_note(String::new()))?;
        b.settle(|_| true, |s| !s.notes.is_empty())?;
        // The note was read while the view was still on its way to it.
        for _ in 0..3 {
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            b.cx.advance_clock(Duration::from_secs(1));
            b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
            b.cx.run_until_parked();
        }
        let written = b.update(|s, w, cx| {
            assert!(!s.canvas.read(cx).travelling());
            let note = s.notes.values().next().expect("the note was read");
            note.0.read(cx).is_written(w, cx)
        })?;
        assert!(written);
        Ok(())
    })
}

#[test]
fn a_new_note_left_without_a_word_is_gone_again() -> anyhow::Result<()> {
    run(|b| {
        b.cx.update(bind_keys);
        b.update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
        let add = |b: &mut Bench, had: usize| {
            b.update(|s, _, _| s.new_note(String::new()))?;
            b.settle(
                |_| true,
                |s| s.cards().len() > had && s.notes.len() > had && s.focus_note.is_none(),
            )?;
            for _ in 0..3 {
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
                b.cx.run_until_parked();
            }
            anyhow::Ok(())
        };
        let press = |b: &mut Bench, key: &'static str| {
            let key = gpui::Keystroke::parse(key)?;
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))
        };
        add(b, 0)?;
        press(b, "escape")?;
        b.settle(|_| true, |s| s.cards().is_empty())?;
        // One that held a word stays, also when nothing is left of it.
        add(b, 0)?;
        press(b, "a")?;
        press(b, "backspace")?;
        press(b, "escape")?;
        b.cx.run_until_parked();
        assert_eq!(b.read(|s| (s.cards().len(), s.fresh_note)), (1, None));
        // So does one that was there before.
        add(b, 1)?;
        b.update(|s, _, _| s.fresh_note = None)?;
        press(b, "escape")?;
        b.cx.run_until_parked();
        assert_eq!(b.read(|s| s.cards().len()), 2);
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
            s.put_beside(second, w, cx);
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

#[test]
fn a_page_used_on_the_canvas_and_then_opened_leaves_on_the_first_escape() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.use_here(Some(first), w, cx);
            s.open(first, w, cx);
        })?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert_eq!(s.place, Place::Open(first));
            s.command(Command::Escape, w, cx);
            assert_ne!(s.place, Place::Open(first));
        })
    })
}

fn pages_on_canvas(b: &mut Bench) -> anyhow::Result<(CardId, CardId)> {
    let ids = pages(b)?;
    b.update(|s, w, cx| s.leave_card(false, w, cx))?;
    b.settle(|_| true, |s| s.place == Place::Canvas)?;
    draw(b)?;
    Ok(ids)
}

#[test]
fn the_live_cards_question_takes_the_keyboard_and_escape_refuses() -> anyhow::Result<()> {
    run(|b| {
        let (first, other) = pages_on_canvas(b)?;
        b.update(|s, w, cx| s.use_here(Some(first), w, cx))?;
        draw(b)?;
        // Placement hands the keyboard to the page on the next frame.
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        b.update(|s, w, cx| {
            assert!(s.pages.borrow().presented(first));
            assert!(s.pages.borrow().has_keyboard(first, w, cx));
            let question = ask::Question::Access(ask::Access::Microphone);
            s.ask(other, 1, "b.example".into(), question.clone(), w, cx);
            assert_eq!(s.asked_page(), None);
            assert!(s.pages.borrow().has_keyboard(first, w, cx));
            s.withdraw(other, 1, cx);
            s.ask(first, 2, "a.example".into(), question, w, cx);
            assert_eq!(s.asked_page(), Some(first));
            assert!(!s.pages.borrow().has_keyboard(first, w, cx));
            s.command(Command::Escape, w, cx);
            assert_eq!(s.asked_page(), None);
            assert_eq!(s.place, Place::Canvas);
        })
    })
}

/// A press and its release at the middle of a card, and whether the window
/// leaves the press to the page there, as the system asks it.
fn press_card(b: &mut Bench, card: CardId) -> anyhow::Result<bool> {
    use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
    let at = b.update(|s, _, cx| {
        let canvas = s.canvas.read(cx);
        let rect = canvas.lies(canvas_id(card))?;
        let at = canvas.camera().screen(rect.center(), canvas.viewport());
        Some(gpui::point(gpui::px(at.x), gpui::px(at.y)))
    })?;
    let position = at.ok_or_else(|| anyhow::anyhow!("not on the canvas"))?;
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
    let let_go = b.cx.update_window(b.window, |_, w, cx| {
        let told = w.dispatch_event(PlatformInput::MouseDown(down), cx);
        w.dispatch_event(PlatformInput::MouseUp(up), cx);
        told.propagate && !told.default_prevented
    })?;
    b.cx.run_until_parked();
    Ok(let_go)
}

#[test]
fn a_click_reaches_a_page_on_a_canvas_with_a_search_on_it() -> anyhow::Result<()> {
    use super::search::tests::{found, KETTLES};
    run(|b| {
        let (first, second) = pages_on_canvas(b)?;
        let subject = found("descale a kettle", KETTLES)?;
        super::pictures::search::show(b, "kettle", (*subject).clone(), None, false)?;
        b.update(|s, w, cx| s.use_here(None, w, cx))?;
        for card in [first, second, first] {
            b.update(|s, _, cx| {
                assert!(s.search.read(cx).is_shown());
                let at = s.canvas.read(cx).lies(canvas_id(card)).expect("a card");
                let near = Camera::new(at.center(), 1.6);
                s.canvas.update(cx, |c, cx| c.set_camera(near, cx));
            })?;
            for _ in 0..3 {
                draw(b)?;
            }
            for _ in 0..2 {
                assert!(press_card(b, card)?, "the window kept the press");
                b.update(|s, w, cx| {
                    assert_eq!(s.board.borrow().in_use, Some(card));
                    assert!(s.pages.borrow().has_keyboard(card, w, cx));
                })?;
                draw(b)?;
            }
        }
        Ok(())
    })
}

#[test]
fn a_press_on_a_picture_reaches_the_page_only_while_it_looks_the_same() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages_on_canvas(b)?;
        let flat = |shade: u8| {
            let flat = image::RgbaImage::from_pixel(336, 252, image::Rgba([shade; 4]));
            Arc::new(media::render(flat))
        };
        let at = Point::new(0.5, 0.4);
        let press = |s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>| {
            let seen = media::Snapshot::small(image::RgbaImage::from_pixel(
                336,
                252,
                image::Rgba([200; 4]),
            ));
            s.board
                .borrow_mut()
                .media
                .set_snapshot(first, seen, &[first], cx);
            s.press_page(first, at, 0.75, w, cx);
            assert_eq!(s.board.borrow().in_use, Some(first));
        };
        // A still may never have had a surface. Pressing it brings the page live.
        b.update(press)?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(s.pages.borrow().presented(first));
            // It was read anew and shows something else there now.
            s.page_pictured(first, &flat(90), cx);
            assert!(s.pages.borrow().tapped.is_empty());
            s.page_pictured(first, &flat(200), cx);
            assert_eq!(s.pages.borrow().tapped, [(first, 0.5, 0.4)]);
            // Once only.
            s.page_pictured(first, &flat(200), cx);
            assert_eq!(s.pages.borrow().tapped.len(), 1);
            // Nor once the person has left the page.
            press(s, w, cx);
            s.command(Command::Escape, w, cx);
            s.page_pictured(first, &flat(200), cx);
            assert_eq!(s.pages.borrow().tapped.len(), 1);
            press(s, w, cx);
            s.canvas
                .update(cx, |c, _| c.selection.select(canvas_id(first), false));
        })?;
        // A key the page in use leaves does not reach its card.
        draw(b)?;
        b.update(|s, w, cx| assert!(s.pages.borrow().has_keyboard(first, w, cx)))?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.dispatch_keystroke(gpui::Keystroke::parse("backspace").unwrap(), cx)
        })?;
        // The store takes asks in turn: a third page comes after any removal.
        b.update(|s, _, _| s.open_page("https://c.example/".into(), Origin::Field))?;
        b.settle(
            |_| true,
            |s| s.cards().iter().any(|c| c.title.contains("c.example")),
        )?;
        assert_eq!(b.read(|s| s.cards().len()), 3);
        Ok(())
    })
}

pub(in crate::shell) fn pages(b: &mut Bench) -> anyhow::Result<(CardId, CardId)> {
    b.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        for url in ["https://a.example/", "https://b.example/"] {
            s.open_page(url.into(), Origin::Field);
        }
    })?;
    // The cards can arrive before page_saved opens the second page.
    // Leaving it earlier lets that callback take the canvas back.
    b.settle(
        |_| true,
        |s| s.cards().len() == 2 && s.waiting_edits.borrow().is_empty(),
    )?;
    Ok(b.read(|s| (s.cards()[0].id, s.cards()[1].id)))
}

#[test]
fn quit_during_travel_saves_the_destination_and_seals_late_events() -> anyhow::Result<()> {
    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            let (first, second) = pages(b)?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            let saving = b.update(|s, w, cx| {
                s.show_page(second, w, cx);
                s.set_travel(Duration::from_secs(5), cx);
                s.open(first, w, cx);
                assert_eq!(s.place, Place::Opening(first));
                s.save_before_quit(cx);
                let saving = s.seal_pages(cx);
                s.arrived(Some(second), w, cx);
                s.page_event(PageEvent::Closed { id: first }, w, cx);
                s.open_page("https://late.invalid/".into(), Origin::Field);
                assert_eq!(s.window_state().3, Some(first));
                saving
            })?;
            tokio::runtime::Handle::current().block_on(saving).unwrap();
            let frame = b.read(|s| s.store.link.latest());
            assert_eq!(frame.canvas.front(), Some(first));
            assert_eq!(frame.canvas.addresses.len(), 2);
            assert!(frame.canvas.addresses.contains_key(&second));
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn quit_during_the_last_cards_return_keeps_the_requested_removal() -> anyhow::Result<()> {
    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            b.update(|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.open_page("https://closing.invalid/".into(), Origin::Field);
            })?;
            b.settle(
                |_| true,
                |s| matches!(s.place, Place::Open(_)) && s.waiting_edits.borrow().is_empty(),
            )?;
            let saving = b.update(|s, w, cx| {
                s.set_travel(Duration::from_secs(5), cx);
                s.close_card(w, cx);
                assert!(matches!(s.place, Place::Closing(_)));
                assert!(s.remove_after.is_some());
                s.seal_pages(cx)
            })?;
            tokio::runtime::Handle::current().block_on(saving).unwrap();
            let frame = b.read(|s| s.store.link.latest());
            assert!(frame.canvas.cards.is_empty());
            assert_eq!(frame.canvas.front(), None);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn an_external_page_can_finish_during_quit_without_a_frame() -> anyhow::Result<()> {
    use zephium_host::launch::Target;
    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            let saving = b.update(|s, _, cx| {
                s.external(Target::Page("https://handed.invalid/".parse().unwrap()), cx);
                s.save_before_quit(cx);
                let saving = s.seal_pages(cx);
                s.external(Target::Page("https://late.invalid/".parse().unwrap()), cx);
                saving
            })?;
            let (scope, front) = tokio::runtime::Handle::current()
                .block_on(saving)
                .unwrap()
                .unwrap();
            let frame = b.read(|s| s.store.link.latest());
            assert_eq!(frame.canvas.scope, scope);
            assert_eq!(frame.canvas.front(), Some(front));
            assert_eq!(frame.canvas.addresses.len(), 1);
            assert_eq!(frame.canvas.addresses[&front], "https://handed.invalid/");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_late_draft_is_refused_and_the_writer_reports_failure() -> anyhow::Result<()> {
    use zephium_host::contract::Outcome;
    for chrome in [Chrome::Mac, Chrome::Windows] {
        let saved = bench::window_saved(bench::Stage::default(), chrome, false, |b| {
            let saving = b.update(|s, _, cx| s.seal_pages(cx))?;
            tokio::runtime::Handle::current().block_on(saving).unwrap();
            let refused = b.read(|s| {
                let place = zephium_core::product::FieldPlace {
                    workspace: s.store.state.canvas.workspace.id,
                    page: None,
                };
                s.store.link.ask(m::Ask::Draft(place, "last edit".into()))
            });
            assert!(matches!(
                tokio::runtime::Handle::current().block_on(refused.settled),
                Ok(Outcome::Failed(m::Error::Unavailable))
            ));
            Ok(())
        })?;
        assert!(!saved);
    }
    Ok(())
}

#[test]
fn a_missing_creation_receipt_times_out_and_fails_the_close() -> anyhow::Result<()> {
    for chrome in [Chrome::Mac, Chrome::Windows] {
        let saved = bench::window_saved(bench::Stage::default(), chrome, false, |b| {
            let (hold, stalled) = tokio::sync::oneshot::channel();
            let saving = b.update(|s, _, cx| {
                s.open_page("https://pending.invalid/".into(), Origin::Field);
                s.waiting_edits.get_mut().last_mut().unwrap().asked.settled = stalled;
                s.seal_pages(cx)
            })?;
            let result = tokio::runtime::Handle::current().block_on(async {
                tokio::time::timeout(zephium_host::cards::SHUTDOWN_WORK, saving).await
            })?;
            assert!(matches!(result, Err(m::Error::Unavailable)));
            assert!(hold.is_closed());
            Ok(())
        })?;
        assert!(!saved);
    }
    Ok(())
}

#[test]
fn quit_keeps_queued_task_edits_and_a_tick_before_its_timer() -> anyhow::Result<()> {
    use zephium_core::product::{PlannerEdit, TaskChange};
    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(bench::Stage::default(), chrome, false, |b| {
            let (id, saving) = b.update(|s, _, cx| {
                let words = places::words::read("Book the train", s.today());
                let task = s.written_task(&words, false);
                let id = task.id;
                s.commit_plan(PlannerEdit::Add(vec![task], None), cx);
                s.commit_plan(
                    PlannerEdit::Change(vec![id], TaskChange::Duration(Some(45))),
                    cx,
                );
                s.tick_task(id, false, cx);
                (id, s.seal_pages(cx))
            })?;
            tokio::runtime::Handle::current().block_on(saving).unwrap();
            let frame = b.read(|s| s.store.link.latest());
            let task = &frame.attention.tasks[&id].0;
            assert_eq!(task.plan.duration, Some(45));
            assert!(task.state.closed());
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn an_unsettled_visit_cannot_construct_an_anonymous_preview() -> anyhow::Result<()> {
    run(|b| {
        let asked = b.read(|s| {
            s.store
                .link
                .ask(m::Ask::External(zephium_host::launch::Target::Page(
                    "https://visit.invalid/".parse().unwrap(),
                )))
        });
        let zephium_host::contract::Outcome::Done(done) = tokio::runtime::Handle::current()
            .block_on(asked.settled)
            .unwrap()
        else {
            panic!("launch failed")
        };
        let id = done.card.unwrap();
        let saving = b.update(|s, w, cx| {
            s.take_answers(w, cx);
            assert!(s.store.state.canvas.bindings.anonymous.contains(&id));
            s.open_card(id, w, cx);
            assert!(s.pages.borrow_mut().start(id, s.well(), 1.));
            s.prepare_pages(vec![id], w, cx);
            assert!(s.pages.borrow().stand_in(id).is_none());
            s.seal_pages(cx)
        })?;
        let (_, front) = tokio::runtime::Handle::current()
            .block_on(saving)
            .unwrap()
            .unwrap();
        assert_eq!(front, id);
        let frame = b.read(|s| s.store.link.latest());
        assert!(!frame.canvas.bindings.anonymous.contains(&id));
        assert_eq!(frame.canvas.front(), Some(id));
        Ok(())
    })
}

#[test]
fn a_page_the_canvas_does_not_show_opens_and_closes_at_once() -> anyhow::Result<()> {
    run(|b| {
        let (read, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.leave_card(true, w, cx);
            s.unlaid.insert(read);
            s.focus_canvas(w, cx);
            s.enter_card(read, w, cx);
            // It must never wait for a way that leads nowhere.
            assert_eq!(s.place, Place::Open(read));
        })?;
        draw(b)?;
        b.update(|s, w, cx| {
            // Nor leave the keyboard with the canvas, which isn't drawn now.
            let canvas = s.canvas.read(cx).focus_handle(cx);
            assert!(!canvas.contains_focused(w, cx));
            s.leave_card(false, w, cx);
            assert_eq!(s.place, Place::Canvas);
            // Nor for one that went while it was on its way.
            s.unlaid.remove(&read);
            s.set_travel(zephium_ui::tokens::motion::open(), cx);
            s.enter_card(read, w, cx);
            assert_eq!(s.place, Place::Opening(read));
            s.unlaid.insert(read);
            s.open_without_way(w, cx);
            assert_eq!(s.place, Place::Open(read));
        })
    })
}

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
        // The second page slides in separately from the canvas travel.
        b.cx.advance_clock(Duration::from_secs(2));
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
        let (origin, sides) = b.update(|s, w, cx| {
            s.focus.focus(w, cx);
            let well = s.well();
            assert!(s.first_laid(well.size.width).is_none());
            assert!(s.pages.borrow().presented(first));
            assert!(s.pages.borrow().presented(second));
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
        // Late news from the owner would take back what these pages say.
        bench.settle(
            |_| true,
            |s| s.store.state.pending.entries.is_empty() && s.waiting_edits.borrow().is_empty(),
        )?;
        let sidebar = bench.read(|s| s.tools.kept.goal());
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
        assert_eq!(bench.read(|s| s.tools.kept.goal()), sidebar);
        Ok(())
    })
}

fn place(s: &Shell, id: CardId, w: &mut Window, cx: &mut Context<Shell>) {
    let at = s.well();
    let live = crate::pages::Live {
        bounds: at,
        clip: at,
        within: None,
        radius: 0.,
        foot: true,
        opened: true,
        scale: 1.,
        laid: None,
        order: 0,
        under: None,
    };
    s.pages.borrow_mut().place(id, live, w, cx);
}

// Start far enough away that none of the cards already has a live page.
fn distant_pages(b: &mut Bench, count: usize) -> anyhow::Result<Vec<CardId>> {
    b.update(|s, w, cx| {
        s.set_travel(Duration::from_secs(4), cx);
        s.canvas.update(cx, |c, cx| {
            c.set_camera(Camera::new(Point::new(0., 0.), 0.1), cx)
        });
        s.focus.focus(w, cx);
        for n in 0..count {
            // These pages must start on the distant canvas. Typing an address
            // now bypasses the canvas and starts its native view immediately.
            s.enqueue(m::Ask::DropText(
                format!("https://a.example/{n}"),
                Bounds {
                    x: 0,
                    y: n as i32 * 440,
                    width: 480,
                    height: 394,
                },
                None,
            ));
        }
    })?;
    b.settle(|_| true, |s| s.cards().len() == count)?;
    Ok(b.read(|s| {
        s.cards()
            .iter()
            .map(|card| {
                assert!(!s.pages.borrow().exists(card.id));
                card.id
            })
            .collect()
    }))
}

fn moving_page(b: &mut Bench) -> anyhow::Result<CardId> {
    let id = distant_pages(b, 1)?[0];
    b.update(|s, w, cx| s.open(id, w, cx))?;
    Ok(id)
}

fn draw(b: &mut Bench) -> anyhow::Result<()> {
    b.cx.update_window(b.window, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.draw(cx).clear(cx);
    })
}

#[cfg(windows)]
#[test]
fn every_control_in_the_windows_band_keeps_the_pointer() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use gpui::WindowControlArea::{Close, Drag, Max, Min};

    fn check(b: &mut Bench, state: &str) -> anyhow::Result<()> {
        draw(b)?;
        let band = b.update(|_, w, _| captions::band::Band::read(w))?;
        band.check(|at| {
            Ok(match b.cx.simulate_window_control_hit_test(b.window, at) {
                None => 1,
                Some(Drag) => 2,
                Some(Min) => 8,
                Some(Max) => 9,
                Some(Close) => 20,
            })
        })
        .with_context(|| format!("Windows band with {state}"))
    }

    for private in [false, true] {
        bench::run_window(bench::Stage::default(), Chrome::Windows, private, |b| {
            b.cx.simulate_accessibility_activation(b.window);
            b.cx.simulate_window_scale_factor_change(b.window, 1.25);
            if private {
                assert!(b.read(|s| s.store.link.private));
                return check(b, "private window");
            }
            for shown in [true, false] {
                b.update(|s, _, cx| {
                    s.tools.kept.jump(shown);
                    s.tools.out.jump(shown);
                    cx.notify();
                })?;
                check(
                    b,
                    if shown {
                        "sidebar shown"
                    } else {
                        "sidebar hidden"
                    },
                )?;
            }
            let id = distant_pages(b, 1)?[0];
            b.update(|s, w, cx| {
                s.set_travel(Duration::ZERO, cx);
                s.open(id, w, cx);
                s.top.jump(1.);
            })?;
            draw(b)?;
            b.settle(|_| true, |s| s.place == Place::Open(id))?;
            check(b, "open page")?;
            b.update(|s, w, cx| {
                s.open_talk(w, cx);
                s.tools.aside.jump(true);
            })?;
            check(b, "page beside agent")?;
            assert!(b.read(|s| s.aside_part() == 1. && s.open_page_id() == Some(id)));
            b.cx.simulate_window_maximized(b.window, true);
            b.update(|_, w, cx| {
                w.refresh();
                cx.notify();
            })?;
            check(b, "maximized window")?;
            assert!(b.update(|_, w, _| w
                .debug_accessible_elements()
                .any(|(_, name, _)| name == Some("Restore")))?);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_canvas_page_loads_at_the_destination_zoom() -> anyhow::Result<()> {
    run(|b| {
        let id = distant_pages(b, 1)?[0];
        b.update(|s, _, cx| {
            let center = s.cards()[0].bounds.rect().center();
            s.canvas.update(cx, |c, cx| {
                c.set_camera(Camera::new(center, 1.), cx);
                c.glide(Camera::new(center, 1.2), cx);
            });
        })?;
        draw(b)?;
        let page = b.read(|s| s.pages.borrow().stand_in(id).unwrap());
        assert!(!b.read(|s| s.pages.borrow().presented(id)));
        b.update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
        draw(b)?;
        assert!(b.read(|s| s.pages.borrow().presented(id)));
        assert!(b.read(|s| s.pages.borrow().stand_in(id)) == Some(page));
        Ok(())
    })
}

#[test]
fn a_live_page_takes_the_first_press_and_an_entry_double_click_opens_it() -> anyhow::Result<()> {
    run(|b| {
        let id = distant_pages(b, 1)?[0];
        b.update(|s, _, cx| {
            let center = s.cards()[0].bounds.rect().center();
            s.set_travel(Duration::ZERO, cx);
            s.canvas
                .update(cx, |c, cx| c.set_camera(Camera::new(center, 1.), cx));
        })?;
        draw(b)?;
        draw(b)?;
        assert!(b.read(|s| s.pages.borrow().presented(id)));
        use gpui::{MouseDownEvent, MouseUpEvent, PlatformInput};
        let middle = b.update(|s, _, _| s.well().center())?;
        let press = |b: &mut Bench, click_count| -> anyhow::Result<bool> {
            b.cx.update_window(b.window, |_, w, cx| {
                let down = MouseDownEvent {
                    position: middle,
                    click_count,
                    ..Default::default()
                };
                let up = MouseUpEvent {
                    position: middle,
                    click_count,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })?;
            b.update(|s, w, cx| s.pages.borrow().has_keyboard(id, w, cx))
        };
        let hand = |b: &mut Bench, hand| {
            b.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.set_hand(hand, cx)))?;
            draw(b)
        };
        hand(b, true)?;
        assert!(!press(b, 1)?, "panning sent a press to the page");
        hand(b, false)?;
        assert!(press(b, 1)?, "the live page did not take the first press");
        b.update(|s, _, cx| {
            let chosen = s.canvas.read(cx).selection.ids.clone();
            assert!(chosen.contains(&canvas_id(id)));
        })?;
        draw(b)?;
        press(b, 2)?;
        draw(b)?;
        assert_eq!(b.read(|s| s.place.card()), Some(id));
        Ok(())
    })
}

#[test]
fn a_moving_card_loads_behind_its_picture() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        assert!(b.read(|s| s.pages.borrow().exists(id)));
        for _ in 0..2 {
            draw(b)?;
            b.update(|s, w, cx| {
                let pages = s.pages.borrow();
                assert!(pages.exists(id));
                assert!(!pages.presented(id));
                assert!(!pages.has_keyboard(id, w, cx));
            })?;
        }
        Ok(())
    })
}

#[test]
fn the_same_page_appears_on_the_first_frame_at_rest() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        draw(b)?;
        assert!(!b.read(|s| s.pages.borrow().presented(id)));
        let page = b.read(|s| s.pages.borrow().stand_in(id).unwrap());
        b.update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
        draw(b)?;
        assert!(b.read(|s| s.pages.borrow().presented(id)));
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        b.update(|s, w, cx| {
            assert!(s.pages.borrow().has_keyboard(id, w, cx));
            s.side.focus.focus(w, cx);
        })?;
        draw(b)?;
        b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
        b.update(|s, w, _| {
            assert!(s.pages.borrow().stand_in(id) == Some(page));
            assert!(s.side.focus.is_focused(w));
        })
    })
}

/// Whether the window's own shortcuts are heard, a few frames later.
fn hears(b: &mut Bench) -> anyhow::Result<bool> {
    for _ in 0..3 {
        draw(b)?;
    }
    b.cx.update_window(b.window, |_, w, cx| {
        w.is_action_available(&actions::FocusField, cx)
    })
}

fn page_fails(s: &mut Shell, id: CardId, failed: bool, cx: &mut Context<Shell>) {
    let pages = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).pages);
    let page = Arc::make_mut(pages.cards.entry(id).or_default());
    page.failed = failed;
    cx.notify();
}

#[test]
fn a_window_that_comes_back_hears_its_shortcuts() -> anyhow::Result<()> {
    run(|b| {
        pages(b)?;
        b.update(|s, w, cx| s.go_back(w, cx))?;
        b.cx.update_window(b.window, |_, w, cx| w.blur(cx))?;
        assert!(hears(b)?);
        Ok(())
    })
}

#[test]
fn a_page_that_cannot_be_shown_leaves_the_keyboard_to_the_window() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        let holds =
            |b: &mut Bench, id| b.update(move |s, w, cx| s.pages.borrow().has_keyboard(id, w, cx));
        // It fails before it was ever there, opened from the field.
        b.update(|s, w, cx| {
            page_fails(s, first, true, cx);
            s.command(Command::Field, w, cx);
            s.field.close(w, cx);
            s.show_page(first, w, cx);
        })?;
        assert!(hears(b)?, "a page that never came");
        // It is there after all.
        b.update(|s, _, cx| page_fails(s, first, false, cx))?;
        assert!(hears(b)?);
        assert!(holds(b, first)?, "the page came and has no keyboard");
        // One that was there and had the keyboard.
        b.update(|s, w, cx| s.open(second, w, cx))?;
        assert!(hears(b)?);
        assert!(holds(b, second)?);
        b.update(|s, _, cx| page_fails(s, second, true, cx))?;
        assert!(hears(b)?, "a page that went");
        Ok(())
    })
}

#[test]
fn a_page_that_fails_once_its_question_is_gone_leaves_no_shortcut_behind() -> anyhow::Result<()> {
    use super::ask::Question;
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| s.open(first, w, cx))?;
        assert!(hears(b)?);
        b.update(|s, w, cx| {
            let sign_in = Question::Credentials {
                proxy: false,
                insecure: false,
                retry: false,
            };
            s.ask(first, 1, "a.example".into(), sign_in, w, cx)
        })?;
        assert!(hears(b)?);
        // Refused. The page has the keyboard again as the sheet goes, and is
        // known to have failed before anything more is drawn.
        b.update(|s, _, cx| assert!(s.dismiss_question(cx)))?;
        b.update(|s, _, cx| page_fails(s, first, true, cx))?;
        assert!(hears(b)?, "on a page that had the keyboard a moment");
        Ok(())
    })
}

#[test]
fn a_page_without_a_place_on_the_canvas_leaves_no_shortcut_behind() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| s.go_back(w, cx))?;
        assert!(hears(b)?);
        b.update(|s, w, cx| {
            s.unlaid.insert(first);
            assert!(s.canvas.read(cx).focus_handle(cx).is_focused(w));
            page_fails(s, first, true, cx);
            s.show_page(first, w, cx);
        })?;
        assert!(hears(b)?, "on a page that never came");
        assert!(b.read(|s| s.place == Place::Open(first)));
        b.update(|s, _, cx| page_fails(s, first, false, cx))?;
        assert!(hears(b)?);
        b.update(|s, w, cx| assert!(s.pages.borrow().has_keyboard(first, w, cx)))
    })
}

#[test]
fn two_new_pages_wait_for_the_divider_at_their_final_widths() -> anyhow::Result<()> {
    run(|b| {
        let ids = distant_pages(b, 2)?;
        let (first, second) = (ids[0], ids[1]);
        b.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.open_both(first, second, w, cx);
        })?;
        draw(b)?;
        b.cx.advance_clock(motion::open() / 4);
        draw(b)?;
        let pair = |s: &Shell| {
            let pages = s.pages.borrow();
            [first, second].map(|id| (pages.stand_in(id).unwrap(), pages.presented(id)))
        };
        let before = b.read(pair);
        assert!(before.iter().all(|(_, shown)| !shown));
        b.cx.advance_clock(Duration::from_secs(2));
        draw(b)?;
        let after = b.read(pair);
        for ((start, _), (end, shown)) in before.into_iter().zip(after) {
            assert!(shown);
            assert!(start.0 == end.0);
            assert_eq!(start.1.width, end.1.width);
            assert_eq!(start.1.height, end.1.height);
        }
        Ok(())
    })
}

#[test]
fn an_interrupted_opening_leaves_the_keyboard_in_the_sidebar() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        draw(b)?;
        b.update(|s, w, cx| {
            s.side.focus.focus(w, cx);
            s.set_travel(Duration::ZERO, cx);
        })?;
        draw(b)?;
        draw(b)?;
        b.update(|s, w, _| {
            assert!(s.pages.borrow().presented(id));
            assert!(s.side.focus.is_focused(w));
        })
    })
}

#[test]
fn turning_back_drops_the_unseen_page_without_taking_focus() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(s.pages.borrow().exists(id));
            assert!(!s.pages.borrow().presented(id));
            s.side.focus.focus(w, cx);
            s.go_back(w, cx);
            assert!(s.side.focus.is_focused(w));
        })?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(!s.pages.borrow().presented(id));
            assert!(!s.pages.borrow().exists(id));
            assert!(s.side.focus.is_focused(w));
            s.set_travel(Duration::ZERO, cx);
        })?;
        draw(b)?;
        b.update(|s, w, _| assert!(s.side.focus.is_focused(w)))
    })
}

#[test]
fn a_new_page_takes_the_keyboard_on_its_first_frame() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, _| s.open_page("https://a.example/".into(), Origin::Field))?;
        b.settle(|_| true, |s| matches!(s.place, Place::Open(_)))?;
        let id = b.read(|s| s.cards()[0].id);
        b.update(|s, w, cx| {
            s.pages.borrow_mut().begin_place(vec![id], w, cx);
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
                s.pages.borrow_mut().begin_place(vec![first], w, cx);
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
            s.pages.borrow_mut().begin_place(vec![id], w, cx);
            s.pages.borrow_mut().focus(id, w, cx);
            s.pages.borrow_mut().begin_place(vec![], w, cx);
            s.pages.borrow_mut().begin_place(vec![id], w, cx);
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
            s.pages.borrow().waiting_beside() == Some(second)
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
            assert!(s.pages.borrow().has_keyboard(second, w, cx));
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

#[test]
fn the_sidebar_follows_the_host_and_never_promotes_a_search() -> anyhow::Result<()> {
    run(|b| {
        let (page, search) = pages(b)?;
        draw(b)?;
        b.update(|s, w, cx| {
            s.place = Place::Canvas;
            s.canvas
                .update(cx, |c, _| c.selection.select(canvas_id(page), false));
            let workspace = s.workspace().map(side::workspace_key);
            assert_eq!(s.sidebar_model(w, cx).chosen(), workspace);
            s.begin_search(
                search::Search {
                    query: "kyoto".into(),
                    mode: search::Mode::Everything,
                },
                cx,
            );
            let map = s.search.read(cx).first_view().unwrap();
            s.canvas
                .update(cx, |c, cx| c.set_camera(Camera::new(map.center(), 1.), cx));
            let loading = s.sidebar_model(w, cx);
            assert_eq!(loading.chosen(), workspace);
            // The archive remains a card but has no place in the outline.
            let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
            let card = Arc::make_mut(&mut Arc::make_mut(&mut canvas.cards)[1]);
            card.kind = CardKind::Search(zephium_core::home::SearchId::generate());
            card.title = "Kyoto".into();
            canvas.outline = vec![page].into();
            assert!(s.sidebar_model(w, cx).row(side::card_key(search)).is_none());
            s.place = Place::Open(page);
            assert_eq!(s.sidebar_model(w, cx).chosen(), Some(side::card_key(page)));
            s.place = Place::Canvas;
            s.side.focus.focus(w, cx);
            assert_eq!(s.sidebar_model(w, cx).chosen(), workspace);
            assert!(s.canvas_selection(cx).contains(&page));
            s.canvas.update(cx, |c, cx| {
                c.set_camera(Camera::new(Point::new(-9000., -9000.), 1.), cx)
            });
            assert_eq!(s.sidebar_model(w, cx).chosen(), workspace);
        })
    })
}

#[test]
fn everything_on_the_canvas_is_chosen_with_one_key() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        let key = if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        };
        b.cx.update(|cx| {
            let all = gpui_component::input::SelectAll;
            cx.bind_keys([gpui::KeyBinding::new(key, all, Some("Shell"))]);
        });
        let all = |b: &mut Bench| {
            let key = gpui::Keystroke::parse(key).unwrap();
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))
        };
        b.update(|s, w, cx| {
            s.front.beside = None;
            s.place = Place::Canvas;
            s.canvas.read(cx).focus_handle(cx).focus(w, cx);
        })?;
        draw(b)?;
        all(b)?;
        b.update(|s, _, cx| assert_eq!(s.canvas_selection(cx), [first, second]))?;
        // In the field it means the words there.
        b.update(|s, w, cx| {
            s.canvas.update(cx, |c, cx| c.choose([], cx));
            s.type_in_field("plums", w, cx);
        })?;
        draw(b)?;
        all(b)?;
        b.update(|s, _, cx| assert!(s.canvas_selection(cx).is_empty()))
    })
}

#[test]
fn a_search_keeps_its_first_words_in_a_window_that_narrows() -> anyhow::Result<()> {
    run(|b| {
        let size = |b: &mut Bench, wide: f32, high: f32| {
            b.update(|_, w, _| w.resize(gpui::size(gpui::px(wide), gpui::px(high))))?;
            for _ in 0..80 {
                draw(b)?;
                b.cx.advance_clock(zephium_ui::motion::LOADER_FRAME);
            }
            anyhow::Ok(())
        };
        size(b, 1280., 820.)?;
        b.update(|s, _, cx| {
            s.place = Place::Canvas;
            let mode = search::Mode::Everything;
            let query = "kyoto".into();
            s.begin_search(search::Search { query, mode }, cx);
            let to = s.stands(rest::Asked::Search, cx).unwrap();
            s.canvas.update(cx, |c, cx| c.set_camera(to, cx));
        })?;
        let stands = |b: &mut Bench| {
            b.update(|s, _, cx| {
                let (area, camera) = (s.area(), s.canvas.read(cx).camera());
                let first = s.search.read(cx).first_view().unwrap();
                let at = area.view.center() + (first.origin - camera.center).scaled(camera.zoom());
                (at - area.free.origin, first.size.x - area.free.size.x)
            })
        };
        let (before, _) = stands(b)?;
        for (wide, high) in [(800., 640.), (1100., 760.), (740., 520.), (1280., 820.)] {
            size(b, wide, high)?;
            let (at, over) = stands(b)?;
            assert!((at.x - before.x).abs() < 2. && (at.y - before.y).abs() < 2.);
            assert!(over < 1., "{over} at {wide}");
        }
        Ok(())
    })
}

const TIMETABLE: &str = "https://a.example/timetable";
const QUOTE: &str = "The last train leaves at nine.";

fn citation(
    s: &Shell,
    source: CardId,
    url: Option<&str>,
    entered: bool,
    cx: &mut Context<Shell>,
) -> TalkIntent {
    use zephium_host::cards::runs::{Section, Span};
    let run = m::ResourceId::from(1_u128);
    let mut view = an_answer(1);
    view.blocks[0].part = answer::Part::Written(Section::Text {
        words: vec![Span::Says {
            page: 1,
            words: QUOTE.into(),
        }],
    });
    view.sources.push(answer::Source {
        card: Some(source),
        site: "a.example".into(),
        icon: None,
        title: "Timetable".into(),
        url: url.map(|u| u.to_owned().into()),
        live: false,
        entered,
        picture: None,
    });
    let came = Came {
        view: Some(view.into()),
        ..Came::default()
    };
    s.dialogue.update(cx, |d, _| {
        d.pretend(run, "Which train?".into(), (Some(source), None), came)
    });
    TalkIntent::Cite(run, 1, true)
}

fn cited_page(s: &mut Shell, id: CardId) -> &mut zephium_host::contract::PageState {
    let pages = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).pages);
    Arc::make_mut(pages.cards.entry(id).or_default())
}

fn open_it(s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>) {
    assert_eq!(
        &s.notices.message.as_ref().unwrap().0[..],
        "This passage was on another page"
    );
    let Some(PassageNotice::Open(passage)) = &s.notices.passage else {
        panic!("no action for the cited page")
    };
    let passage = passage.clone();
    s.open_passage(&passage, w, cx);
    assert!(s.notices.message.is_none());
}

fn kept_window() -> bench::Stage {
    bench::Stage {
        kept: true,
        ..Default::default()
    }
}

#[test]
fn a_citation_opens_a_child_and_waits_for_its_loaded_document() -> anyhow::Result<()> {
    for chrome in [Chrome::Mac, Chrome::Windows] {
        bench::run_window(kept_window(), chrome, false, |b| {
            let (source, _) = pages(b)?;
            let original = b.update(|s, w, cx| {
                s.show_page(source, w, cx);
                let original = s.page_address(source).unwrap();
                let page = cited_page(s, source);
                page.url = original.clone();
                page.back = true;
                let click = citation(s, source, Some(TIMETABLE), false, cx);
                s.talk_intent(&TalkIntent::Cite(1_u128.into(), 1, false), w, cx);
                assert!(s.notices.message.is_none());
                assert!(s.pages.borrow().passages.borrow().is_empty());
                s.talk_intent(&click, w, cx);
                assert!(s.front.beside.is_none());
                assert_eq!(s.open_page_id(), Some(source));
                open_it(s, w, cx);
                // A second click before the first save returns shares its card.
                s.talk_intent(&click, w, cx);
                open_it(s, w, cx);
                original
            })?;
            b.settle(
                |s| {
                    s.page_address(source).as_ref() == Some(&original)
                        && s.pages.borrow().navigated.borrow().is_empty()
                },
                |s| s.waiting_edits.borrow().is_empty() && s.front.beside.is_some(),
            )?;
            let (id, feed) = b.update(|s, _, cx| {
                assert_eq!(s.place, Place::Open(source));
                let id = s.open_page_id().unwrap();
                assert_ne!(id, source);
                assert_eq!(s.card(id).unwrap().origin, Origin::Card(source));
                assert_eq!(s.store.address(id), Some(TIMETABLE));
                assert_eq!(s.cards().len(), 3);
                let page = cited_page(s, id);
                page.url = TIMETABLE.into();
                page.loading = true;
                let mut tools = page::Tools::default();
                tools.epoch = 23;
                tools.presented = true;
                let (feed, rx) = tokio::sync::watch::channel(Arc::new(tools));
                s.pages.borrow_mut().page_feed = Some((id, rx));
                s.follow_page(cx);
                assert!(s.pages.borrow().passages.borrow().is_empty());
                cited_page(s, id).loading = false;
                s.follow_page(cx);
                s.follow_page(cx);
                assert_eq!(
                    &*s.pages.borrow().passages.borrow(),
                    &[(id, QUOTE.to_owned(), true, 23)]
                );
                (id, feed)
            })?;
            let missing = "These words can’t be found on the page as it is now.";
            feed.send_modify(|tools| {
                let tools = Arc::make_mut(tools);
                tools.passage = Some(zephium_host::page_tools::PassageResult::Missing);
                tools.error = Some(missing);
            });
            b.cx.run_until_parked();
            b.read(|s| {
                assert_eq!(&s.notices.message.as_ref().unwrap().0[..], missing);
                assert_eq!(s.open_page_id(), Some(id));
                assert_eq!(s.pages.borrow().passages.borrow().len(), 1);
                assert!(s.pages.borrow().navigated.borrow().is_empty());
            });
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_citation_reuses_the_other_side_and_waits_for_presentation() -> anyhow::Result<()> {
    bench::run_on(kept_window(), |b| {
        let (source, other) = pages(b)?;
        b.update(|s, w, cx| s.show_page(source, w, cx))?;
        b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
        let feed = b.update(|s, w, cx| {
            s.put_beside(other, w, cx);
            s.enter_side(source, w, cx);
            cited_page(s, other).url = format!("{TIMETABLE}#evening");
            let (feed, rx) = tokio::sync::watch::channel(Arc::new(page::Tools::default()));
            s.pages.borrow_mut().page_feed = Some((other, rx));
            let before = s.waiting_edits.borrow().len();
            let click = citation(s, source, Some(TIMETABLE), false, cx);
            s.talk_intent(&click, w, cx);
            open_it(s, w, cx);
            assert_eq!(s.waiting_edits.borrow().len(), before);
            assert_eq!(s.open_page_id(), Some(other));
            assert!(s.pages.borrow().passages.borrow().is_empty());
            feed
        })?;
        feed.send_modify(|tools| {
            let tools = Arc::make_mut(tools);
            tools.presented = true;
            tools.epoch = 17;
        });
        b.cx.run_until_parked();
        b.read(|s| {
            assert_eq!(
                &*s.pages.borrow().passages.borrow(),
                &[(other, QUOTE.to_owned(), true, 17)]
            );
            assert_eq!(s.cards().len(), 2);
            assert!(s.pages.borrow().navigated.borrow().is_empty());
        });
        Ok(())
    })
}

#[test]
fn a_redirect_cancels_the_wait_for_a_cited_passage() -> anyhow::Result<()> {
    bench::run_on(kept_window(), |b| {
        let (other, source) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(other, w, cx);
            s.put_beside(source, w, cx);
            cited_page(s, other).url = TIMETABLE.into();
            let click = citation(s, source, Some(TIMETABLE), false, cx);
            s.talk_intent(&click, w, cx);
            open_it(s, w, cx);
            assert_eq!(s.open_page_id(), Some(other));
            assert_eq!(s.beside_cards(), vec![source]);
            cited_page(s, other).url = format!("{TIMETABLE}?day=tomorrow");
            let tools = Arc::make_mut(&mut s.front.tools);
            tools.presented = true;
            tools.epoch = 18;
            s.find_passage(cx);
            cited_page(s, other).url = TIMETABLE.into();
            s.find_passage(cx);
            assert!(s.pages.borrow().passages.borrow().is_empty());
        })
    })
}

#[test]
fn the_same_page_still_previews_and_scrolls_in_place() -> anyhow::Result<()> {
    run(|b| {
        let (source, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(source, w, cx);
            s.follow_page(cx);
            Arc::make_mut(&mut s.front.tools).epoch = 9;
            cited_page(s, source).url = format!("{TIMETABLE}?day=today#late");
            let click = citation(s, source, Some(TIMETABLE), false, cx);
            s.talk_intent(&TalkIntent::Cite(1_u128.into(), 1, false), w, cx);
            s.talk_intent(&click, w, cx);
            assert_eq!(
                &*s.pages.borrow().passages.borrow(),
                &[
                    (source, QUOTE.to_owned(), false, 9),
                    (source, QUOTE.to_owned(), true, 9)
                ]
            );
            assert!(s.notices.message.is_none() && s.front.beside.is_none());
        })
    })
}

#[test]
fn session_and_unopenable_citations_only_say_where_the_words_were() -> anyhow::Result<()> {
    for (stage, private) in [
        (bench::Stage::default(), false),
        (kept_window(), true),
        (kept_window(), false),
    ] {
        bench::run_window(stage, Chrome::Windows, private, |b| {
            let (source, _) = pages(b)?;
            b.update(|s, w, cx| {
                s.show_page(source, w, cx);
                let before = s.waiting_edits.borrow().len();
                let mut cases = vec![
                    (Some(TIMETABLE), true),
                    (None, false),
                    (Some("about:blank"), false),
                    (Some("file:///notes.pdf"), false),
                    (Some("https://user:pass@a.example/"), false),
                    (Some("http://localhost/"), false),
                    (Some("invalid"), false),
                ];
                if private || !stage.kept {
                    cases.push((Some(TIMETABLE), false));
                }
                for (url, entered) in cases {
                    let click = citation(s, source, url, entered, cx);
                    s.talk_intent(&click, w, cx);
                    assert_eq!(
                        &s.notices.message.as_ref().unwrap().0[..],
                        "This passage was on another page"
                    );
                    assert!(matches!(
                        s.notices.passage,
                        Some(PassageNotice::Unavailable)
                    ));
                }
                assert_eq!(s.waiting_edits.borrow().len(), before);
                assert!(s.pages.borrow().navigated.borrow().is_empty());
                assert!(s.pages.borrow().passages.borrow().is_empty());
            })
        })?;
    }
    Ok(())
}

#[test]
fn a_replaced_notice_cannot_open_a_page_and_a_local_document_has_no_action() -> anyhow::Result<()> {
    bench::run_on(kept_window(), |b| {
        let (source, front) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(front, w, cx);
            let before = s.waiting_edits.borrow().len();
            let click = citation(s, source, Some(TIMETABLE), false, cx);
            s.talk_intent(&click, w, cx);
            let Some(PassageNotice::Open(offer)) = &s.notices.passage else {
                panic!("missing action for the other card")
            };
            let offer = offer.clone();
            s.confirmed("Link copied", cx);
            s.open_passage(&offer, w, cx);
            assert_eq!(&s.notices.message.as_ref().unwrap().0[..], "Link copied");
            let canvas = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).canvas);
            Arc::make_mut(&mut canvas.documents).insert(
                source,
                Arc::new(zephium_core::product::LocalPdf {
                    path: "timetable.pdf".into(),
                    bookmark: None,
                }),
            );
            s.talk_intent(&click, w, cx);
            assert!(matches!(
                s.notices.passage,
                Some(PassageNotice::Unavailable)
            ));
            assert_eq!(s.waiting_edits.borrow().len(), before);
            assert_eq!(s.open_page_id(), Some(front));
        })
    })
}

#[test]
fn a_saved_citation_cannot_visit_a_different_document_on_the_old_card() -> anyhow::Result<()> {
    bench::run_on(kept_window(), |b| {
        let (source, front) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(front, w, cx);
            let click = citation(s, source, Some(TIMETABLE), false, cx);
            let state = Arc::make_mut(&mut s.store.state);
            let canvas = Arc::make_mut(&mut state.canvas);
            Arc::make_mut(&mut canvas.bindings).anonymous.insert(source);
            let pages = Arc::make_mut(&mut state.pages);
            let old = Arc::make_mut(pages.cards.entry(source).or_default());
            old.url = "https://a.example/later".into();
            old.gone = true;
            old.failed = true;
            s.talk_intent(&click, w, cx);
            assert_eq!(s.open_page_id(), Some(front));
            assert!(s
                .waiting_edits
                .borrow()
                .iter()
                .all(|edit| edit.asked.visiting() != Some(source)));
            assert!(matches!(
                s.notices.passage,
                Some(PassageNotice::Unavailable)
            ));
        })
    })
}

/// An answer of a few paragraphs.
fn an_answer(paragraphs: u16) -> answer::AnswerView {
    use answer::{AnswerView, Block, Part};
    let block = |id| Block {
        id,
        part: Part::Text {
            title: format!("Route {id}").into(),
            text: "The direct train saves twenty minutes each way.".into(),
            sources: Vec::new(),
            live: false,
        },
    };
    AnswerView {
        card: CardId::from(1u128),
        asked: "Which route has the shortest travel time?".into(),
        blocks: (1..=paragraphs).map(block).collect(),
        sources: Vec::new(),
        next: None,
        said: None,
        stands: None,
        made: None,
        road: None,
    }
}

/// What was asked last rests whole over the bar, until the person takes the
/// view themselves.
#[test]
fn what_was_asked_last_rests_over_the_bar() -> anyhow::Result<()> {
    fn rest(b: &mut Bench) -> anyhow::Result<()> {
        for _ in 0..2 {
            for _ in 0..40 {
                draw(b)?;
                b.cx.advance_clock(zephium_ui::motion::LOADER_FRAME);
            }
            // What is new in an answer is marked by the real clock.
            std::thread::sleep(zephium_ui::tokens::motion::fresh());
        }
        for _ in 0..40 {
            draw(b)?;
            b.cx.advance_clock(zephium_ui::motion::LOADER_FRAME);
        }
        Ok(())
    }
    /// The room left over its first line and under its last one.
    fn left(b: &mut Bench, of: rest::Asked) -> anyhow::Result<(f32, f32)> {
        b.update(|s, _, cx| {
            let rect = match of {
                rest::Asked::Search => s.search.read(cx).first_view(),
                rest::Asked::Answer => s.answer_bounds(cx),
            };
            let (area, camera) = (s.area(), s.canvas.read(cx).camera());
            let seen = camera.project(rect.unwrap(), area.view);
            let free = area.free;
            (seen.origin.y - free.origin.y, free.end().y - seen.end().y)
        })
    }
    let pages: Vec<(String, String)> = (0..9)
        .map(|i| (format!("{i}.example/a"), format!("Descale it in {i} steps")))
        .collect();
    let rows: Vec<(&str, &str)> = pages.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    for (wide, high) in [(1280., 820.), (800., 700.)] {
        run(|b| {
            let subject = search::tests::found("descale a kettle", &rows)?;
            b.update(|s, w, _| {
                s.place = Place::Canvas;
                w.resize(gpui::size(gpui::px(wide), gpui::px(high)));
            })?;
            rest(b)?;
            let fill = |b: &mut Bench| {
                b.update(|s, _, cx| {
                    s.search.update(cx, |l, cx| {
                        l.fill(None, subject.clone(), cx);
                        l.finish(None, cx);
                    });
                })
            };
            b.update(|s, _, cx| {
                let query = "descale a kettle".into();
                let mode = search::Mode::Everything;
                s.begin_search(search::Search { query, mode }, cx);
            })?;
            fill(b)?;
            rest(b)?;
            let (over, under) = left(b, rest::Asked::Search)?;
            assert!(over >= 0. && under >= -0.5, "search {wide}: {over} {under}");

            // The answer grows after the view went to it.
            b.update(|s, _, cx| {
                s.show_answer(Some(an_answer(1)), cx);
                s.face_answer(cx);
            })?;
            rest(b)?;
            b.update(|s, _, cx| s.show_answer(Some(an_answer(5)), cx))?;
            rest(b)?;
            let (over, under) = left(b, rest::Asked::Answer)?;
            assert!(over >= 0. && under >= -0.5, "answer {wide}: {over} {under}");

            // What they say to one that is too long stands at its end.
            b.update(|s, _, cx| {
                let said = Some("And by night?".into());
                s.show_answer(
                    Some(answer::AnswerView {
                        said,
                        ..an_answer(14)
                    }),
                    cx,
                );
                s.face_answer(cx);
            })?;
            rest(b)?;
            let (over, under) = left(b, rest::Asked::Answer)?;
            assert!(
                over < 0. && under.abs() < 0.5,
                "reply {wide}: {over} {under}"
            );

            // Once the person has moved the view it is theirs.
            let mine = b.update(|s, _, cx| {
                s.canvas.update(cx, |c, cx| {
                    let mut camera = c.camera();
                    camera.pan(Point::new(0., 60.));
                    c.touch();
                    c.set_camera(camera, cx);
                    camera
                })
            })?;
            b.update(|s, _, cx| s.show_answer(Some(an_answer(3)), cx))?;
            fill(b)?;
            rest(b)?;
            let now = b.update(|s, _, cx| s.canvas.read(cx).camera())?;
            assert_eq!(now, mine);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn one_app_returns_in_its_space_without_a_canvas_placement() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use zephium_ui::parts::sidebar::{Carry, Target};
    run(|b| {
        let first = b.read(|s| s.store.state.places.space);
        b.update(|s, _, _| s.open_page("https://a.example/".into(), Origin::Field))?;
        b.settle(
            |s| s.cards().is_empty() || matches!(s.place, Place::Open(_)),
            |s| s.cards().len() == 1,
        )
        .context("open the address")?;
        let id = b.read(|s| s.cards()[0].id);
        b.update(|s, w, cx| {
            s.drop_side(
                Carry::Row {
                    id: canvas_id(id),
                    page: true,
                },
                Target::Apps,
                w,
                cx,
            )
        })?;
        b.settle(|_| true, |s| s.store.state.canvas.front_app.is_some())
            .context("convert the page to an app")?;
        let view = b.read(|s| s.place.card().unwrap());
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(
                s.place == Place::Open(view)
                    && s.cards().is_empty()
                    && s.store.state.canvas.outline.is_empty()
            );
            assert!(s.pages.borrow().presented(view));
            let model = s.sidebar_model(w, cx);
            assert!(model.chosen().is_none());
            assert_eq!(
                model.apps.iter().filter(|a| a.selected && a.open).count(),
                1
            );
            s.create_space(w, cx);
        })?;
        b.settle(
            |s| s.store.state.places.space == first || s.place == Place::Canvas,
            |s| s.store.state.places.space != first,
        )
        .context("enter the new space")?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(!s.pages.borrow().presented(view));
            s.escape(w, cx);
            s.select_space(first, w, cx);
        })?;
        b.settle(
            |s| s.store.state.places.space != first || s.place == Place::Open(view),
            |s| s.store.state.places.space == first,
        )
        .context("return to the app")?;
        draw(b)?;
        b.update(|s, w, cx| s.close_card(w, cx))?;
        b.settle(
            |s| s.cards().is_empty(),
            |s| !s.store.state.canvas.bindings.pages.contains(&view),
        )
        .context("close the app")?;
        assert!(b.read(|s| s
            .store
            .state
            .places
            .apps
            .iter()
            .any(|a| Some(a.id) == s.store.state.canvas.app(view).map(|p| p.app))));
        Ok(())
    })
}

#[test]
fn a_drop_uses_the_visible_camera_and_undo_removes_only_that_item() -> anyhow::Result<()> {
    run(|b| {
        let old = notes(b, 1)?[0].0;
        draw(b)?;
        let target = b.update(|s, w, cx| {
            let camera = Camera::new(Point::new(-472., 345.), 0.625);
            s.canvas.update(cx, |v, cx| v.set_camera(camera, cx));
            let cursor = s.well().center()
                + gpui::point(s.well().size.width / 8., -s.well().size.height / 6.);
            s.drop_text("A kept sentence", cursor, w, cx);
            camera.world(
                Point::new(cursor.x.into(), cursor.y.into()),
                s.canvas.read(cx).viewport(),
            )
        })?;
        b.settle(|_| true, |s| s.cards().len() == 2)?;
        let at = b.read(|s| {
            s.cards()
                .iter()
                .find(|c| c.id != old)
                .unwrap()
                .bounds
                .rect()
                .center()
        });
        assert!((at.x - target.x).abs() <= 1. && (at.y - target.y).abs() <= 1.);
        b.update(|s, w, cx| s.undo(w, cx))?;
        b.settle(|s| s.card(old).is_some(), |s| s.cards().len() == 1)
    })
}

#[cfg(all(debug_assertions, feature = "check-app"))]
#[test]
fn a_page_citation_tracks_the_end_of_the_last_line() -> anyhow::Result<()> {
    run(|b| {
        let url = "https://a.example/";
        b.update(|s, _, _| s.open_page(url.into(), Origin::Field))?;
        b.settle(|_| true, |s| s.open_page_id().is_some())?;
        let mut mark = |words: &str| -> anyhow::Result<_> {
            b.update(|s, w, cx| {
                let page = s.open_page_id().unwrap();
                let view = answer::AnswerView {
                    card: page,
                    asked: "What’s included?".into(),
                    next: None,
                    said: None,
                    stands: None,
                    made: None,
                    road: None,
                    sources: vec![answer::Source {
                        card: Some(page),
                        title: "Camera".into(),
                        site: "Camera".into(),
                        entered: false,
                        url: Some(url.into()),
                        live: true,
                        icon: None,
                        picture: None,
                    }],
                    blocks: vec![answer::Block {
                        id: 1,
                        part: answer::Part::Text {
                            title: "".into(),
                            text: words.to_owned().into(),
                            sources: vec![1],
                            live: false,
                        },
                    }],
                };
                s.pretend_talk(Default::default(), Some((view, "Body only".into())), w, cx);
                assert!(s.aside_out());
                s.tools.aside.jump(true);
                s.front.talk.as_ref().unwrap().citation.set(None);
                cx.notify();
            })?;
            // Where the talk comes to rest, not on its way in.
            for _ in 0..40 {
                b.cx.advance_clock(std::time::Duration::from_secs_f64(1. / 60.));
                b.cx.run_until_parked();
                draw(b)?;
            }
            Ok(b.read(|s| {
                let t = s.front.talk.as_ref().unwrap();
                let at = t.citation.get().unwrap();
                // The talk stands beside the page, never over it.
                let card = s.aside_at(gpui::size(s.size.0.into(), s.size.1.into()));
                assert!(card.contains(&at) && !s.well().contains(&at));
                assert!(at.y < t.keep.get().unwrap().y);
                at
            }))
        };
        let short = mark("Body.")?;
        let longer = mark("The camera body and battery.")?;
        let wrapped = mark("The box contains the camera body, a battery, and a charging cable. You’ll need to buy the lens separately.")?;
        assert!(short.x < longer.x && short.y == longer.y);
        assert!(wrapped.y > longer.y);
        Ok(())
    })
}

#[test]
fn an_address_keeps_the_exact_view_under_it() -> anyhow::Result<()> {
    run(|b| {
        notes(b, 1)?;
        let before = Camera::new(Point::new(6234., -4567.), 0.53);
        b.update(|s, _, cx| {
            s.canvas.update(cx, |c, cx| c.set_camera(before, cx));
            s.open_page("https://a.example/".into(), Origin::Field);
        })?;
        b.settle(|_| true, |s| matches!(s.place, Place::Open(_)))?;
        draw(b)?;
        b.update(|s, w, cx| {
            let id = s.open_page_id().unwrap();
            assert_eq!(s.canvas.read(cx).home(), Some(before));
            assert_eq!(s.beside_card(cx), 0.);
            assert!(!s.has_tools(cx));
            s.zoom_by(2., cx);
            s.save_before_quit(cx);
            let (_, _, saved, front) = s.window_state();
            assert_eq!(front, Some(id));
            assert_eq!((saved.x, saved.y, saved.zoom_milli), (6234, -4567, 530));
            s.go_back(w, cx);
        })?;
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        // There was nothing before it, so the page is what is there.
        let near = b.update(|s, w, cx| {
            let card = s
                .cards()
                .iter()
                .find(|c| matches!(c.kind, crate::model::CardKind::Page(_)))
                .cloned()
                .unwrap();
            let rect = card.bounds.rect();
            let now = s.canvas.read(cx).camera();
            assert!(camera::shows(now, rect, s.area()));
            // In sight, the view stays as it is, to the point.
            let near = Camera::new(rect.center() + Point::new(31., -17.), 0.53);
            s.canvas.update(cx, |c, cx| c.set_camera(near, cx));
            assert!(camera::shows(near, rect, s.area()));
            s.open(card.id, w, cx);
            near
        })?;
        b.settle(|_| true, |s| matches!(s.place, Place::Open(_)))?;
        b.update(|s, w, cx| s.go_back(w, cx))?;
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        b.update(|s, _, cx| assert_eq!(s.canvas.read(cx).camera(), near))
    })
}

#[test]
fn sidebar_swipe_cost() -> anyhow::Result<()> {
    run(|b| {
        notes(b, 1)?;
        for _ in 0..12 {
            b.cx.advance_clock(zephium_ui::motion::FADE);
            draw(b)?;
        }
        b.update(|s, _, cx| {
            let state = Arc::make_mut(&mut s.store.state);
            let places = Arc::make_mut(&mut state.places);
            let mut other = places.spaces[0].clone();
            other.id = m::SpaceId::from(456);
            other.name = "Other".into();
            places.spaces.push(other);
            for i in 1..12 {
                let mut ws = places.active[0].clone();
                ws.id = WorkspaceId::from(i as u128);
                ws.day = None;
                ws.name = format!("Work {i}");
                places.active.push(ws);
            }
            let canvas = Arc::make_mut(&mut state.canvas);
            canvas.cards = (1..=200)
                .map(|i| {
                    let mut card = (*canvas.cards[0]).clone();
                    card.id = CardId::from(i as u128);
                    card.title = format!("Note {i}");
                    Arc::new(card)
                })
                .collect();
            canvas.outline = canvas.cards.iter().map(|c| c.id).collect();
            cx.notify();
        })?;
        for _ in 0..5 {
            draw(b)?;
        }
        let mut times = vec![];
        let row = zephium_ui::tokens::size::row();
        let delta = zephium_ui::tokens::size::card() / 36.;
        for i in 0..120 {
            let start = std::time::Instant::now();
            b.cx.update_window(b.window, |_, w, cx| {
                // Test mode draws dirty windows as this update returns.
                w.simulate_next_frame(cx);
                w.dispatch_event(
                    gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                        position: gpui::point(row * 8. / 3., row * 8.),
                        delta: gpui::ScrollDelta::Pixels(gpui::point(
                            if i % 60 < 30 { -delta } else { delta },
                            gpui::px(0.),
                        )),
                        touch_phase: if i == 0 {
                            gpui::TouchPhase::Started
                        } else {
                            gpui::TouchPhase::Moved
                        },
                        ..Default::default()
                    }),
                    cx,
                );
            })?;
            times.push(start.elapsed());
            if i == 29 {
                let off = b.read(|s| s.swipe_offset()) + delta * 30.;
                assert!(f32::from(off).abs() < 0.01, "{off:?}");
            }
        }
        assert_eq!(b.read(|s| s.store.state.canvas.outline.len()), 200);
        assert_eq!(b.read(|s| s.store.state.places.active.len()), 12);
        times.sort();
        eprintln!(
            "sidebar median {:?}, p99 {:?}, max {:?}",
            times[60], times[118], times[119]
        );
        Ok(())
    })
}

#[test]
fn the_keys_choose_an_offer_wherever_the_pointer_rests() -> anyhow::Result<()> {
    run(|b| {
        let first = b.read(|s| s.workspace());
        b.update(Shell::create_workspace)?;
        b.settle(|_| true, |s| s.workspace() != first)?;
        b.update(|s, w, cx| {
            s.escape(w, cx);
            s.focus_canvas(w, cx);
        })?;
        draw(b)?;
        let point = |b: &mut Bench, at| {
            let event = gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position: at,
                ..Default::default()
            });
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_event(event, cx);
            })?;
            draw(b)
        };
        let well = b.update(|s, _, _| s.area().view)?;
        // On the last of the papers at the edge, and then beside it.
        let at = gpui::point(
            gpui::px(well.origin.x + well.size.x * 0.8),
            gpui::px(well.end().y) - zephium_ui::tokens::space::s12(),
        );
        point(b, at)?;
        point(
            b,
            at - gpui::point(gpui::px(0.), gpui::px(well.size.y / 2.)),
        )?;
        assert_eq!(b.read(|s| s.field.tile), None);
        for next in 0..3 {
            let key = gpui::Keystroke::parse("down")?;
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
            point(b, at)?;
            assert_eq!(b.read(|s| s.field.tile), Some(next));
        }
        Ok(())
    })
}

#[test]
fn dragging_a_row_can_be_cancelled_or_undone() -> anyhow::Result<()> {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    run(|b| {
        notes(b, 3)?;
        for _ in 0..8 {
            b.cx.advance_clock(zephium_ui::motion::FADE);
            draw(b)?;
        }
        let order = b.read(|s| s.store.state.canvas.outline.to_vec());
        let list = b.read(|s| s.side.list.bounds());
        let row = zephium_ui::tokens::size::row();
        let start = gpui::point(list.center().x, list.top() + row * 1.5);
        let end = gpui::point(start.x, start.y + row * 2.);
        let dispatch = |b: &mut Bench, event| {
            b.cx.update_window(b.window, |_, w, cx| {
                w.dispatch_event(event, cx);
            })
        };
        for cancel in [true, false] {
            dispatch(
                b,
                PlatformInput::MouseDown(MouseDownEvent {
                    position: start,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
            )?;
            dispatch(
                b,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: end,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }),
            )?;
            // The new space must still belong to the same drop target.
            draw(b)?;
            b.cx.advance_clock(zephium_ui::motion::FADE);
            draw(b)?;
            let gap = end + gpui::point(gpui::px(0.), row);
            dispatch(
                b,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: gap,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }),
            )?;
            if cancel {
                b.update(|s, w, cx| s.escape(w, cx))?;
            }
            dispatch(
                b,
                PlatformInput::MouseUp(MouseUpEvent {
                    position: gap,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
            )?;
            if cancel {
                assert_eq!(b.read(|s| s.store.state.canvas.outline.to_vec()), order);
            }
        }
        b.settle(
            |_| true,
            |s| s.store.state.canvas.outline.as_ref() == [order[1], order[2], order[0]],
        )?;
        b.update(|s, w, cx| s.undo(w, cx))?;
        b.settle(|_| true, |s| s.store.state.canvas.outline.as_ref() == order)
    })
}

/// Escape ends writing in a note and leaves its card chosen. Only the next one
/// lets go of the card.
#[test]
fn escape_ends_writing_in_a_note() -> anyhow::Result<()> {
    run(|b| {
        notes(b, 1)?;
        b.settle(|_| true, |s| s.notes.len() == 1 && s.focus_note.is_none())?;
        b.update(|s, w, cx| {
            let (id, note) = s
                .notes
                .iter()
                .next()
                .map(|(id, n)| (*id, n.0.clone()))
                .unwrap();
            s.select(id, cx);
            note.update(cx, |n, cx| n.write("Tides".into(), w, cx));
            assert!(note.read(cx).is_written(w, cx));
            s.escape(w, cx);
            assert!(!note.read(cx).is_written(w, cx));
            assert!(!s.canvas.read(cx).selection.ids.is_empty());
            s.escape(w, cx);
            assert!(s.canvas.read(cx).selection.ids.is_empty());
        })
    })
}

/// Somebody who opens a workspace to ask something types before it is there.
#[test]
fn words_typed_right_after_a_new_workspace_all_arrive() -> anyhow::Result<()> {
    run(|b| {
        notes(b, 1)?;
        b.settle(|_| true, |s| s.notes.len() == 1 && s.focus_note.is_none())?;
        b.update(|s, w, cx| s.focus_canvas(w, cx))?;
        let words = "how do tides work";
        for (at, c) in words.chars().enumerate() {
            if at == 0 {
                b.update(|s, w, cx| s.create_workspace(w, cx))?;
            }
            let key = gpui::Keystroke {
                key: if c == ' ' {
                    "space".into()
                } else {
                    c.to_string()
                },
                key_char: Some(c.to_string()),
                ..Default::default()
            };
            b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
            // Some of them before it is there, the others after.
            if at > 8 {
                b.settle(|_| true, |s| s.cards().is_empty())?;
            }
            draw(b)?;
        }
        b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
        b.update(|s, _, cx| {
            assert_eq!(s.field.text(cx), words);
            assert!(s.field.open && s.cards().is_empty());
        })
    })
}

#[test]
fn a_line_is_ticked_on_the_canvas_and_a_list_goes_on() -> anyhow::Result<()> {
    run(|b| {
        let id = notes(b, 1)?[0].0;
        b.settle(|_| true, |s| s.notes.len() == 1 && s.focus_note.is_none())?;
        let text = |b: &mut Bench| b.update(|s, _, cx| s.notes[&id].0.read(cx).text().to_string());
        b.update(|s, w, cx| {
            let note = s.notes[&id].0.clone();
            note.update(cx, |n, cx| n.write("\n- [ ] milk".into(), w, cx));
        })?;
        let enter = gpui::Keystroke::parse("enter")?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(enter, cx)
        })?;
        b.cx.run_until_parked();
        let now = text(b)?;
        assert!(now.contains("- [ ] milk\n- [ ] "), "{now}");
        let row = now
            .lines()
            .filter(|l| !l.starts_with("# ") && !l.is_empty());
        let row = row.take_while(|l| !l.contains("milk")).count();
        b.update(|s, _, cx| {
            let note = s.notes[&id].0.clone();
            use crate::shell::places::books::Draws as _;
            note.update(cx, |n, cx| n.press_box(row, cx));
        })?;
        let now = text(b)?;
        assert!(now.contains("- [x] milk"), "{now}");
        b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
        Ok(())
    })
}

#[test]
fn a_note_keeps_up_with_what_is_written_and_undo_leaves_its_height() -> anyhow::Result<()> {
    run(|b| {
        let id = notes(b, 1)?[0].0;
        b.settle(|_| true, |s| s.notes.len() == 1 && s.focus_note.is_none())?;
        let height = |b: &mut Bench| b.read(|s| s.card(id).unwrap().bounds.height);
        let before = height(b);
        for _ in 0..12 {
            b.update(|s, w, cx| {
                let note = s.notes[&id].0.clone();
                note.update(cx, |n, cx| n.write("One more line\n".into(), w, cx));
            })?;
            for _ in 0..3 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
        }
        b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
        let grown = height(b);
        assert!(grown > before, "{before} {grown}");
        // It is where the store has it, too, and no step of its own.
        b.settle(|_| true, |s| s.store.placing.is_empty())?;
        assert_eq!(height(b), grown);
        Ok(())
    })
}

#[test]
fn camera_motion_reuses_the_field_and_sidebar() -> anyhow::Result<()> {
    run(|b| {
        let ids = notes(b, 2)?;
        // A late note read can move focus into the editor. Exercise both
        // focus states deliberately, once the new notes have arrived.
        b.settle(|_| true, |s| s.notes.len() == 2 && s.focus_note.is_none())?;
        let counts = || (bench::SIDE.get(), bench::FIELD.get());
        for editing in [false, true] {
            b.update(|s, w, cx| {
                if editing {
                    s.notes[&ids[0].0].0.update(cx, |v, cx| v.focus(w, cx));
                } else {
                    s.focus_canvas(w, cx);
                    s.select(ids[0].0, cx);
                }
            })?;
            for _ in 0..12 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
            let start = b.update(|s, w, cx| {
                let note = s.notes[&ids[0].0].0.read(cx);
                assert_eq!(note.is_written(w, cx), editing);
                s.canvas.read(cx).camera()
            })?;
            let before = counts();
            for n in 1..=4 {
                let camera = Camera::new(start.center + Point::new(n as f32, 0.), start.zoom());
                b.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.set_camera(camera, cx)))?;
                draw(b)?;
            }
            assert_eq!(counts(), before, "editing = {editing}");
        }
        let before = counts();
        b.update(|s, _, cx| s.select(ids[1].0, cx))?;
        draw(b)?;
        assert!(bench::SIDE.get() > before.0);
        b.update(|s, w, cx| {
            let rows = s.sidebar_model(w, cx);
            assert!(rows.row(side::card_key(ids[1].0)).unwrap().selected);
            assert!(!rows.row(side::card_key(ids[0].0)).unwrap().selected);
        })
    })
}

#[test]
fn a_line_end_stays_with_its_card_during_a_slow_pinch() -> anyhow::Result<()> {
    run(|b| {
        b.update(|_, window, cx| {
            let width = |zoom: f32, window: &mut Window, cx: &mut gpui::App| {
                paint::line(
                    window,
                    cx,
                    "The train leaves from platform three".into(),
                    gpui::Point::default(),
                    paint::Text {
                        size: f32::from(text::reading().size) * zoom,
                        weight: gpui::FontWeight::NORMAL,
                        color: gpui::transparent_black(),
                        max: 600. * zoom,
                    },
                ) / zoom
            };
            let mut last = width(1., window, cx);
            let mut jump = 0_f32;
            for step in 1..=120 {
                let current = width(1. + step as f32 / 1000., window, cx);
                jump = jump.max((current - last).abs());
                last = current;
            }
            assert!(jump < 1., "line end jumped {jump} points within the card");
        })
    })
}

#[test]
fn answer_zoom_does_not_trigger_a_second_draw() -> anyhow::Result<()> {
    run(|b| {
        use answer::{AnswerView, Block, Part, Source};
        let doc = AnswerView {
            card: CardId::from(1u128),
            asked: "Which route has the shortest travel time?".into(),
            blocks: vec![Block {
                id: 1,
                part: Part::Text {
                    title: "Route 1".into(),
                    text: "The direct train saves twenty minutes each way.".into(),
                    sources: vec![1],
                    live: false,
                },
            }],
            sources: vec![Source {
                card: None,
                site: "Timetable".into(),
                icon: None,
                title: "Service 1".into(),
                url: Some("https://example.invalid/1".into()),
                live: false,
                picture: None,
                entered: false,
            }],
            next: None,
            said: None,
            stands: None,
            made: None,
            road: None,
        };
        b.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.show_answer(Some(doc), cx);
            s.canvas.update(cx, |c, cx| {
                c.set_camera(Camera::new(Point::default(), 1.), cx)
            });
            s.focus_canvas(w, cx);
        })?;
        for _ in 0..10 {
            b.cx.advance_clock(zephium_ui::motion::FADE);
            draw(b)?;
        }
        b.update(|s, _, cx| {
            assert!(s.answer_bounds(cx).is_some());
            assert!(s.has_tools(cx));
        })?;
        let before_shell = bench::SHELL.get();
        let before_answer = bench::ANSWER.get();
        let before_counts = (bench::SIDE.get(), bench::FIELD.get());
        let steps = 8u32;
        for i in 1..=steps {
            let zoom = 1. + 0.1 * (i as f32 * 0.4).sin();
            b.update(|s, _, cx| {
                s.canvas.update(cx, |c, cx| {
                    c.set_camera(Camera::new(Point::default(), zoom), cx)
                });
            })?;
            draw(b)?;
            // Each camera step draws the answer once without rebuilding the shell.
            assert_eq!(bench::ANSWER.get() - before_answer, i);
        }
        assert_eq!(bench::SHELL.get(), before_shell);
        assert_eq!((bench::SIDE.get(), bench::FIELD.get()), before_counts);
        Ok(())
    })
}

#[test]
fn a_finished_answer_is_seen_at_its_size_or_waits_behind_a_quiet_sign() -> anyhow::Result<()> {
    run(|b| {
        use answer::{AnswerView, Block, Now, Part, RunView};
        let doc = |lines: usize| AnswerView {
            card: CardId::from(1u128),
            asked: "Which of them?".into(),
            blocks: (1..=lines as u16)
                .map(|id| Block {
                    id,
                    part: Part::Text {
                        title: format!("Part {id}").into(),
                        text: "One line that says something.".into(),
                        sources: vec![],
                        live: false,
                    },
                })
                .collect(),
            sources: vec![],
            next: None,
            said: None,
            stands: None,
            made: None,
            road: None,
        };
        let at = |now: Now| {
            Some(RunView {
                id: 7,
                asked: "Which of them?".into(),
                now,
                pages: vec![],
            })
        };
        let camera = |b: &mut Bench| b.update(|s, _, cx| s.canvas.read(cx).camera());
        let settle = |b: &mut Bench| -> anyhow::Result<()> {
            for _ in 0..4 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
            Ok(())
        };
        b.update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
        // However high it is: a little more than the canvas, or far more.
        for lines in [2, 6, 7, 8, 9, 10, 24] {
            b.update(|s, w, cx| {
                s.set_run(at(Now::Working("Reading".into())), w, cx);
                s.show_answer(Some(doc(lines)), cx);
            })?;
            settle(b)?;
            b.update(|s, _, cx| s.face_answer(cx))?;
            settle(b)?;
            // Smaller only where all of it is seen for that.
            let (now, at, free) = b.update(|s, _, cx| {
                let (now, area) = (s.canvas.read(cx).camera(), s.area());
                let at = s.answer_bounds(cx).unwrap();
                (now.zoom(), now.project(at, area.view), area.free)
            })?;
            let whole = at.origin.y >= free.origin.y - 1. && at.end().y <= free.end().y + 1.;
            assert!(
                now > 0.99 || whole && now >= rest::LEAST,
                "{lines} parts at {now}: {at:?} in {free:?}"
            );
            assert!(b.update(|s, _, cx| s.answer_in_sight(cx))?, "{lines} parts");
            b.update(|s, w, cx| {
                s.set_run(None, w, cx);
                s.show_answer(None, cx);
            })?;
        }
        // They looked somewhere else while it was at work, and stay there.
        let away = Camera::new(Point::new(9000., 9000.), 1.);
        b.update(|s, w, cx| {
            s.set_run(at(Now::Working("Reading".into())), w, cx);
            s.show_answer(Some(doc(4)), cx);
            s.canvas.update(cx, |c, cx| {
                c.touch();
                c.set_camera(away, cx);
            });
        })?;
        settle(b)?;
        b.update(|s, w, cx| s.set_run(at(Now::Done("Part 1".into())), w, cx))?;
        settle(b)?;
        assert_eq!(camera(b)?, away);
        // The bar says what was found until they have seen it.
        let sign = |s: &mut Shell| {
            assert!(matches!(
                s.run_line(),
                Some(status::RunLine::Done { id: 7, .. })
            ));
            s.capsule.had.is_none()
        };
        assert!(b.update(|s, _, _| sign(s))?);
        // For a moment. After that the head of the workspace says it.
        assert!(b.read(|s| s.is_news(7)));
        b.cx.advance_clock(std::time::Duration::from_secs(9));
        settle(b)?;
        assert!(b.update(|s, _, _| sign(s))? && !b.read(|s| s.is_news(7)));
        b.update(|s, _, cx| s.face_answer(cx))?;
        settle(b)?;
        assert!(b.update(|s, _, cx| s.answer_in_sight(cx))?);
        assert!(!b.update(|s, _, _| sign(s))?);
        Ok(())
    })
}

#[test]
fn a_question_that_stands_there_again_is_seen_whole() -> anyhow::Result<()> {
    run(|b| {
        use answer::{AnswerView, Block, Part, QuestionCard};
        let asked = QuestionCard {
            hits: vec![],
            asks: None,
            given: None,
            threads: vec![],
            pages: vec![],
            shows: None,
            at: Point::new(0., 0.),
            words: "Which of these two should I take for long walks with a heavy bag?".into(),
            plan: vec![],
            done: false,
        };
        let begun = AnswerView {
            card: CardId::from(1u128),
            asked: asked.words.clone(),
            blocks: vec![Block {
                id: 1,
                part: Part::Text {
                    title: "".into(),
                    text: "Let me see what others say.".into(),
                    sources: vec![],
                    live: false,
                },
            }],
            sources: vec![],
            next: None,
            said: None,
            stands: None,
            made: None,
            road: None,
        };
        let settle = |b: &mut Bench| -> anyhow::Result<Camera> {
            for _ in 0..4 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
            b.update(|s, _, cx| s.canvas.read(cx).camera())
        };
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            let at = asked.at;
            (s.answer_layer).update(cx, |l, cx| l.set_question(Some(asked), cx));
            s.face_question(at, cx);
        })?;
        let first = settle(b)?;
        let begin = |b: &mut Bench| {
            let view = begun.clone();
            b.update(|s, _, cx| {
                s.show_answer(Some(view), cx);
                s.face_answer(cx);
            })
        };
        begin(b)?;
        assert_ne!(settle(b)?.center.x, first.center.x);
        b.update(|s, _, cx| s.take_back_answer(cx))?;
        assert_eq!(settle(b)?, first);
        // Where they moved it themselves it stays.
        begin(b)?;
        let away = Camera::new(Point::new(9000., 9000.), 1.);
        b.update(|s, _, cx| {
            s.canvas.update(cx, |c, cx| {
                c.touch();
                c.set_camera(away, cx);
            });
            s.take_back_answer(cx);
        })?;
        assert_eq!(settle(b)?, away);
        Ok(())
    })
}

#[test]
fn all_that_it_asks_them_first_is_in_view() -> anyhow::Result<()> {
    run(|b| {
        use answer::QuestionCard;
        let show = |b: &mut Bench, answers: Vec<String>| -> anyhow::Result<(Rect, Rect)> {
            let asks = (!answers.is_empty()).then(|| zephium_host::cards::runs::Asks {
                question: "What would you use it for most?".into(),
                answers,
                said: None,
            });
            let question = QuestionCard {
                hits: vec![],
                asks,
                given: None,
                threads: vec![],
                pages: vec![],
                shows: None,
                at: Point::new(0., 0.),
                words: "Is it worth it?".into(),
                plan: vec![],
                done: false,
            };
            b.update(|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                let at = question.at;
                (s.answer_layer).update(cx, |l, cx| l.set_question(Some(question), cx));
                s.face_question(at, cx);
            })?;
            for _ in 0..4 {
                b.cx.advance_clock(zephium_ui::motion::FADE);
                draw(b)?;
            }
            b.update(|s, _, cx| {
                let area = s.area();
                let camera = s.canvas.read(cx).camera();
                let asked = s.answer_layer.read(cx).asked_alone().unwrap_or_default();
                (camera.project(asked, area.view), area.free)
            })
        };
        let (alone, _) = show(b, vec![])?;
        let answers = ["All day", "Now and then"].map(String::from).to_vec();
        let (with, free) = show(b, answers)?;
        assert!(with.size.x > alone.size.x);
        assert!(with.origin.x >= free.origin.x && with.end().x <= free.end().x);
        assert!(with.origin.y >= free.origin.y && with.end().y <= free.end().y);
        Ok(())
    })
}

#[test]
fn closing_a_place_leaves_no_animation_running() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| s.show_panel(Some(places::Panel::Tasks), cx))?;
        draw(b)?;
        b.update(|s, w, cx| {
            s.show_panel(None, cx);
            s.focus_canvas(w, cx);
        })?;
        // The page takes its room back on the real clock.
        for _ in 0..100 {
            b.cx.advance_clock(zephium_ui::motion::FADE);
            draw(b)?;
            std::thread::sleep(zephium_ui::motion::FADE / 10);
        }
        let frames = bench::SHELL.get();
        for _ in 0..4 {
            b.cx.advance_clock(zephium_ui::motion::FADE);
            let callbacks =
                b.cx.update_window(b.window, |_, w, cx| w.simulate_next_frame(cx))?;
            assert_eq!(callbacks, 0);
        }
        assert_eq!(frames, bench::SHELL.get());
        Ok(())
    })
}

#[test]
fn forty_page_previews_survive_a_round_trip_without_holding_every_full_frame() -> anyhow::Result<()>
{
    run(|b| {
        let home = b.read(|s| s.workspace().unwrap());
        let ids = distant_pages(b, 40)?;
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            let center = s.cards()[0].bounds.rect().center();
            s.canvas
                .update(cx, |c, cx| c.set_camera(Camera::new(center, 1.), cx));
        })?;
        b.settle(
            |_| true,
            |s| s.visible.contains(&ids[0]) && !s.visible.contains(&ids[39]),
        )?;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image::RgbImage::new(478, 300))?;
        let (shown, hidden) = b.update(|s, _, cx| {
            let mut board = s.board.borrow_mut();
            for &id in &ids {
                let snapshot = media::snapshot(&jpeg).unwrap();
                board.media.set_snapshot(id, snapshot, &s.visible, cx);
            }
            (
                board.media.picture(ids[0]).unwrap().id,
                Arc::downgrade(&board.media.picture(ids[39]).unwrap()),
            )
        })?;
        let ready = |s: &Shell| {
            let board = s.board.borrow();
            ids.iter().all(|id| board.media.picture(*id).is_some())
                && board.media.picture(ids[0]).unwrap().id == shown
        };
        b.update(|s, w, cx| s.create_workspace(w, cx))?;
        b.settle(ready, |s| s.workspace() != Some(home))?;
        assert!(hidden.upgrade().is_none());
        b.update(|s, w, cx| s.switch_workspace(home, w, cx))?;
        b.settle(ready, |s| {
            s.workspace() == Some(home) && s.cards().len() == 40
        })
    })
}

#[test]
fn edge_drops_keep_four_disjoint_live_pages_and_close_only_the_focused_one() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        b.update(|s, _, _| {
            for url in [
                "https://c.example/",
                "https://d.example/",
                "https://e.example/",
            ] {
                s.enqueue(m::Ask::Background(url.into()));
            }
        })?;
        b.settle(|_| true, |s| s.cards().len() == 5)?;
        b.update(|s, w, cx| s.show_page(first, w, cx))?;
        b.settle(|_| true, |s| s.place == Place::Open(first))?;
        let last = b.update(|s, w, cx| {
            let ids: Vec<_> = s
                .cards()
                .iter()
                .map(|c| c.id)
                .filter(|id| *id != first && *id != second)
                .collect();
            let well = s.well();
            let at = |x, y| well.origin + gpui::point(well.size.width * x, well.size.height * y);
            assert!(s.drop_pane(second, at(0.01, 0.5), w, cx));
            assert!(s.drop_pane(ids[0], at(0.25, 0.98), w, cx));
            assert!(s.drop_pane(ids[1], at(0.75, 0.1), w, cx));
            assert!(!s.drop_pane(ids[2], at(0.99, 0.5), w, cx));
            ids[1]
        })?;
        b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
        b.update(|s, w, cx| {
            let size = s.well().size;
            let rooms = s.sides(size.width.into(), size.height.into());
            assert_eq!(rooms.len(), 4);
            for (id, room) in &rooms {
                assert!(s.pages.borrow().presented(*id));
                assert!(rooms
                    .iter()
                    .all(|(other, r)| id == other || room.intersect(r).is_empty()));
            }
            assert_eq!(s.front_card(), Some(last));
            s.close_card(w, cx);
        })?;
        b.settle(
            |s| s.tiled(),
            |s| s.card(last).is_none() && s.beside_cards().len() == 3,
        )
    })
}

#[test]
fn closing_the_switcher_selection_keeps_the_front_and_reopens_the_same_page() -> anyhow::Result<()>
{
    fn press(b: &mut Bench, key: &'static str) -> anyhow::Result<()> {
        let key = gpui::Keystroke::parse(key).map_err(|e| anyhow::anyhow!("{e}"))?;
        b.cx.update_window(b.window, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.dispatch_keystroke(key, cx)
        })?;
        Ok(())
    }
    run(|b| {
        b.cx.update(bind_keys);
        let (first, second) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(first, w, cx);
            s.focus.focus(w, cx);
        })?;
        b.settle(|_| true, |s| s.place == Place::Open(first))?;
        press(b, "ctrl-pagedown")?;
        b.settle(|_| true, |s| s.place == Place::Open(second))?;
        press(b, "ctrl-tab")?;
        assert_eq!(b.read(|s| s.switcher), Some(1));
        press(b, "ctrl-left")?;
        assert_eq!(b.read(|s| s.switcher), Some(0));
        press(b, "ctrl-right")?;
        press(b, "ctrl-w")?;
        b.settle(
            |s| s.front_card() == Some(second),
            |s| s.card(first).is_none(),
        )?;
        press(b, "ctrl-enter")?;
        assert_eq!(b.read(Shell::front_card), Some(second));
        press(
            b,
            if cfg!(windows) {
                "ctrl-shift-t"
            } else {
                "cmd-shift-t"
            },
        )?;
        b.settle(
            |s| s.card(second).is_some(),
            |s| s.place == Place::Open(first),
        )?;
        b.update(|s, w, cx| {
            s.new_field(w, cx);
            s.write_in_field("https://c.example/", w, cx);
        })?;
        press(b, "alt-enter")?;
        b.settle(|s| s.front_card() == Some(first), |s| s.cards().len() == 3)
    })
}

#[test]
fn an_extensions_page_goes_with_it() -> anyhow::Result<()> {
    use zephium_core::product::{Intent, Open, Origin};
    let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    let one = zephium_host::extensions::Extension {
        id: id.into(),
        install: zephium_core::ids::ExtensionInstallId::generate(),
        name: "Dark".into(),
        version: "1".into(),
        enabled: true,
        pinned: false,
        options: None,
        access: zephium_host::extensions::SiteAccess::All,
        hosts: Vec::new(),
        permissions: Vec::new(),
        held: None,
        warnings: Vec::new(),
        limitations: Vec::new(),
        shortcuts: Vec::new(),
        icon: None,
        description: String::new(),
        sideloaded: false,
        running: true,
        failure: None,
    };
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.extensions_changed(std::slice::from_ref(&one), w, cx);
            let content = Open::Extension {
                url: format!("chrome-extension://{id}/options.html"),
                title: "Dark".into(),
            };
            let origin = Origin::Field;
            s.enqueue(zephium_host::contract::Ask::Edit(Intent::Open {
                content,
                origin,
            }));
        })?;
        b.settle(|_| true, |s| s.cards().len() == 3)?;
        b.update(|s, w, cx| {
            s.show_page(first, w, cx);
            s.extensions_changed(&[], w, cx)
        })?;
        b.settle(|_| true, |s| s.cards().len() == 2)
    })
}

#[test]
fn a_hundred_hidden_cards_keep_a_preview_without_pinning_the_source() -> anyhow::Result<()> {
    run(|b| {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(192, 192))?;
        let ids: Vec<_> = (0..100).map(|_| CardId::generate()).collect();
        b.update(|s, window, cx| {
            let media = &mut s.board.borrow_mut().media;
            for id in &ids {
                media.card_ready(*id, media::card_image(&bytes, 192).unwrap(), 192, cx);
                let full = Arc::downgrade(&media.picture(*id).unwrap());
                media.out_of_view(*id, window, cx);
                assert!(full.upgrade().is_none());
            }
            for id in ids {
                assert!(media.picture(id).is_some());
                assert!(media.needs_picture(id, 192));
                media.forget(id, cx);
                assert!(media.picture(id).is_none());
            }
        })?;
        Ok(())
    })
}

#[test]
fn covering_a_window_finishes_both_current_and_future_travel() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        b.update(|s, _, cx| {
            assert!(s.canvas.read(cx).travelling());
            s.set_window_visible(false, cx);
        })?;
        b.cx.run_until_parked();
        assert!(b.read(|s| s.place == Place::Open(id)));
        b.update(|s, w, cx| s.go_back(w, cx))?;
        b.cx.run_until_parked();
        assert!(b.read(|s| s.place == Place::Canvas));
        Ok(())
    })
}

#[test]
fn a_page_can_arrive_and_leave_without_a_display_link() -> anyhow::Result<()> {
    run(|b| {
        let id = moving_page(b)?;
        // It was opened from far away, and something else changes meanwhile.
        b.update(|s, _, cx| {
            assert!(s.whole.read(cx).is_open());
            s.follow_covers(cx);
            assert!(s.canvas.read(cx).travelling());
        })?;
        b.cx.run_until_parked();
        b.cx.advance_clock(Duration::from_secs(1));
        b.cx.run_until_parked();
        assert!(b.read(|s| s.place == Place::Open(id)));
        b.update(|s, w, cx| s.go_back(w, cx))?;
        b.cx.run_until_parked();
        b.cx.advance_clock(Duration::from_secs(1));
        b.cx.run_until_parked();
        assert!(b.read(|s| s.place == Place::Canvas));
        assert!(b.update(|s, _, cx| !s.canvas.read(cx).travelling())?);
        Ok(())
    })
}

#[test]
fn a_save_settles_without_drawing() -> anyhow::Result<()> {
    run(|b| {
        let mut pending = b.read(|s| s.store.link.feeds().pending.clone());
        b.update(|s, _, _| s.new_note("Behind".into()))?;
        // A single database busy wait can take five seconds. Give the real
        // writer the bench's budget, shared by the save and any follow-up edits.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        let first = |s: &Shell| s.waiting_edits.borrow().first().map(|e| e.asked.ticket);
        b.cx.run_until_parked();
        while let Some(ticket) = b.read(first) {
            let result = tokio::runtime::Handle::current().block_on(async {
                tokio::time::timeout_at(
                    deadline,
                    pending.wait_for(|p| !p.entries.iter().any(|e| e.ticket == ticket)),
                )
                .await
                .map(|state| state.map(drop))
            });
            result.map_err(|_| {
                let state = pending.borrow();
                let edit = state.entries.iter().find(|e| e.ticket == ticket);
                let phase = edit.map(|e| &e.state);
                anyhow::anyhow!("writer stalled on {ticket:?} ({phase:?})")
            })??;

            // The pending feed changes just before the reply is sent. Reading
            // under the publication lock waits for both the reply and its wake,
            // without advancing the shell or consuming its receipt.
            b.read(|s| drop(s.store.link.latest()));
            b.cx.run_until_parked();
            anyhow::ensure!(
                b.read(first) != Some(ticket),
                "writer finished {ticket:?} but the shell missed the reply without drawing"
            );
        }
        assert_eq!(b.read(|s| s.cards().len()), 1);
        Ok(())
    })
}

#[test]
fn escape_closes_what_opened_last() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        let open =
            |b: &mut Bench| b.update(|s, _, _| (s.places.open.is_some(), s.front.find.is_some()));
        let writes = |b: &mut Bench| b.update(|s, w, cx| s.card_writes(w, cx));
        let escape = |b: &mut Bench| {
            b.update(|s, w, cx| s.command(Command::Escape, w, cx))?;
            draw(b)
        };
        // Over a page, the list of downloads is left before the page is.
        b.update(|s, w, cx| s.open(first, w, cx))?;
        draw(b)?;
        b.update(|s, w, cx| s.find_words(w, cx))?;
        draw(b)?;
        b.update(|s, w, cx| s.command(Command::Downloads, w, cx))?;
        draw(b)?;
        assert_eq!((open(b)?, writes(b)?), ((false, true), true));
        escape(b)?;
        assert_eq!((open(b)?, writes(b)?), ((false, true), false));
        escape(b)?;
        assert_eq!(open(b)?, (false, false));
        assert!(b.update(|s, _, _| s.place == Place::Open(first))?);
        // What came last closes.
        b.update(|s, _, cx| s.show_panel(Some(places::Panel::History), cx))?;
        draw(b)?;
        assert_eq!(open(b)?, (true, false));
        escape(b)?;
        assert_eq!(open(b)?, (false, false));
        assert!(b.update(|s, _, _| s.place == Place::Open(first))?);
        // A coding agent that is begun on the canvas is left the same way.
        escape(b)?;
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        let provider = zephium_host::cards::outside::protocol::Provider::Codex;
        b.update(|s, w, cx| s.begin_session(provider, w, cx))?;
        draw(b)?;
        b.update(|s, w, cx| s.command(Command::Downloads, w, cx))?;
        draw(b)?;
        assert!(writes(b)?);
        escape(b)?;
        assert!(!writes(b)?);
        assert!(b.read(|s| s.working.new.is_some()));
        escape(b)?;
        assert!(b.read(|s| s.working.new.is_none()));
        Ok(())
    })
}

#[test]
fn a_page_is_pictured_again_once_it_stood_for_a_while() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        let later = |b: &mut Bench| {
            for _ in 0..8 {
                b.cx.advance_clock(Duration::from_secs(1));
                b.cx.run_until_parked();
            }
        };
        b.update(|s, w, cx| s.open_card(first, w, cx))?;
        later(b);
        let of = |b: &mut Bench, id| {
            b.read(|s| {
                let taken = s.pages.borrow();
                let taken = taken.pictured.borrow();
                taken.iter().filter(|now| **now == id).count()
            })
        };
        let before = of(b, first);
        let elsewhere = of(b, second);
        b.update(|s, _, cx| {
            s.picture_soon(first, Duration::ZERO, cx);
            // One that is not on screen has nothing to show.
            s.picture_soon(second, Duration::ZERO, cx);
        })?;
        later(b);
        assert_eq!(of(b, first), before + 2);
        assert_eq!(of(b, second), elsewhere);
        assert!(b.read(|s| s.captures.is_empty()));
        Ok(())
    })
}

#[test]
fn a_page_that_comes_back_shows_what_was_seen_of_it() -> anyhow::Result<()> {
    run(|b| {
        let (first, second) = pages(b)?;
        let flat = image::RgbaImage::from_pixel(960, 700, [180, 60, 40, 255].into());
        // A heading across its top.
        let mut seen = flat.clone();
        for (x, y) in (60..600).flat_map(|x| (60..110).map(move |y| (x, y))) {
            seen.put_pixel(x, y, [250, 250, 250, 255].into());
        }
        let mut keep = |id, picture: image::RgbaImage| {
            let keep = b.read(|s| {
                let url = s.store.address(id).unwrap().to_owned();
                s.store.link.keep_page_picture(url, || Some(picture))
            });
            assert!(tokio::runtime::Handle::current().block_on(keep));
        };
        keep(first, seen);
        // As after a start: neither has drawn itself yet.
        b.update(|s, w, cx| {
            for id in [first, second] {
                s.board.borrow_mut().media.forget(id, cx);
                s.reads.remove(&id);
                s.read_card(id, w, cx);
            }
        })?;
        b.settle(|_| true, |s| s.reads.is_empty())?;
        let mut has = |id| b.read(|s| s.board.borrow().media.picture(id).is_some());
        assert!(has(first) && !has(second));
        // One kept of a page that had drawn nothing is not shown.
        let keep = b.read(|s| {
            let url = s.store.address(second).unwrap().to_owned();
            s.store.link.keep_page_picture(url, || Some(flat))
        });
        assert!(tokio::runtime::Handle::current().block_on(keep));
        b.update(|s, w, cx| s.read_card(second, w, cx))?;
        b.settle(|_| true, |s| s.reads.is_empty())?;
        let shown = b.read(|s| s.board.borrow().media.picture(second).is_some());
        assert!(!shown);
        Ok(())
    })
}

#[test]
fn every_page_has_its_row_in_an_order_that_stays() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            for n in 0..12 {
                s.open_page(format!("https://{n}.example/"), Origin::Field);
            }
        })?;
        b.settle(|_| true, |s| s.cards().len() == 12)?;
        let ids: Vec<_> = b.read(|s| s.cards().iter().map(|c| c.id).collect());
        let rows = |b: &mut Bench| {
            b.update(|s, w, cx| {
                let model = s.sidebar_model(w, cx);
                // Opened in one go they are one subject, led by the first.
                let inside = model.rows.into_iter().flat_map(|r| r.inside);
                let pages = inside.flat_map(|r| {
                    let under: Vec<_> = r.inside.iter().map(|r| r.key).collect();
                    std::iter::once(r.key).chain(under)
                });
                pages.collect::<Vec<_>>()
            })
        };
        let order: Vec<_> = ids.iter().map(|id| side::card_key(*id)).collect();
        assert_eq!(rows(b)?, order);
        b.update(|s, w, cx| s.open(ids[9], w, cx))?;
        draw(b)?;
        assert_eq!(rows(b)?, order);
        // What was put away has no row, and the others stay where they are.
        b.update(|s, _, _| s.working.away.insert(ids[3]))?;
        let left: Vec<_> = order.iter().copied().filter(|k| *k != order[3]).collect();
        assert_eq!(rows(b)?, left);
        Ok(())
    })
}

/// One step has the canvas to itself: Space goes on, a press anywhere too, and
/// Escape leads back. The screen is on for just as long.
#[test]
fn one_step_is_read_with_full_hands() -> anyhow::Result<()> {
    fn key(b: &mut Bench, key: &'static str) -> anyhow::Result<()> {
        let key = gpui::Keystroke::parse(key)?;
        b.cx.update_window(b.window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
        draw(b)
    }
    run(|b| {
        let rows = [
            ("one.example/a", "How to descale a kettle"),
            ("two.example/b", "A kettle and what it costs"),
        ];
        let subject = search::tests::found("how to descale a kettle", &rows)?;
        b.update(|s, _, cx| {
            s.place = Place::Canvas;
            s.dock.jump(1.);
            let query = "how to descale a kettle".into();
            let mode = search::Mode::Everything;
            s.begin_search(search::Search { query, mode }, cx);
            s.search.update(cx, |l, cx| {
                l.fill(None, subject, cx);
                l.finish(None, cx);
                l.ask_steps(cx);
                l.learned(Some(search::tests::a_guide(1)), cx);
            });
        })?;
        draw(b)?;
        let at = |b: &mut Bench| b.update(|s, _, cx| s.search.read(cx).alone_at());
        assert!(b.update(|s, _, cx| s.has_tools(cx) && !s.is_lit())?);
        b.update(|s, _, cx| s.search.update(cx, |l, cx| l.look_alone(None, cx)))?;
        draw(b)?;
        assert!(b.update(|s, _, cx| !s.has_tools(cx) && s.is_lit())?);
        key(b, "space")?;
        key(b, "right")?;
        key(b, "k")?;
        assert_eq!(at(b)?, Some(2));
        key(b, "left")?;
        assert_eq!(at(b)?, Some(1));
        let press = gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: b.read(|s| s.well().center()),
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        };
        b.cx.update_window(b.window, |_, w, cx| {
            w.dispatch_event(gpui::PlatformInput::MouseDown(press), cx);
        })?;
        draw(b)?;
        assert_eq!(at(b)?, Some(2));
        // Nobody has gone on for hours.
        b.cx.advance_clock(Duration::from_secs(2 * 60 * 60));
        draw(b)?;
        assert!(!b.update(|s, _, _| s.is_lit())?);
        key(b, "space")?;
        assert!(b.update(|s, _, _| s.is_lit())?);
        key(b, "escape")?;
        assert_eq!(at(b)?, None);
        assert!(b.update(|s, _, cx| s.search.read(cx).has_steps() && !s.is_lit())?);
        b.update(|s, w, cx| s.escape(w, cx))?;
        draw(b)?;
        assert!(!b.update(|s, _, cx| s.search.read(cx).has_steps())?);
        Ok(())
    })
}

#[test]
fn documents_dropped_on_the_board_keep_their_center_and_private_binding_on_quit(
) -> anyhow::Result<()> {
    run(|b| {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Empty.pdf");
        std::fs::write(&path, [])?;
        let center = Point::new(-437., 216.);
        b.update(|s, w, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.drop_files_at(vec![path.clone()], center, w, cx);
        })?;
        b.settle(
            |_| true,
            |s| s.open_page_id().is_some() && s.waiting_edits.borrow().is_empty(),
        )?;
        let (id, saving) = b.update(|s, _, cx| {
            let id = s.open_page_id().unwrap();
            let bounds = s.card(id).unwrap().bounds;
            assert_eq!(bounds.x + i32::from(bounds.width) / 2, center.x as i32);
            assert_eq!(bounds.y + i32::from(bounds.height) / 2, center.y as i32);
            (id, s.seal_pages(cx))
        })?;
        tokio::runtime::Handle::current().block_on(saving).unwrap();
        let frame = b.read(|s| s.store.link.latest());
        // The long form of it, also where the temporary folder has a short name.
        let real = path.canonicalize()?;
        let real = real.to_str().unwrap().trim_start_matches(r"\\?\");
        assert_eq!(frame.canvas.documents[&id].path.to_str(), Some(real));
        assert!(frame.canvas.bindings.anonymous.contains(&id));
        assert_eq!(frame.canvas.addresses[&id], "about:blank");
        Ok(())
    })
}

#[test]
fn documents_keep_input_on_return_escape_and_stale_answers() -> anyhow::Result<()> {
    run(|b| {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Form.pdf");
        std::fs::write(&path, b"%PDF-")?;
        b.update(|s, _, cx| {
            s.set_travel(Duration::ZERO, cx);
            s.open_document(path, (0, 0));
        })?;
        b.settle(
            |_| true,
            |s| s.open_page_id().is_some() && s.waiting_edits.borrow().is_empty(),
        )?;
        b.update(|s, w, cx| {
            let id = s.open_page_id().unwrap();
            assert!(!s.warn_pdf_close(&[id], w, cx));
            let mut first = s.ask_pdf(id, 1, w, cx).unwrap();
            let token = s.asking[0].id;
            assert!(s.accept_question(cx));
            assert_eq!(first.try_recv(), Ok(false));
            let mut next = s.ask_pdf(id, 2, w, cx).unwrap();
            s.answer_at(id, token, ask::Answer::Proceed, cx);
            assert!(matches!(
                next.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ));
            assert!(s.dismiss_question(cx));
            assert_eq!(next.try_recv(), Ok(false));
            let mut last = s.ask_pdf(id, 3, w, cx).unwrap();
            s.answer(ask::Answer::Proceed, cx);
            assert_eq!(last.try_recv(), Ok(true));
        })
    })
}

/// A run that broke off after an earlier answer is not a finished one.
#[test]
fn a_run_that_failed_is_not_said_to_be_finished() -> anyhow::Result<()> {
    use super::places::{TaskRow, TaskState, TasksView};
    run(|b| {
        b.update(|s, _, cx| {
            let here = s.workspace().expect("a workspace");
            let id = 7.into();
            let mut stands = |s: &mut Shell, state| {
                let task = TaskRow {
                    run: true,
                    workspace: Some((here, "Print".into())),
                    ..TaskRow::new(id, "Compare print shops".to_owned(), state)
                };
                let tasks = TasksView {
                    tasks: vec![task],
                    ..Default::default()
                };
                s.set_tasks(tasks, cx);
            };
            let said = |s: &Shell| s.going_on(here).map(|(_, said)| said.to_string());
            let told = |s: &Shell| s.needs().iter().any(|need| need.run == Some(id));
            stands(s, TaskState::Failed);
            let failed = Some("Couldn’t finish: Compare print shops");
            assert_eq!(said(s).as_deref(), failed);
            assert!(s.finished().is_empty());
            assert!(told(s));
            // They know of it, until it was begun again and failed again.
            s.places.passed.insert(id);
            stands(s, TaskState::Failed);
            assert!(!told(s));
            stands(s, TaskState::Running);
            stands(s, TaskState::Failed);
            assert!(told(s));
        })
    })
}

/// The launcher hears of a run through the window, also of one the window
/// does not show. Its end changes nothing but the run itself.
#[cfg(debug_assertions)]
#[test]
fn whoever_listens_is_told_how_a_run_ended() -> anyhow::Result<()> {
    use std::{cell::Cell, rc::Rc};
    use zephium_host::cards::runs::{Activity, Event, Update};
    run(|b| {
        let made = |b: &mut Bench| {
            let run = b.read(|s| s.store.link.made_up_run());
            run.ok_or_else(|| anyhow::anyhow!("no run"))
        };
        let (shown, _shown) = made(b)?;
        b.settle(
            |_| true,
            |s| {
                s.connected
                    .agent
                    .key
                    .is_some_and(|key| key.run == shown.run)
            },
        )?;
        let (asked, mut drive) = made(b)?;
        let finished = Event::Step(Activity::Finished);
        drive(Update::Agent(finished));
        b.settle(
            |_| true,
            |s| {
                s.over_told(asked.run)
                    .is_some_and(|told| told.line == "Finished work")
            },
        )?;
        let heard = Rc::new(Cell::new(None));
        let _listens = b.cx.update({
            let (heard, shell) = (heard.clone(), b.shell.clone());
            move |cx| {
                cx.observe(&shell, move |shell, cx| {
                    heard.set(shell.read(cx).over_told(asked.run).map(|told| told.going));
                })
            }
        });
        drive(Update::End(Ok(zephium_host::product::TaskState::Done)));
        b.settle(
            |_| true,
            |s| s.over_told(asked.run).is_some_and(|told| !told.going),
        )?;
        assert_eq!(heard.get(), Some(false));
        Ok(())
    })
}

#[cfg(debug_assertions)]
#[test]
fn streamed_words_of_a_run_out_of_view_redraw_nothing() -> anyhow::Result<()> {
    use std::{cell::Cell, rc::Rc};
    use zephium_host::cards::runs::{Event, Update};
    run(|b| {
        let made = |b: &mut Bench| {
            let run = b.read(|s| s.store.link.made_up_run());
            run.ok_or_else(|| anyhow::anyhow!("no run"))
        };
        let (shown, _shown) = made(b)?;
        b.settle(
            |_| true,
            |s| {
                s.connected
                    .agent
                    .key
                    .is_some_and(|key| key.run == shown.run)
            },
        )?;
        // What the sites are allowed is read at the start, and that is news.
        b.settle(|_| true, |s| s.everyday.view.is_some())?;
        let (asked, mut drive) = made(b)?;
        let says = |words: &str| Update::Agent(Event::Text(words.into()));
        let said = |words: &'static str| {
            move |s: &Shell| {
                s.over_told(asked.run)
                    .is_some_and(|told| told.words == words)
            }
        };
        // The first piece also changes what the run says it is doing.
        drive(says("The"));
        b.settle(|_| true, said("The"))?;
        let (drawn, heard) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(None)));
        let _listens = b.cx.update({
            let (drawn, heard, shell) = (drawn.clone(), heard.clone(), b.shell.clone());
            move |cx| {
                let draws = cx.observe(&shell, move |_, _| drawn.set(drawn.get() + 1));
                let read = shell.clone();
                let news = move |cx: &mut gpui::App| {
                    heard.set(read.read(cx).over_told(asked.run).map(|told| told.words));
                };
                (draws, Shell::over_hear(&shell, news, cx))
            }
        });
        drive(says("The body"));
        b.settle(|_| true, said("The body"))?;
        assert_eq!(drawn.get(), 0);
        let last = heard.take();
        assert_eq!(last.as_deref(), Some("The body"));
        drive(Update::Agent(Event::Plan(vec!["Look".into()])));
        b.settle(|_| true, |_| drawn.get() > 0)?;
        Ok(())
    })
}

/// What the service offers is chosen by its word or in its menu, for one
/// search, and never where it can't be paid for.
#[test]
fn a_source_of_the_service_is_added_to_one_search() -> anyhow::Result<()> {
    use zephium_search::{Depth, Extra, Offers};
    let offers = |left: &str| {
        let told = format!(
            r#"{{"credit_units":"1000","credits_remaining":"{left}","sources":[
            {{"id":"products","parts":["product"],"units":"15000"}}]}}"#
        );
        Offers::read(told.as_bytes()).ok()
    };
    run(|b| {
        b.update(|s, w, cx| {
            s.draw_searches(true);
            s.new_field(w, cx);
            // Before it has answered nothing is offered, and a word is a word.
            s.field.offers = None;
            s.type_in_field("products ", w, cx);
            s.site_typed(w, cx);
            assert_eq!(s.extra(), None);
            s.field.offers = offers("412000");
            s.type_in_field("papers ", w, cx);
            s.site_typed(w, cx);
            assert_eq!(s.extra(), None);
            s.type_in_field("products ", w, cx);
            s.site_typed(w, cx);
            assert_eq!(s.extra(), Some(Extra::Products));
            assert_eq!(s.field.text(cx), "");
            // Backspace takes it back and gives the word.
            assert!(s.give_back(w, cx));
            assert_eq!(s.extra(), None);
            assert_eq!(s.field.text(cx), "products");
            s.turn_extra(Some(Extra::Products), w, cx);
            s.type_in_field("quiet headphones", w, cx);
            assert_eq!(s.price().as_deref(), Some("Up to 15 credits"));
            assert_eq!(s.field_depth(), Depth::With(Extra::Products));
            // An address costs nothing, and neither does the agent here.
            s.type_in_field("https://example.org/", w, cx);
            assert_eq!(s.price(), None);
            s.type_in_field("quiet headphones", w, cx);
            // With too little left it stays, says so, and the search is free.
            s.field.offers = offers("8000");
            assert_eq!(s.extra(), Some(Extra::Products));
            assert_eq!(s.field_depth(), Depth::Engine);
            assert!(s.price().is_none() && s.short_of().is_some());
            // A site is not searched by it.
            s.field.offers = offers("412000");
            s.turn_site(Some("youtube".into()), w, cx);
            assert_eq!(s.extra(), None);
            s.turn_site(None, w, cx);
            assert_eq!(s.extra(), None);
            // It holds for one search.
            s.turn_extra(Some(Extra::Products), w, cx);
            s.type_in_field("quiet headphones", w, cx);
            s.accept_field(w, cx);
            s.new_field(w, cx);
            assert_eq!(s.extra(), None);
            s.field.offers = offers("412000");
            s.turn_extra(Some(Extra::Products), w, cx);
            s.store.link.private = true;
            assert_eq!(s.extra(), None);
            assert_eq!(s.field_depth(), Depth::Engine);
        })
    })
}

/// Tab turns between searching and the agent, and the words stay in hand.
#[test]
fn tab_turns_the_field_to_the_agent_and_back() -> anyhow::Result<()> {
    run(|b| {
        b.cx.update(bind_keys);
        let (first, _) = pages(b)?;
        for page in [false, true] {
            b.update(|s, w, cx| {
                if page {
                    s.show_page(first, w, cx);
                }
                s.command(Command::Field, w, cx);
                s.type_in_field("who wrote this", w, cx);
            })?;
            for asks in [true, false] {
                b.settle(|_| true, |_| true)?;
                b.cx.update_window(b.window, |_, w, cx| {
                    w.dispatch_keystroke(gpui::Keystroke::parse("tab").unwrap(), cx)
                })?;
                b.update(|s, w, cx| {
                    assert_eq!(s.field.agent, Some(asks), "over a page: {page}");
                    assert!(s.field.focused(w, cx));
                    assert_eq!(s.field.text(cx), "who wrote this");
                })?;
            }
            b.update(|s, w, cx| s.field.close(w, cx))?;
        }
        Ok(())
    })
}

/// Turned to the agent over a page, the words go along and the page comes
/// with them; one press leaves it out, and turning back is the page again.
#[test]
fn a_question_over_a_page_takes_the_page_along() -> anyhow::Result<()> {
    run(|b| {
        let (first, _) = pages(b)?;
        b.update(|s, w, cx| {
            s.show_page(first, w, cx);
            s.command(Command::Field, w, cx);
            assert_eq!(s.field.target, field::Target::Page(first));
            s.type_in_field("who wrote this", w, cx);
            s.turn_agent(true, w, cx);
            assert_eq!(s.field.target, field::Target::New);
            assert_eq!(s.field.text(cx), "who wrote this");
            assert_eq!(s.comes_along(), [first]);
            s.turn_along(first, w, cx);
            assert!(s.comes_along().is_empty());
            s.turn_along(first, w, cx);
            assert_eq!(s.comes_along(), [first]);
            s.turn_agent(false, w, cx);
            assert_eq!(s.field.target, field::Target::Page(first));
            assert_eq!(s.field.text(cx), "who wrote this");
        })
    })
}

/// What lies on the canvas is found again where the view was left empty, and
/// keeps its place beside the agent.
#[test]
fn the_view_keeps_what_was_in_sight() -> anyhow::Result<()> {
    run(|b| {
        let cards = notes(b, 1)?;
        let card = cards[0].1.rect();
        let sees = move |s: &Shell, cx: &gpui::App| {
            camera::shows(s.canvas.read(cx).camera(), card, s.area())
        };
        let from = b.update(|s, _, cx| {
            let far = Camera::new(card.center() + Point::new(9000., 0.), 1.);
            s.canvas.update(cx, |c, cx| {
                c.set_camera(far, cx);
                c.untouch();
            });
            s.unsure = true;
            s.find_sight(cx);
            assert!(sees(s, cx));

            // At the edge the agent is about to take.
            let (area, now) = (s.area(), s.canvas.read(cx).camera());
            let edge = now.project(card, area.view).end().x - area.free.end().x;
            let from = Camera::new(now.center + Point::new(edge / now.zoom(), 0.), now.zoom());
            s.canvas.update(cx, |c, cx| c.set_camera(from, cx));
            assert!(sees(s, cx));
            from
        })?;
        let turned = |b: &mut Bench, out: bool| -> anyhow::Result<()> {
            b.update(|s, w, cx| s.toggle_talk(w, cx))?;
            for _ in 0..200 {
                b.cx.advance_clock(zephium_ui::motion::LOADER_FRAME);
                b.update(|_, _, cx| cx.notify())?;
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
                if b.read(|s| !s.tools.aside.moving()) {
                    break;
                }
            }
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            assert!(b.read(|s| s.aside_out() == out && !s.tools.aside.moving()));
            Ok(())
        };
        turned(b, true)?;
        b.update(|s, _, cx| assert!(sees(s, cx), "the agent lies over it"))?;
        turned(b, false)?;
        b.update(|s, _, cx| {
            let back = s.canvas.read(cx).camera();
            assert!(
                (back.center - from.center).x.abs() < 1.,
                "it did not go back"
            );
        })
    })
}

/// Whatever is opened, closed or left for somebody who talks in the chat,
/// the next words are said there too. What they open themselves takes it.
#[test]
fn who_talks_keeps_the_keyboard() -> anyhow::Result<()> {
    use zephium_host::cards::runs::own::{Is, Thing};
    let card = |room, id| Thing {
        is: Some(Is::Card(room, id)),
        title: String::new(),
        facts: String::new(),
        url: None,
        text: String::new(),
    };
    run(|b| {
        let (first, second) = pages(b)?;
        let home = b.read(|s| s.workspace()).unwrap();
        b.update(|s, w, cx| {
            s.go_back(w, cx);
            s.toggle_talk(w, cx);
        })?;
        draw(b)?;
        draw(b)?;
        b.update(|s, w, cx| s.speak_here(w, cx))?;
        let stays = |b: &mut Bench, what: &str, place: fn(Place) -> bool| -> anyhow::Result<()> {
            b.settle(
                |_| true,
                |s| place(s.place) && s.waiting_edits.borrow().is_empty(),
            )?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| assert!(s.speaks_here(w, cx), "{what}"))
        };
        let open = |place| matches!(place, Place::Open(_));
        let new = b.update(|s, _, _| s.opens("https://new.invalid/".into(), "New".into(), true))?;
        stays(b, "a new page took it", open)?;
        drop(new);
        for id in [first, second] {
            b.update(|s, w, cx| {
                let thing = card(home, id);
                s.by_hand(w, cx, |s, w, cx| s.brings_up(thing, w, cx))
                    .unwrap();
            })?;
            b.settle(|_| true, |s| s.open_page_id() == Some(id))?;
            stays(b, "a page brought to the front took it", open)?;
        }
        let closed =
            b.update(|s, w, cx| s.by_hand(w, cx, |s, w, cx| s.lets_go(vec![second], w, cx)))?;
        assert!(closed.is_some());
        b.settle(|_| true, |s| s.card(second).is_none())?;
        stays(b, "a page that was closed took it", |place| {
            matches!(place, Place::Open(_) | Place::Canvas)
        })?;
        b.update(|s, _, _| {
            s.enqueue(m::Ask::Edit(Intent::CreateWorkspace("Move".into())));
        })?;
        b.settle(|_| true, |s| s.workspace() != Some(home))?;
        b.update(|s, w, cx| s.speak_here(w, cx))?;
        b.update(|s, w, cx| {
            let thing = card(home, first);
            s.by_hand(w, cx, |s, w, cx| s.brings_up(thing, w, cx))
                .unwrap();
        })?;
        b.settle(|_| true, |s| s.open_page_id() == Some(first))?;
        stays(b, "another workspace took it", open)?;
        // It is theirs to take away.
        b.update(|s, w, cx| {
            assert!(!s.companion.stays);
            s.go_back(w, cx);
            s.focus_canvas(w, cx);
            s.open_card(first, w, cx);
        })?;
        b.settle(|_| true, |s| s.place == Place::Open(first))?;
        b.update(|s, w, cx| assert!(!s.speaks_here(w, cx)))
    })
}

/// A note that is to stand beside a page does so on the canvas and in the
/// list, while the page stays in front. Taken back it is in neither.
#[test]
fn a_note_stands_beside_the_page_they_named() -> anyhow::Result<()> {
    use super::conversation::dialogue::TalkIntent;
    use zephium_core::ids::ResourceId;
    use zephium_host::cards::runs::own::{Do, Is, Receipt, Step};
    run(|b| {
        let (first, second) = pages(b)?;
        let key = b.read(|s| s.store.link.made_up_run());
        let (key, _tell) = key.ok_or_else(|| anyhow::anyhow!("no run"))?;
        let acts = |b: &mut Bench, step: Step| -> anyhow::Result<Receipt> {
            let does = b.read(|s| s.store.link.does_here(key, vec![step]));
            let does = does.ok_or_else(|| anyhow::anyhow!("no hands"))?;
            let does = tokio::spawn(does);
            b.settle(|_| true, |_| does.is_finished())?;
            let made = tokio::runtime::Handle::current().block_on(does)?;
            let made = made.and_then(|mut made| made.pop());
            made.ok_or_else(|| anyhow::anyhow!("nothing was done"))
        };
        let write = |b: &mut Bench, to: Option<Is>| -> anyhow::Result<(ResourceId, Receipt)> {
            let made = acts(
                b,
                Step {
                    to,
                    stands: true,
                    text: "# Lisbon\n\nRead about it".into(),
                    ..Step::new(Do::Note)
                },
            )?;
            let Some(Is::Note(note)) = made.things[0].is else {
                anyhow::bail!("no note: {made:?}")
            };
            b.settle(|_| true, |s| s.note_here(note).is_some())?;
            Ok((note, made))
        };
        let lies = |s: &Shell, note: CardId| s.card(note).unwrap().bounds.rect();
        b.update(|s, w, cx| s.open_card(second, w, cx))?;
        b.settle(|_| true, |s| s.open_page_id() == Some(second))?;
        let (id, did) = write(b, Some(Is::Page("https://b.example/".into())))?;
        assert_eq!(did.says, "Note, beside b.example");
        let note = b.read(|s| {
            assert_eq!(s.open_page_id(), Some(second), "the page lost the front");
            let note = s.note_here(id).unwrap();
            let (other, page, at) = (lies(s, first), lies(s, second), lies(s, note));
            assert!(!at.overlaps(page) && !at.overlaps(other));
            let near = page.expand(Point::new(at.size.x + 100., at.size.y + 100.));
            assert!(
                near.overlaps(at),
                "it lies away from its page: {at:?} {page:?}"
            );
            assert!(s.store.state.canvas.outline.contains(&note));
            let made = s.made(&did);
            assert_eq!(
                (made.name.as_ref(), made.end.as_ref()),
                ("Lisbon", "Note, beside b.example")
            );
            assert_eq!(
                (made.sign, made.card),
                (zephium_ui::sign::Sign::Note, Some(note))
            );
            note
        });
        // It is there when they leave the page, and a press on what it says
        // it did leads to it, also from the page.
        for press in [false, true] {
            b.update(|s, w, cx| match press {
                true => {
                    s.open_card(second, w, cx);
                    s.arrived(Some(second), w, cx);
                    s.talk_intent(&TalkIntent::Own(Is::Note(id)), w, cx);
                }
                false => s.go_back(w, cx),
            })?;
            b.settle(|_| true, |s| s.place == Place::Canvas)?;
            draw(b)?;
            b.update(|s, _, cx| {
                let camera = s.canvas.read(cx).camera();
                assert!(
                    crate::shell::camera::shows(camera, lies(s, note), s.area()),
                    "it is out of sight, {press}"
                );
                assert!(s.places.open.is_none());
            })?;
        }
        // On the canvas the next one comes into view.
        let (other, did) = write(b, None)?;
        assert_eq!(did.says, "Note, on the canvas");
        b.update(|s, _, cx| {
            let at = lies(s, s.note_here(other).unwrap());
            assert!(
                s.cards()
                    .iter()
                    .filter(|c| c.bounds.rect().overlaps(at))
                    .count()
                    == 1
            );
            assert!(crate::shell::camera::sees(
                s.canvas.read(cx).camera(),
                at,
                s.area()
            ));
        })?;
        for _ in 0..2 {
            assert!(acts(b, Step::new(Do::Undo))?.done);
        }
        b.settle(
            |_| true,
            |s| {
                let outline = &s.store.state.canvas.outline;
                s.note_here(id).is_none()
                    && s.note_here(other).is_none()
                    && !outline.contains(&note)
            },
        )?;
        b.read(|s| assert!(s.card(first).is_some() && s.card(second).is_some()));
        Ok(())
    })
}

/// Whatever says something, only the newest line is there.
#[test]
fn a_newer_notice_takes_the_place_of_the_older() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.notice("Couldn’t open this page. Try again.", cx);
            s.say(
                zephium_ui::sign::Sign::Bookmark,
                "Kept in your bookmarks",
                None,
                cx,
            );
            assert!(s.notices.message.is_none() && s.says("Kept in your bookmarks"));
            s.confirmed("Link copied", cx);
            assert!(s.notices.message.is_some() && !s.says("Kept in your bookmarks"));
        })
    })
}

/// The key for it takes back what was said last, until something else is done.
#[test]
fn undo_takes_back_what_the_notice_says() -> anyhow::Result<()> {
    run(|b| {
        let notes = notes(b, 1)?;
        let back = std::rc::Rc::new(std::cell::Cell::new(0));
        b.update(|s, w, cx| {
            let sign = zephium_ui::sign::Sign::Delete;
            let says = |s: &mut Shell, cx: &mut Context<Shell>| {
                let back = back.clone();
                let undo = move |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                    back.set(back.get() + 1);
                    s.unsay(cx);
                };
                s.say(sign, "Removed", Some(("Undo", std::rc::Rc::new(undo))), cx);
            };
            says(s, cx);
            s.undo(w, cx);
            assert!(back.get() == 1 && !s.says("Removed"));
            assert!(!s.undo_said(w, cx), "it is taken back once");
            says(s, cx);
            let (id, at) = notes[0];
            s.enqueue(m::Ask::Place(vec![(
                id,
                Bounds {
                    x: at.x + 900,
                    ..at
                },
            )]));
            assert!(!s.undo_said(w, cx), "the note was moved after it");
            assert_eq!(back.get(), 1);
        })
    })
}

/// A private window has no history, and that is not a fault.
#[test]
fn history_in_a_private_window_is_calm() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, w, cx| {
            s.store.link.private = true;
            s.show_tool(tools::Tool::History, w, cx);
        })?;
        b.settle(|_| true, |_| true)?;
        b.update(|s, _, _| {
            assert!(s.notices.message.is_none());
            assert!(s
                .everyday
                .view
                .as_ref()
                .is_none_or(|v| !v.history.value.loaded));
        })
    })
}
