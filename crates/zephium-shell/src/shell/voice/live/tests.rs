use super::*;
mod journey;

/// A session nobody answers. What it would say is told by hand.
pub(in crate::shell) fn unanswered(
    b: &mut bench::Bench,
) -> anyhow::Result<tokio::sync::mpsc::Receiver<Event>> {
    struct Nothing;
    impl zephium_host::voice::live::Audio for Nothing {
        fn run(&self, _: &Arc<zephium_host::voice::live::Link>) -> Result<(), Fault> {
            Ok(())
        }
    }
    let nobody = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = nobody.local_addr()?.port();
    let id = m::ResourceId::generate().to_string();
    let (session, events) = Session::with_audio(port, id, Arc::default(), Arc::new(Nothing));
    b.update(|s, _, cx| s.attach_live(session, cx))?;
    std::thread::spawn(move || nobody.accept());
    Ok(events)
}

type Moment = (&'static str, Vec<Event>);

/// Every state of a conversation, for the pictures.
pub(in crate::shell) fn moments() -> Vec<Moment> {
    let caption = |own, words: &str| Event::Caption {
        own,
        words: words.into(),
        complete: true,
    };
    let limits = |seconds, low| Event::Limits {
        seconds,
        micros: 400_000,
        low,
    };
    let loud = || Event::Listening([0.2, 0.5, 0.8, 0.6, 0.3]);
    vec![
        ("01-permission", vec![Event::Asking]),
        ("02-connecting", vec![Event::Connecting(false)]),
        (
            "03-listening",
            vec![limits(170, false), Event::Waiting, loud()],
        ),
        (
            "04-heard",
            vec![
                Event::Hearing,
                loud(),
                caption(true, "Add a task for tomorrow. Send the invoice to Maya."),
            ],
        ),
        (
            "04-long",
            vec![caption(
                true,
                "Look for a quiet place near the river where eight of us can have dinner on Friday, and then write a note with the three you like best.",
            )],
        ),
        ("05-thinking", vec![Event::Thinking]),
        (
            "06-speaking",
            vec![
                Event::Speaking,
                caption(
                    false,
                    "The task is on tomorrow’s list, and I put the note beside your search.",
                ),
                Event::Sounding([0.3, 0.6, 0.9, 0.5, 0.7]),
            ],
        ),
        (
            "07-interrupted",
            vec![Event::Interrupted, Event::Hearing, loud()],
        ),
        ("08-muted", vec![Event::Waiting, Event::Muted]),
        ("09-again", vec![Event::Connecting(true)]),
        ("10-low", vec![limits(55, true), Event::Waiting, loud()]),
        ("11-ending", vec![limits(20, true), loud()]),
        ("12-limit", vec![Event::Ended(Failure::Limit)]),
        ("13-lost", vec![Event::Ended(Failure::Network)]),
        ("14-unavailable", vec![Event::Ended(Failure::Service)]),
        (
            "15-refused",
            vec![Event::Ended(Failure::Device(Fault::MicrophoneDenied))],
        ),
        ("16-quiet", vec![Event::Ended(Failure::Quiet)]),
        (
            "17-not-started",
            vec![Event::Ended(Failure::Device(Fault::NotStarted))],
        ),
    ]
}

/// Tells the window what happened, as the session would.
pub(in crate::shell) fn happen(
    s: &mut Shell,
    events: Vec<Event>,
    w: &mut Window,
    cx: &mut Context<Shell>,
) {
    for event in events {
        s.live_event(event, w, cx)
    }
}

/// An action as the words the island says for it.
pub(in crate::shell) fn acting(s: &mut Shell, cx: &mut Context<Shell>) {
    let line = s.voice.live.as_ref().unwrap().line.clone();
    line.update(cx, |l, cx| {
        l.words = label(Action::Task).into();
        l.own = true;
        cx.notify()
    });
}

#[test]
fn what_was_said_is_kept_only_after_a_look() -> anyhow::Result<()> {
    bench::run(|b| {
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            s.live_event(
                Event::Caption {
                    own: true,
                    words: "Lisbon".into(),
                    complete: true,
                },
                w,
                cx,
            );
            for (action, body) in [
                (Action::Save, "note"),
                (Action::Save, "tasks\nReview notes\nPrepare a draft"),
                (
                    Action::Assign,
                    "Zephium\n2099-01-02 14:15\nReview shopping list",
                ),
            ] {
                assert!(matches!(
                    s.propose_voice(action, body, w, cx),
                    Status::Waiting
                ));
                assert!(s
                    .voice_review(zephium_ui::tokens::size::ask(), cx)
                    .is_some());
                s.drop_voice_proposal(cx);
            }
            assert!(matches!(
                s.propose_voice(Action::Assign, "me\n2020-01-02 18:00\nLate", w, cx),
                Status::Unavailable
            ));
        })
    })
}

