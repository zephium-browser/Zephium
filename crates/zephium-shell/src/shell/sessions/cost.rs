//! What words that arrive cost, for people to look at:
//! `cargo test -p zephium-shell --lib what_words_cost -- --ignored --nocapture`

use super::*;
use crate::shell::bench::run_on;
use crate::shell::conversation::dialogue::Came;
use protocol::{Item, ItemBody, ItemId, ItemStatus, Provider, SessionEvent, State, TurnId};
use zephium_host::cards::runs;

/// Half a frame of the screen.
const HALF: Duration = Duration::from_secs(1).checked_div(120).unwrap();

const SAID: &str = "The page holds seats for **ten minutes** while somebody fills in the form. If a chair is taken in the meantime, the form stays as it is and only that chair is asked for again, as `holdSeats` says.\n\n- two people who press *Book* in the same second\n- a form that is left open over night\n- going back from `/booked`\n\n```ts\nconst held = await holdSeats(seats, HOLD);\nif (held.taken) return setTaken(held.taken);\n```\n\n| Entry | Saved |\n|---|---|\n| One | today |\n| Two | on Friday |\n\n";

fn item(n: u64, turn: usize, status: ItemStatus, body: ItemBody) -> SessionEvent {
    SessionEvent::Item(Item {
        id: ItemId(n.to_string()),
        turn: TurnId(turn.to_string()),
        seq: n,
        rev: 0,
        status,
        body,
        parent: None,
    })
}

fn talks(card: CardId, turns: usize) -> Work {
    let mut work = Work::new(card, &Provider::Claude, "Booking page", "site");
    let mut n = 0;
    let mut tell = |turn, body| {
        n += 1;
        work.take(&item(n, turn, ItemStatus::Done, body));
    };
    for turn in 0..turns {
        let text = format!("What about the {turn}th thing?");
        let (attachments, handoff) = (vec![], None);
        tell(
            turn,
            ItemBody::User {
                text,
                attachments,
                handoff,
            },
        );
        tell(
            turn,
            ItemBody::Agent {
                markdown: SAID.into(),
            },
        );
        for query in ["seats", "hold"] {
            tell(
                turn,
                ItemBody::Search {
                    query: query.into(),
                },
            );
        }
    }
    work
}

/// Draws while `lumps` of words come in, and says what a frame took.
fn frames(
    b: &mut crate::shell::bench::Bench,
    name: &str,
    cards: &[CardId],
    turn: usize,
) -> anyhow::Result<()> {
    let long = SAID.repeat(16);
    let lumps: Vec<char> = long.chars().collect();
    b.update(|s, _, cx| {
        s.session_layer.update(cx, |l, cx| {
            for card in cards {
                let begins = ItemBody::Agent {
                    markdown: String::new(),
                };
                let begins = item(900_000, turn, ItemStatus::Running, begins);
                let turn = TurnId(turn.to_string());
                l.change(
                    *card,
                    |w| {
                        w.take(&SessionEvent::State(State::Working { turn }));
                        w.take(&begins);
                    },
                    cx,
                );
            }
        })
    })?;
    let mut took = vec![];
    for (n, lump) in lumps.chunks(24).enumerate() {
        let append: String = lump.iter().collect();
        let delta = SessionEvent::Delta {
            item: ItemId("900000".into()),
            append,
        };
        let began = Instant::now();
        b.update(|s, _, cx| {
            s.session_layer.update(cx, |l, cx| {
                for card in cards {
                    l.change(*card, |w| w.take(&delta), cx);
                }
            })
        })?;
        for _ in 0..2 {
            b.cx.update_window(b.window, |_, w, cx| {
                w.simulate_next_frame(cx);
                w.draw(cx).clear(cx);
            })?;
            b.cx.advance_clock(HALF);
        }
        if n > 4 {
            took.push(began.elapsed() / 2);
        }
    }
    tell(name, took);
    Ok(())
}

fn tell(name: &str, took: Vec<Duration>) {
    let last = &took[took.len() * 3 / 4..];
    let mean = |t: &[Duration]| t.iter().sum::<Duration>() / t.len() as u32;
    let mut sorted = took.clone();
    sorted.sort();
    println!(
        "{name}: {:?} a frame, {:?} in the last quarter, {:?} for the slowest of a hundred",
        mean(&took),
        mean(last),
        sorted[sorted.len() * 99 / 100]
    );
}

/// The same with one's own agent, beside everything that was said before.
#[test]
#[ignore = "measures, for people to look at"]
fn what_the_lead_costs() -> anyhow::Result<()> {
    let stage = crate::shell::bench::Stage {
        wide: 1440.,
        high: 900.,
        ..Default::default()
    };
    for turns in [1_u128, 40, 300] {
        run_on(stage, |b| {
            let live = |words: &str| Came {
                live: true,
                streaming: words.to_owned().into(),
                ..Came::default()
            };
            b.update(|s, w, cx| {
                s.toggle_talk(w, cx);
                s.dialogue.update(cx, |d, cx| {
                    for n in 0..turns {
                        let came = Came {
                            short: Some(runs::Section::Text {
                                words: vec![runs::Span::Plain(SAID[..240].to_owned())],
                            }),
                            read: "Read 3 pages".into(),
                            ..Came::default()
                        };
                        let asked = format!("What about the {n}th thing?").into();
                        d.pretend(n.into(), asked, (None, None), came);
                    }
                    cx.notify();
                })
            })?;
            let long: Vec<char> = SAID.repeat(16).chars().collect();
            let mut said = String::new();
            let mut took = vec![];
            for (n, lump) in long.chunks(24).enumerate() {
                said.extend(lump);
                let came = live(&said);
                let began = Instant::now();
                b.update(|s, _, cx| {
                    s.dialogue.update(cx, |d, cx| {
                        d.pretend(turns.into(), "And now?".into(), (None, None), came);
                        cx.notify();
                    })
                })?;
                for _ in 0..2 {
                    b.cx.update_window(b.window, |_, w, cx| {
                        w.simulate_next_frame(cx);
                        w.draw(cx).clear(cx);
                    })?;
                    b.cx.advance_clock(HALF);
                }
                if n > 4 {
                    took.push(began.elapsed() / 2);
                }
            }
            tell(&format!("the lead after {turns} turns"), took);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "measures, for people to look at"]
fn what_words_cost() -> anyhow::Result<()> {
    let stage = crate::shell::bench::Stage {
        wide: 1440.,
        high: 900.,
        ..Default::default()
    };
    for turns in [1, 40, 300] {
        run_on(stage, |b| {
            let card = CardId::generate();
            b.update(|s, w, cx| {
                s.session_layer
                    .update(cx, |l, cx| l.add(talks(card, turns), cx));
                s.open_whole(card, None, w, cx);
            })?;
            let name = format!("one long answer after {turns} turns");
            frames(b, &name, &[card], turns)
        })?;
    }
    run_on(stage, |b| {
        let cards: Vec<_> = (0..3).map(|_| CardId::generate()).collect();
        b.update(|s, _, cx| {
            s.session_layer.update(cx, |l, cx| {
                let mut places = vec![];
                for (n, card) in cards.iter().enumerate() {
                    l.add(talks(*card, 1), cx);
                    places.push((
                        *card,
                        super::section::room_at(Point::new(0., n as f32 * 720.)),
                    ));
                }
                l.place(&places, Default::default(), cx);
            });
            let camera = Camera::new(Point::new(320., 1050.), 0.45);
            s.canvas
                .update(cx, |c, cx| c.frame_view(camera, Duration::ZERO, cx));
        })?;
        frames(b, "three at once on the canvas", &cards, 1)
    })
}
