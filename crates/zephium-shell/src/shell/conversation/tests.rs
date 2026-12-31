use gpui::Focusable as _;
use zephium_ui::parts::inline::TextareaState;

use super::dialogue::{Came, Listed};
use crate::model::ResourceId;
use crate::shell::bench::{run, Bench};
use crate::shell::Shell;

fn draw(b: &mut Bench) -> anyhow::Result<()> {
    b.cx.run_until_parked();
    b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
    b.cx.run_until_parked();
    Ok(())
}

fn line(s: &Shell) -> gpui::Entity<TextareaState> {
    let line = s.companion.line();
    line.unwrap_or_else(|| panic!("there is no field"))
}

fn open(b: &mut Bench) -> anyhow::Result<()> {
    b.update(|s, w, cx| s.toggle_talk(w, cx))?;
    draw(b)?;
    draw(b)?;
    b.update(|s, w, cx| {
        assert!(s.aside_out());
        s.speak_here(w, cx);
        assert!(s.speaks_here(w, cx));
    })
}

/// What was asked is never lost, also where nobody can answer yet.
#[test]
fn what_is_said_stands_in_the_conversation() -> anyhow::Result<()> {
    run(|b| {
        open(b)?;
        b.update(|s, w, cx| {
            line(s).update(cx, |l, cx| l.set_value("Which one is quieter?", w, cx));
            s.converse(None, w, cx);
            assert!(line(s).read(cx).value().is_empty());
        })?;
        draw(b)?;
        let said = |s: &mut Shell, cx: &mut gpui::Context<Shell>| !s.dialogue.read(cx).is_empty();
        b.update(|s, _, cx| assert!(said(s, cx), "it is not there while it is on its way"))?;
        b.settle(|_| true, |s| s.connected.agent.start.is_none())?;
        draw(b)?;
        b.update(|s, w, cx| {
            assert!(said(s, cx), "it went when nobody could answer");
            assert!(s.speaks_here(w, cx), "the keyboard was taken away");
        })
    })
}

/// Opened from here, the menu of models stays here: the field at the top stays
/// closed and takes no keyboard.
#[test]
fn choosing_who_answers_leaves_the_keyboard_here() -> anyhow::Result<()> {
    run(|b| {
        open(b)?;
        for known in [false, true] {
            b.update(|s, w, cx| {
                s.field.models.know(known.then(Vec::new));
                s.open_models(true, w, cx);
            })?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| {
                assert!(s.field.models.open && !s.field.open, "known {known}");
                let mine = line(s).focus_handle(cx).is_focused(w);
                assert_eq!(mine, !known, "known {known}");
                s.close_models(w, cx);
            })?;
            draw(b)?;
            draw(b)?;
            b.update(|s, w, cx| {
                assert!(!s.field.open && !s.field.models.open, "known {known}");
                assert!(s.speaks_here(w, cx), "known {known}");
            })?;
        }
        Ok(())
    })
}

/// A tap's press and release come with no frame between them, and the press
/// outside the menu has put it away before the button opens it again.
#[test]
fn a_second_press_leaves_one_menu_and_the_field_closed() -> anyhow::Result<()> {
    run(|b| {
        open(b)?;
        b.update(|s, w, cx| s.open_models(true, w, cx))?;
        draw(b)?;
        b.update(|s, w, cx| {
            s.close_models(w, cx);
            s.open_models(true, w, cx);
        })?;
        draw(b)?;
        draw(b)?;
        b.update(|s, _, _| {
            assert!(s.field.models.open && s.field.models.beside);
            assert!(!s.field.open, "the field opened with its own menu");
        })
    })
}