#[test]
fn a_cut_off_answer_says_so_until_the_words_are_known() -> anyhow::Result<()> {
    bench::run(|b| {
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            let line = |s: &Shell, cx: &gpui::App| {
                let live = s.voice.live.as_ref().unwrap();
                live.line.read(cx).words.to_string()
            };
            for event in [
                Event::Speaking,
                Event::Interrupted,
                Event::Hearing,
                Event::Listening([0.5; 5]),
            ] {
                s.live_event(event, w, cx);
            }
            assert_eq!(line(s, cx), spoken::CUT);
            s.live_event(Event::Thinking, w, cx);
            s.live_event(Event::Listening([0.5; 5]), w, cx);
            assert_eq!(line(s, cx), "Listening");
            // The system's question comes in front of the window.
            s.live_event(Event::Asking, w, cx);
            s.voice_blur(cx);
            assert!(s.voice.live.is_some());
            s.voice.live.as_mut().unwrap().asks = Asks::No;
            s.voice_blur(cx);
            assert!(s.voice.live.is_none());
        })
    })
}

#[test]
fn a_forgotten_microphone_stops_but_not_beside_an_agent_at_work() -> anyhow::Result<()> {
    bench::run(|b| {
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            let tick = || Event::Limits {
                seconds: 900,
                micros: 900_000,
                low: false,
            };
            let long_ago = |s: &mut Shell| {
                s.voice.live.as_mut().unwrap().heard = Instant::now() - QUIET;
            };
            assert!(!s.live_open());
            s.live_event(Event::Waiting, w, cx);
            assert!(s.live_open());
            long_ago(s);
            s.live_event(Event::Sounding([0.5; 5]), w, cx);
            s.live_event(tick(), w, cx);
            assert!(s.voice.live.is_some());
            let scope = s.store.scope().0;
            Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).runs)
                .active
                .push(zephium_host::cards::runs::Key {
                    profile: scope.profile,
                    space: scope.space,
                    workspace: scope.workspace.unwrap(),
                    run: zephium_core::product::ResourceId::generate(),
                });
            long_ago(s);
            s.live_event(tick(), w, cx);
            assert!(s.voice.live.is_some());
            Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).runs)
                .active
                .clear();
            long_ago(s);
            s.live_event(tick(), w, cx);
            assert!(s.voice.live.is_none());
            assert!(matches!(
                s.capsule.voice,
                Some(Voice::Disconnected(
                    "It was quiet, so I stopped listening.",
                    "",
                    "Go on"
                ))
            ));
        })
    })
}

#[test]
fn a_card_is_moved_to_where_nothing_lies() -> anyhow::Result<()> {
    bench::run(|b| {
        for count in 1..=2 {
            b.update(|s, _, _| s.new_note(format!("Note {count}")))?;
            b.settle(|_| true, |s| s.cards().len() == count)?;
        }
        b.update(|s, w, cx| s.go_back(w, cx))?;
        let ids: Vec<_> = b.read(|s| s.cards().iter().map(|c| c.id).collect());
        let at = |s: &Shell, id| s.card(id).unwrap().bounds.rect();
        for (words, moved) in [
            ("Note 1\nright", ids[0]),
            ("Note 2\nNote 1", ids[1]),
            ("Note 1\ndown", ids[0]),
        ] {
            let before = b.read(|s| at(s, moved));
            b.update(|s, w, cx| {
                let turn = Turn::capture(s, None, cx);
                assert!(matches!(
                    s.act_live(Action::Arrange, words, turn, w, cx),
                    Status::Submitted
                ));
            })?;
            b.settle(|_| true, |s| at(s, moved).origin != before.origin)?;
            assert!(
                b.read(|s| !at(s, ids[0]).overlaps(at(s, ids[1]))),
                "{words}"
            );
        }
        b.update(|s, w, cx| {
            let turn = Turn::capture(s, None, cx);
            assert!(matches!(
                s.act_live(Action::Arrange, "Note 1\nNote 9", turn, w, cx),
                Status::Unavailable
            ));
        })
    })
}

#[test]
fn no_navigation_to_local_resources_or_calls_after_a_selection_change() -> anyhow::Result<()> {
    bench::run(|b| {
        for target in [
            "127.0.0.1",
            "localhost",
            "user@example.org",
            "file:///tmp/x",
            "example.org/confirm",
            "example.org?token=a",
        ] {
            b.update(|s, w, cx| {
                let turn = Turn::capture(s, None, cx);
                assert!(matches!(
                    s.act_live(Action::Open, target, turn, w, cx),
                    Status::Unavailable
                ));
            })?;
        }
        let turn = b.update(|s, _, cx| Turn::capture(s, None, cx))?;
        b.update(|s, _, _| s.new_note("Selection".into()))?;
        b.settle(
            |_| true,
            |s| {
                s.cards()
                    .iter()
                    .any(|c| matches!(c.kind, CardKind::Note(_)))
            },
        )?;
        b.update(|s, _, cx| {
            let card = s
                .cards()
                .iter()
                .find(|c| matches!(c.kind, CardKind::Note(_)))
                .unwrap()
                .id;
            s.select(card, cx);
            assert!(!turn.valid(s, cx));
        })
    })
}

#[test]
fn agreement_requires_the_same_question_and_exact_speech() -> anyhow::Result<()> {
    use flow::Consequence as C;
    bench::run(|b| {
        b.update(|s, _, cx| {
            let mut stop = flow::StopView {
                command: "Draft".into(),
                step: "the report".into(),
                target: Some("Alex".into()),
                kind: C::Send,
                site: "Office".into(),
                page: None,
                why: None,
                cost: None,
                always: None,
            };
            let yes = "Send the report to Alex";
            for bad in [
                "yes",
                "send it",
                "send the report to Riley",
                "do not send the report to Alex",
            ] {
                assert!(!work::agreement(&stop, bad));
            }
            assert!(work::agreement(&stop, yes));
            for kind in [C::Pay, C::Enter, C::LetRead, C::Irreversible] {
                stop.kind = kind;
                assert!(!work::agreement(
                    &stop,
                    &format!("{} the report to Alex", kind.allow())
                ));
            }
            stop.kind = C::Send;
            s.stop_before(Some(stop.clone()), cx);
            let mut snapshot = Turn::capture(s, None, cx).view;
            assert!(matches!(
                s.answer_live(&snapshot, yes, cx),
                Status::Unavailable
            ));
            snapshot.heard = yes.into();
            s.stop_before(Some(stop), cx);
            assert!(matches!(
                s.answer_live(&snapshot, yes, cx),
                Status::Unavailable
            ));
        })
    })
}

#[test]
fn references_are_local_to_the_visible_turn() -> anyhow::Result<()> {
    bench::run(|b| {
        for count in 1..=2 {
            b.update(|s, _, _| s.new_note(format!("Reference {count}")))?;
            b.settle(
                |_| true,
                |s| {
                    s.cards()
                        .iter()
                        .filter(|c| matches!(c.kind, CardKind::Note(_)))
                        .count()
                        == count
                },
            )?;
        }
        b.update(|s, w, cx| {
            let cards: Vec<_> = s
                .cards()
                .iter()
                .filter(|c| matches!(c.kind, CardKind::Note(_)))
                .collect();
            let point = cards[1].bounds.rect().center();
            let right = cards[1].id;
            let left = cards[0].id;
            s.select(left, cx);
            let t = Turn::capture(s, Some(point), cx);
            assert_eq!(t.view.get(s, "this", &t.selected), Some(right));
            assert_eq!(t.view.get(s, "@0", &t.selected), None);
            assert!(t.view.describe(s, &t.selected).contains("\"pointed\":1"));
            assert!(matches!(
                s.act_live(Action::Close, "this", t, w, cx),
                Status::Unavailable
            ));
            let t = Turn::capture(s, Some(point), cx);
            assert!(matches!(
                s.act_live(Action::Find, "this", t, w, cx),
                Status::Submitted
            ));
            assert_eq!(s.canvas_selection(cx), vec![right]);
            // The second thing of one request keeps the numbers of the first,
            // and nothing that leaves the canvas may follow.
            let cards = Turn::capture(s, None, cx).view.cards;
            s.select(left, cx);
            for (action, words, fine) in [
                (Action::Close, "@1", false),
                (Action::Save, "note", false),
                (Action::Agent, "Look into it", false),
                (Action::Find, "@2", true),
            ] {
                let turn = Turn::further(s, cards.clone(), cx);
                let status = s.act_live(action, words, turn, w, cx);
                assert_eq!(matches!(status, Status::Submitted), fine);
            }
            assert_eq!(s.canvas_selection(cx), vec![cards[1].0]);
        })
    })
}