/// The newest stands first and large, the one before keeps its words, and an
/// older one is a line that opens where it stands.
#[test]
fn what_was_said_gives_way_to_what_is_said() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.dialogue.update(cx, |d, cx| {
                let one = |run: u128| Listed {
                    run: run.into(),
                    asked: format!("Question {run}").into(),
                    page: None,
                };
                let runs = |d: &super::dialogue::Dialogue| d.runs().collect::<Vec<_>>();
                let ids = |of: &[u128]| of.iter().map(|n| ResourceId::from(*n)).collect::<Vec<_>>();
                // As they lie on the canvas, which is not when they were asked.
                d.list(vec![one(3), one(1), one(2)]);
                assert_eq!(runs(d), ids(&[3, 2, 1]));
                assert_eq!(d.stand(1.into()), Some((false, false)));
                assert_eq!(d.stand(2.into()), Some((false, true)));
                assert_eq!(d.stand(3.into()), Some((true, true)));
                d.show(1.into(), cx);
                assert_eq!(d.stand(1.into()), Some((true, true)));

                // It is there while it is on its way, and once it has a run.
                d.go_on();
                assert_eq!(d.follows(), Some(3.into()));
                d.stands(None, Some("Question 4".into()), None, cx);
                assert_eq!(runs(d), ids(&[3, 2, 1]));
                d.list(vec![one(1), one(2), one(3), one(4)]);
                assert_eq!(runs(d), ids(&[4, 3, 2, 1]));
                assert_eq!(d.follows(), None);
                assert_eq!(d.stand(4.into()), Some((true, true)));

                // Another workspace has its own.
                d.list(vec![one(9)]);
                assert_eq!(runs(d), ids(&[9]));
                d.list(vec![]);
                assert!(d.is_empty());
            })
        })
    })
}

/// What is told to one that works is seen at once, and once only when the
/// run has taken it in.
#[test]
fn what_was_said_is_there_once() -> anyhow::Result<()> {
    run(|b| {
        b.update(|s, _, cx| {
            s.dialogue.update(cx, |d, _| {
                let run = ResourceId::from(1_u128);
                let tell = |d: &mut super::dialogue::Dialogue, said: &[&str]| {
                    let came = Came {
                        live: true,
                        said: said.iter().map(|s| s.to_string().into()).collect(),
                        ..Came::default()
                    };
                    d.pretend(run, "Which one?".into(), (None, None), came);
                };
                tell(d, &[]);
                d.say_more(run, "The quiet one".into());
                d.say_more(run, "Under €300".into());
                assert_eq!(d.said(run), ["The quiet one", "Under €300"]);
                tell(d, &["The quiet one"]);
                assert_eq!(d.said(run), ["The quiet one", "Under €300"]);
                d.unsay(run, "Under €300");
                assert_eq!(d.said(run), ["The quiet one"]);
            })
        })
    })
}

/// Two questions a restart left behind: the later one was asked beside a
/// page, and has nothing on the canvas.
#[cfg(debug_assertions)]
#[test]
fn a_restart_brings_the_last_answer_of_the_canvas_back() -> anyhow::Result<()> {
    use std::sync::Arc;
    use zephium_core::product as p;
    use zephium_host::cards::runs::Error;
    run(|b| {
        let made = |b: &mut Bench| {
            let run = b.read(|s| s.store.link.made_up_run());
            run.ok_or_else(|| anyhow::anyhow!("no run"))
        };
        let (mut earlier, mut later) = (made(b)?.0.run, made(b)?.0.run);
        if later < earlier {
            std::mem::swap(&mut earlier, &mut later);
        }
        let known = move |s: &Shell| {
            let runs = &s.store.state.runs.entries;
            runs.contains_key(&earlier) && runs.contains_key(&later)
        };
        b.settle(|_| true, known)?;
        b.update(|s, _, _| {
            let page = p::CardId::generate();
            let state = Arc::make_mut(&mut s.store.state);
            let canvas = Arc::make_mut(&mut state.canvas);
            Arc::make_mut(&mut canvas.bindings).pages.insert(page);
            for (run, changed, beside) in [(earlier, 1, false), (later, 2, true)] {
                let card = p::Card {
                    id: p::CardId::generate(),
                    kind: p::CardKind::AgentSession(run),
                    title: "Which one?".into(),
                    origin: p::Origin::Card(page),
                    group: p::GroupId::generate(),
                    bounds: p::Bounds {
                        x: 0,
                        y: 0,
                        width: 400,
                        height: 300,
                    },
                    placed_by: p::PlacedBy::System,
                    open: false,
                    changed,
                };
                Arc::make_mut(&mut canvas.run_cards).insert(card.id, card);
                let runs = Arc::make_mut(&mut state.runs);
                let row = runs.entries.get_mut(&run).map(Arc::make_mut);
                let row = row.unwrap_or_else(|| panic!("no run"));
                (row.live, row.beside) = (false, beside);
                row.state = p::TaskState::Waiting;
            }
            assert_eq!(s.last_on_canvas(), Some(earlier));

            // What stopped goes on, what broke is tried again.
            let row = &s.store.state.runs.entries[&earlier];
            let mut row = (**row).clone();
            assert_eq!(super::told::goes_on(&row).as_deref(), Some("Continue"));
            row.error = Some(Error::Unavailable);
            assert_eq!(super::told::goes_on(&row).as_deref(), Some("Try again"));
            row.error = Some(Error::Unknown);
            assert!(
                super::told::goes_on(&row).is_none(),
                "it may have been done"
            );
            (row.error, row.state) = (None, p::TaskState::Done);
            assert!(super::told::goes_on(&row).is_none());
        })
    })
}