#[test]
fn the_numbers_words_begin_with_are_told_from_the_words() {
    use points::named;
    assert_eq!(named("#1 what is this"), (vec!["#1"], "what is this"));
    assert_eq!(
        named("#1 @2\nWhich is older?"),
        (vec!["#1", "@2"], "Which is older?")
    );
    assert_eq!(named("#rust and @ada"), (vec![], "#rust and @ada"));
    assert_eq!(named("#3"), (vec!["#3"], ""));
}

/// The service hears that something is pointed at, and never what it says.
#[test]
fn a_piece_they_point_at_is_a_number_until_they_ask_about_it() -> anyhow::Result<()> {
    use zephium_host::contract::{PagePointed, PagePointedKind};
    let piece = |label: &str, selector: &str| PagePointed {
        label: label.into(),
        text: format!("{label} of 4310"),
        selector: Some(selector.into()),
        rect: [0; 4],
        view: [0; 2],
        kind: PagePointedKind::Text,
        protected: false,
    };
    bench::run(|b| {
        let (page, _) = crate::shell::tests::pages(b)?;
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            s.open(page, w, cx);
            s.live_event(Event::Hearing, w, cx);
            let found = |s: &Shell| s.voice.live.as_ref().unwrap().points.things.len();
            // A hand that only passes means nothing.
            s.hand_on_page(Some(page), Some(piece("Balance", "#a")), true, cx);
            s.hand_on_page(Some(page), Some(piece("Passing", "#b")), false, cx);
            s.hand_on_page(Some(page), Some(piece("Banner", "#c")), false, cx);
            assert_eq!(found(s), 1);
            s.hand_on_page(Some(page), Some(piece("Banner", "#c")), false, cx);
            assert_eq!(found(s), 2);
            let secret = PagePointed {
                protected: true,
                ..piece("Password", "#d")
            };
            s.hand_on_page(Some(page), Some(secret.clone()), false, cx);
            s.hand_on_page(Some(page), Some(secret), false, cx);
            assert_eq!(found(s), 2);

            let turn = Turn::capture(s, None, cx);
            let told = turn.view.describe(s, &turn.selected);
            assert!(told.contains("\"#2\"") && !told.contains("4310") && !told.contains("Banner"));

            let one = s.meant(Some(page), &["#2"]).and_then(|m| m.picked);
            assert_eq!(one.map(|p| p.selector).as_deref(), Some("#c"));
            let both = s.meant(Some(page), &["#1", "#2"]).and_then(|m| m.quote);
            assert_eq!(
                both.as_deref(),
                Some("1. Balance of 4310\n\n2. Banner of 4310")
            );
            assert!(s.meant(Some(page), &["#3"]).is_none());
            assert!(s.meant(None, &["#1"]).is_none());

            assert!(matches!(
                s.hide_spoken("back", Some(page), cx),
                Status::Unavailable
            ));
            assert!(matches!(s.hide_spoken("#2", None, cx), Status::Unavailable));
            assert!(matches!(
                s.hide_spoken("#2", Some(page), cx),
                Status::Submitted
            ));
            assert_eq!(found(s), 0);
        })?;
        let worn = |s: &Shell| {
            let view = s.everyday.view.as_ref()?;
            let url = s.store.address(page)?;
            Some(
                view.looks
                    .value
                    .of(url)?
                    .looks
                    .iter()
                    .map(|l| l.name.clone())
                    .collect::<Vec<_>>(),
            )
        };
        b.settle(
            |_| true,
            |s| worn(s).is_some_and(|all| all == ["Without Banner"]),
        )?;
        b.update(|s, _, cx| {
            assert!(matches!(
                s.hide_spoken("back", Some(page), cx),
                Status::Submitted
            ));
        })?;
        b.settle(|_| true, |s| worn(s).is_none_or(|all| all.is_empty()))
    })
}

/// What was put into the talk: their words, and what came of them.
fn kept(s: &Shell) -> Vec<(&str, &str)> {
    let kept = s.voice.kept.iter();
    kept.map(|said| (&*said.words, &*said.told)).collect()
}

fn caption(own: bool, words: &str, complete: bool) -> Event {
    Event::Caption {
        own,
        words: words.into(),
        complete,
    }
}