/// A sentence that stands nowhere else says itself which page it is from, and
/// leads to that page's own words.
#[test]
fn a_short_answer_keeps_the_mark_of_its_page() -> anyhow::Result<()> {
    use zephium_host::cards::runs::{Section, Span};
    use zephium_ui::parts::answer::Run;

    use crate::shell::answer::{AnswerView, Block, Part, Source};

    let words = vec![
        Span::Plain("The body has 33 MP.".into()),
        Span::Says {
            page: 1,
            words: "resolution: 33 MP".into(),
        },
    ];
    let part = Part::Written(Section::Text {
        words: words.clone(),
    });
    let page = Source {
        card: None,
        site: "cameras.example.org".into(),
        icon: None,
        title: "A7C II body".into(),
        url: None,
        live: false,
        entered: false,
        picture: None,
    };
    let view = AnswerView {
        card: crate::model::CardId::generate(),
        asked: "".into(),
        blocks: vec![Block { id: 0, part }],
        sources: vec![page],
        next: None,
        said: None,
        stands: None,
        made: None,
        road: None,
    };
    assert_eq!(view.own_words(1), Some("resolution: 33 MP"));
    assert_eq!(view.own_words(2), None);
    run(|b| {
        b.update(|s, _, cx| {
            let runs = s.answers().read(cx).margin_words(&view, &words, cx);
            assert!(matches!(&runs[..], [Run::Plain(_), Run::Mark(mark)]
                if mark.source == 1 && mark.site == "cameras.example.org"));
        })
    })
}

/// While the chat has the agent, the canvas keeps what it had, and has it
/// again once that is over or they ask there.
#[cfg(debug_assertions)]
#[test]
fn the_chat_leaves_the_canvas_as_it_was() -> anyhow::Result<()> {
    use std::sync::Arc;
    use zephium_core::product as p;
    use zephium_host::cards::runs::Asks;
    run(|b| {
        let made = |b: &mut Bench| {
            let run = b.read(|s| s.store.link.made_up_run());
            run.ok_or_else(|| anyhow::anyhow!("no run"))
        };
        let (drawn, said) = (made(b)?.0, made(b)?.0);
        let known = move |s: &Shell| {
            let runs = &s.store.state.runs.entries;
            runs.contains_key(&drawn.run) && runs.contains_key(&said.run)
        };
        b.settle(|_| true, known)?;
        let is = |s: &mut Shell, run, aside, live| {
            let runs = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).runs);
            let row = runs.entries.get_mut(&run).map(Arc::make_mut);
            let row = row.unwrap_or_else(|| panic!("no run"));
            (row.aside, row.live, row.asks) = (aside, live, None);
            row.state = match live {
                true => p::TaskState::Running,
                false => p::TaskState::Done,
            };
        };
        b.update(|s, w, cx| {
            is(s, drawn.run, false, false);
            is(s, said.run, true, true);
            s.connected.agent.key = Some(drawn);
            s.restore_agent(w, cx);
            let at_hand = |s: &Shell| (s.connected.agent.aside, s.connected.agent.key);
            assert_eq!(at_hand(s), (true, Some(said)));
            assert!(s.is_talk(said.run) && !s.is_talk(drawn.run));
            is(s, said.run, true, false);
            s.restore_agent(w, cx);
            assert_eq!(at_hand(s), (false, Some(drawn)));
            assert!(s.connected.agent.done);

            // It waits for an answer, and the agent is free until then.
            is(s, said.run, true, true);
            s.restore_agent(w, cx);
            assert_eq!(at_hand(s), (true, Some(said)));
            is(s, said.run, true, false);
            let runs = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).runs);
            if let Some(row) = runs.entries.get_mut(&said.run) {
                let row = Arc::make_mut(row);
                row.state = p::TaskState::NeedsYou;
                row.asks = Some(Asks {
                    question: "Where to?".into(),
                    answers: vec!["The sea".into(), "Mountains".into()],
                    said: None,
                });
            }
            s.restore_agent(w, cx);
            assert_eq!(at_hand(s), (false, Some(drawn)));

            // Their answer goes to it, and not to what stands on the canvas.
            let answer = s.reply_now(said, "The sea".into());
            s.reply_to(said, answer, w, cx);
            assert_eq!(at_hand(s), (true, Some(said)));
            assert!(s.connected.agent.start.is_some());
        })
    })
}