#[test]
fn what_was_said_stands_in_the_talk_once_the_voice_is_gone() -> anyhow::Result<()> {
    bench::run(|b| {
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            let first = vec![
                Event::Hearing,
                Event::Thinking,
                // It is written down only while the answer is read out.
                Event::Speaking,
                caption(false, "In the evening it is", false),
                caption(true, "When is the light best in Lisbon?", true),
                caption(false, "In the evening it is softest, near eight.", true),
                // A door, and then it goes on.
                Event::Hearing,
                Event::Speaking,
                Event::Waiting,
            ];
            happen(s, first, w, cx);
            assert!(kept(s).is_empty());
            // What comes next makes room for it.
            let next = vec![
                Event::Hearing,
                caption(true, "And in the morning?", true),
                Event::Speaking,
                caption(false, "Clear, but it is", false),
            ];
            happen(s, next, w, cx);
            assert_eq!(kept(s).len(), 1);
            // They close it in the middle of the answer.
            s.cancel_voice(cx);
            let first = (
                "When is the light best in Lisbon?",
                "In the evening it is softest, near eight.",
            );
            assert_eq!(
                kept(s),
                [first, ("And in the morning?", "Clear, but it is")]
            );
            let here = s.store.scope().0;
            assert!(s.voice.kept.iter().all(|k| k.scope == here && !k.private));
        })
    })
}

#[test]
fn what_ends_by_itself_is_kept_and_a_question_stands_only_once() -> anyhow::Result<()> {
    bench::run(|b| {
        let _events = unanswered(b)?;
        b.update(|s, w, cx| {
            // An agent has this one, so it stands there already.
            happen(
                s,
                vec![Event::Hearing, caption(true, "Compare the two", true)],
                w,
                cx,
            );
            s.said_done(Action::Agent, Status::Submitted);
            happen(s, vec![caption(false, "I am looking.", true)], w, cx);
            // Nobody keeps this.
            let secret = "My key is sk-proj-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH";
            happen(s, vec![Event::Hearing, caption(true, secret, true)], w, cx);
            happen(s, vec![caption(false, "Better not.", true)], w, cx);
            // It did something, and said nothing to it.
            let task = vec![Event::Hearing, caption(true, "Add milk to my list", true)];
            happen(s, task, w, cx);
            s.said_done(Action::Task, Status::Submitted);
            // The line is gone before anything is answered.
            let lost = vec![
                Event::Hearing,
                caption(true, "And what does", false),
                Event::Ended(Failure::Network),
            ];
            happen(s, lost, w, cx);
            let milk = ("Add milk to my list", "Added to your tasks.");
            assert_eq!(kept(s), [milk, ("And what does", "")]);
        })
    })
}

#[test]
fn asking_aloud_over_a_page_is_answered_beside_it() -> anyhow::Result<()> {
    bench::run(|b| {
        let (page, _) = crate::shell::tests::pages(b)?;
        b.update(|s, w, cx| s.open(page, w, cx))?;
        b.settle(|_| true, |s| s.open_page_id() == Some(page))?;
        b.update(|s, w, cx| {
            let turn = Turn::capture(s, None, cx);
            let status = s.act_live(Action::Agent, "Fill in this form", turn, w, cx);
            assert!(matches!(status, Status::Submitted));
            assert_eq!(s.open_page_id(), Some(page), "the page was left");
            assert!(s.aside_out() && s.front.talk.is_some());
            assert_eq!(s.connected.agent.page, Some(page));
        })
    })
}

#[test]
fn closing_by_voice_takes_what_is_in_front_and_pages_on_the_canvas() -> anyhow::Result<()> {
    bench::run(|b| {
        let (first, second) = crate::shell::tests::pages(b)?;
        b.update(|s, w, cx| s.go_back(w, cx))?;
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        let close = |b: &mut bench::Bench, words: &str| {
            b.update(|s, w, cx| {
                let turn = Turn::capture(s, None, cx);
                let status = s.act_live(Action::Close, words, turn, w, cx);
                matches!(status, Status::Submitted)
            })
        };
        // A list in front is what they look at.
        b.update(|s, _, cx| s.show_panel(Some(places::Panel::History), cx))?;
        assert!(!close(b, "@1")?);
        assert!(close(b, "history")?);
        assert!(b.read(|s| s.places.open.is_none()));
        // A page they name closes where it lies, in front or not.
        b.settle(|_| true, |s| s.place == Place::Canvas)?;
        b.update(|s, _, cx| s.canvas.update(cx, |c, _| c.selection = Default::default()))?;
        assert!(close(b, "@2")?);
        b.settle(|_| true, |s| s.cards().iter().all(|c| c.id != second))?;
        // The one thing in sight is "this", also with nothing chosen.
        b.update(|s, _, cx| s.bring_into_view(first, cx))?;
        b.update(|s, _, cx| s.canvas.update(cx, |c, _| c.selection = Default::default()))?;
        b.settle(|_| true, |s| s.visible.contains(&first))?;
        assert!(close(b, "this")?);
        b.settle(|_| true, |s| s.cards().is_empty())
    })
}