/// One is drawn on the canvas and two are answered in the chat, all at once.
/// Each goes on where it was asked, none is told what belongs to another, and
/// the one that asks for something is the one at hand.
#[cfg(debug_assertions)]
#[test]
fn three_go_on_side_by_side() -> anyhow::Result<()> {
    use std::sync::Arc;
    use zephium_core::product as p;
    use zephium_host::cards::runs::{DecisionView, Effect, RunView};
    run(|b| {
        let mut keys = vec![];
        for _ in 0..3 {
            let run = b.read(|s| s.store.link.made_up_run());
            keys.push(run.ok_or_else(|| anyhow::anyhow!("no run"))?.0);
        }
        let [drawn, first, second] = keys[..] else {
            anyhow::bail!("not three")
        };
        let known = move |s: &Shell| {
            let runs = &s.store.state.runs;
            [drawn, first, second]
                .iter()
                .all(|key| runs.entries.contains_key(&key.run))
        };
        b.settle(|_| true, known)?;
        let change = |s: &mut Shell, run, with: &dyn Fn(&mut RunView)| {
            let runs = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).runs);
            let row = runs.entries.get_mut(&run).map(Arc::make_mut);
            with(row.unwrap_or_else(|| panic!("no run")));
        };
        open(b)?;
        b.update(|s, w, cx| {
            change(s, drawn.run, &|row| row.aside = false);
            for key in [first, second] {
                change(s, key.run, &|row| row.aside = true);
            }
            s.connected.agent.key = Some(drawn);
            s.connected.agent.live = true;

            // It works on the canvas, and what they say here is not for it.
            line(s).update(cx, |l, cx| l.set_value("And in winter?", w, cx));
            s.converse(None, w, cx);
            let agent = &s.connected.agent;
            assert!(agent.aside && agent.start.is_some() && agent.words == "And in winter?");

            // The next one is said before that has begun.
            line(s).update(cx, |l, cx| l.set_value("7 + 5", w, cx));
            s.converse(None, w, cx);
            assert_eq!(s.connected.agent.words, "And in winter?");
            assert!(line(s).read(cx).value().is_empty());

            // Both have begun. The later one is at hand, and what is drawn
            // still goes on.
            let agent = &mut s.connected.agent;
            (agent.start, agent.key) = (None, Some(second));
            change(s, drawn.run, &|row| {
                row.plan = vec!["Read three pages".into()]
            });
            s.restore_agent(w, cx);
            assert_eq!(s.connected.agent.key, Some(second));
            let plan = |s: &Shell| s.canvas_has().map(|(key, plan)| (key, plan.to_vec()));
            assert_eq!(plan(s), Some((drawn, vec!["Read three pages".to_owned()])));
            assert_eq!(s.store.state.runs.active.len(), 3);

            // What is drawn has to know something. That is shown at once, and
            // the others go on without it.
            let asks = DecisionView {
                card: None,
                id: ResourceId::generate(),
                effect: Effect::Enter,
                target: "https://example.com".into(),
                preview: "https://example.com/orders".into(),
                cost: None,
                why: String::new(),
            };
            let asks = Arc::new(asks);
            change(s, drawn.run, &|row| row.permission = Some(asks.clone()));
            s.restore_agent(w, cx);
            assert_eq!(s.connected.agent.key, Some(drawn));
            assert!(s.flow.stop.is_some());

            // It was answered and is done. One of the others is taken up, and
            // the one that ends unseen is told of.
            change(s, drawn.run, &|row| {
                (row.permission, row.live) = (None, false);
                row.state = p::TaskState::Done;
            });
            s.restore_agent(w, cx);
            assert!(s.flow.stop.is_none() && s.connected.agent.aside);
            s.show_aside(false, cx);
            s.companion.found = false;
            let other = match s.connected.agent.key == Some(first) {
                true => second,
                false => first,
            };
            change(s, other.run, &|row| {
                (row.live, row.state) = (false, p::TaskState::Done);
            });
            s.restore_agent(w, cx);
            assert!(s.companion.found);
        })
    })
}

/// What the agent does here is seen where it belongs, and a setting says what
/// it was.
#[test]
fn what_the_agent_does_is_done_in_this_window() -> anyhow::Result<()> {
    use super::super::places::{settings::themes, Panel};
    use zephium_host::cards::runs::own::{Is, Shelf, Thing};
    use zephium_ui::recipe::Light;
    run(|b| {
        let thing = |is| Thing {
            is: Some(is),
            title: String::new(),
            facts: String::new(),
            url: None,
            text: String::new(),
        };
        b.update(|s, w, cx| {
            for (shelf, panel) in [
                (Shelf::Tasks, Panel::Tasks),
                (Shelf::Notes, Panel::Notes),
                (Shelf::History, Panel::History),
            ] {
                assert!(s.brings_up(thing(Is::Place(shelf)), w, cx).is_ok());
                assert!(s.in_sight(panel));
            }
            assert!(s
                .brings_up(thing(Is::Page("https://a.de".into())), w, cx)
                .is_err());
        })?;
        let set = |b: &mut Bench, value: &'static str, expected: Light| {
            let was = b.update(|s, _, cx| s.sets("look.dark", value, cx).map(|(_, was)| was))?;
            b.settle(
                |_| true,
                |s| {
                    let space = Some(s.store.scope().0.space);
                    themes::appearance(&s.store.state.settings.value, space) == expected
                },
            )?;
            anyhow::Ok(was)
        };
        set(b, "dark", Light::Dark)?.unwrap();
        assert_eq!(set(b, "light", Light::Light)?, Ok(Some("dark".into())));
        b.read(|s| {
            let all = s.settings_for_agents();
            let on = |id: &str| {
                let is = |t: &&Thing| t.is == Some(Is::Setting(id.into()));
                all.iter()
                    .find(is)
                    .is_some_and(|t| t.facts.starts_with("on"))
            };
            assert!(on("look.light") && !on("look.dark"));
        });
        let none = b.update(|s, _, cx| s.sets("no.such", "on", cx).is_err())?;
        assert!(none);
        Ok(())
    })
}

/// What is said in the chat takes nothing from the middle.
#[test]
fn the_day_stays_while_one_talks() -> anyhow::Result<()> {
    use std::sync::Arc;
    use zephium_core::product as p;
    run(|b| {
        let run = b.read(|s| s.store.link.made_up_run());
        let (run, _tell) = run.ok_or_else(|| anyhow::anyhow!("no run"))?;
        b.settle(
            |_| true,
            |s| s.store.state.runs.entries.contains_key(&run.run),
        )?;
        b.update(|s, _, cx| {
            assert!(s.shows_day() && s.only_day(cx), "it is no empty day");
            let state = Arc::make_mut(&mut s.store.state);
            let runs = Arc::make_mut(&mut state.runs);
            let row = runs.entries.get_mut(&run.run).map(Arc::make_mut);
            row.unwrap_or_else(|| panic!("no run")).aside = true;
            let id = crate::model::CardId::generate();
            let canvas = Arc::make_mut(&mut state.canvas);
            let card = p::Card {
                id,
                kind: p::CardKind::AgentSession(run.run),
                title: "How long is the Nile?".into(),
                origin: p::Origin::Field,
                group: p::GroupId::generate(),
                bounds: p::Bounds {
                    x: 0,
                    y: 0,
                    width: 360,
                    height: 200,
                },
                placed_by: p::PlacedBy::System,
                open: false,
                changed: 1,
            };
            Arc::make_mut(&mut canvas.run_cards).insert(id, card.clone());
            canvas.cards = vec![Arc::new(card)].into();
            assert!(s.shows_day() && s.only_day(cx), "the talk took it");
        })
    })
}

/// A question about what is theirs is asked in the talk, any other hangs from
/// the field: each of them once.
#[test]
fn a_question_stands_in_one_place() -> anyhow::Result<()> {
    use crate::shell::flow::{Consequence, StopView};
    run(|b| {
        open(b)?;
        for (kind, hangs) in [(Consequence::Here, false), (Consequence::Send, true)] {
            b.update(|s, _, cx| {
                s.connected.agent.aside = true;
                let stop = StopView {
                    command: "".into(),
                    step: "Delete “Rent”".into(),
                    target: None,
                    kind,
                    site: "".into(),
                    page: None,
                    why: None,
                    cost: None,
                    always: None,
                };
                s.stop_before(Some(stop), cx);
            })?;
            draw(b)?;
            b.update(|s, _, cx| {
                assert_eq!(s.asked_in_talk(), !hangs);
                assert_eq!(s.companion.hangs.heads_open(), hangs);
                assert!(s.waits_here(cx).is_none(), "it is said twice");
                assert_eq!(s.stop_sheet(cx).is_some(), hangs);
            })?;
        }
        Ok(())
    })
}
