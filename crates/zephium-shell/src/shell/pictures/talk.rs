//! The place where one speaks with one's agent: beside the canvas and beside
//! a page, before anything was said, while it writes and afterwards.

use std::rc::Rc;
use std::sync::Arc;

use super::window::{fill, tell};
use super::*;
use crate::shell::answer::{AnswerView, Block, Now, Part, RunView, Source};
use crate::shell::conversation::dialogue::{Came, Did};
use crate::shell::Chrome;
use zephium_host::cards::outside::Reading;
use zephium_host::cards::runs::{Asks, Section, Span};
use zephium_host::page_tools::{About, PageKind};
use zephium_ui::sign::Sign;

const LONG: &str = "The deposit comes back in full if you leave before 12 January. After that the \
landlord keeps one month, and he has to say so in writing within two weeks.\n\nThree things in \
this contract are not usual:\n\n1. The rent rises with the index each March, without a letter.\n\
2. Small repairs up to €120 are yours, but not more than €350 in a year.\n3. You may sublet one \
room, and only have to tell him.\n\nThe notice itself can be short:\n\n```text\nI give notice for \
the flat at Lange Gasse 12\nas of 31 March. Please confirm.\n```\n\n| Leave by | You get back |\n\
|---|---|\n| 12 January | €2,400 |\n| 31 March | €1,600 |\n\nI would send it by registered post \
this week. That way the date is beyond doubt.";

const LEAVES: (&str, &str) = (
    "Leave before 12 January, it saves you €800",
    "After that day the landlord keeps one month’s rent, whatever the reason. Staying until March \
     brings you nothing the contract would pay for.\n\n- Give notice in writing this week.\n- Ask \
     for the date of the handover at the same time.",
);

const GLASSES: &str = "Then the Bose. Its cushions are softer at the temples, and two people who \
tested both with glasses kept it on for the whole flight.";

fn view(words: &str, page: Option<CardId>) -> Rc<AnswerView> {
    let mut reading = Reading::default();
    let parts = reading.read(words, true).to_vec();
    let blocks = parts.iter().enumerate().map(|(i, part)| Block {
        id: i as u16,
        part: Part::Written((**part).clone()),
    });
    Rc::new(AnswerView {
        card: CardId::generate(),
        asked: "".into(),
        blocks: blocks.collect(),
        sources: vec![Source {
            card: page,
            site: "1".into(),
            icon: None,
            title: "The deposit is returned in full".into(),
            url: Some("https://example.com/contract".into()),
            live: false,
            entered: false,
            picture: None,
        }],
        next: None,
        said: None,
        stands: None,
        road: None,
    })
}

/// The same as the agent composes it: what it comes to, and why.
fn composed(head: &str, words: &str, page: CardId) -> Rc<AnswerView> {
    use zephium_host::cards::runs;
    let mut view = Rc::unwrap_or_clone(view(words, Some(page)));
    for block in &mut view.blocks {
        block.id += 1;
    }
    let text = head.to_owned();
    let head = Part::Written(Section::Title { text });
    view.blocks.insert(0, Block { id: 0, part: head });
    let written = |b: &Block| {
        let Part::Written(section) = b.part.clone() else {
            return None;
        };
        let part = runs::Part::Written { section };
        Some(runs::Block { id: b.id, part })
    };
    let blocks: Vec<_> = view.blocks.iter().filter_map(written).collect();
    view.stands = answer::stands_as(runs::Layout::of(&blocks, &[], ""));
    Rc::new(view)
}

fn plain(words: &str) -> Option<Section> {
    Some(Section::Text {
        words: vec![Span::Plain(words.to_owned())],
    })
}

fn read(names: &[&str]) -> Vec<Did> {
    let page = |name: &&str| Did {
        sign: Sign::Page,
        words: name.to_string().into(),
        url: Some("https://example.com".into()),
    };
    names.iter().map(page).collect()
}

fn talks(s: &mut Shell, live: Option<&str>, page: Option<CardId>, cx: &mut Context<Shell>) {
    let turns = [
        (
            1_u128,
            "Which of these three headphones is the best for long flights?",
            Came {
                read: "Read 6 pages".into(),
                did: read(&["Sony WH-1000XM6 review", "Quiet on a plane, measured"]),
                lies: Some("On the canvas".into()),
                ..Came::default()
            },
        ),
        (
            2,
            "And if I wear glasses?",
            Came {
                aside: true,
                read: "Read 2 pages".into(),
                did: read(&["With glasses, after four hours"]),
                view: Some(view(GLASSES, None)),
                short: plain(GLASSES),
                ..Came::default()
            },
        ),
    ];
    s.dialogue.update(cx, |d, cx| {
        for (run, asked, came) in turns {
            d.pretend(run.into(), asked.into(), (None, None), came);
        }
        if let Some(page) = page {
            let came = Came {
                aside: true,
                read: "Read 1 page".into(),
                view: Some(view(LONG, Some(page))),
                ..Came::default()
            };
            let about = Some("Rental contract, Lange Gasse 12".into());
            let asked = "What do I get back if I leave in March?".into();
            d.pretend(3_u128.into(), asked, (Some(page), about), came);
        }
        if let Some(words) = live {
            d.pretend(
                4_u128.into(),
                "Where is the Bose cheapest today, with delivery before Friday?".into(),
                (page, None),
                Came {
                    aside: true,
                    live: true,
                    now: "Reading 3 pages".into(),
                    did: read(&["Bose QuietComfort, prices"]),
                    streaming: words.into(),
                    ..Came::default()
                },
            );
        }
        cx.notify();
    });
}

/// A greeting, and a question it cannot begin without an answer to.
fn waits(s: &mut Shell, cx: &mut Context<Shell>) {
    let hello = "Hello. What are we doing today?";
    let turns = [
        (
            6_u128,
            "hello",
            Came {
                aside: true,
                view: Some(view(hello, None)),
                short: plain(hello),
                ..Came::default()
            },
        ),
        (
            7,
            "plan a weekend for me and my wife",
            Came {
                aside: true,
                asks: Some(Asks {
                    question: "Where should it go?".into(),
                    answers: ["A city by train", "Mountains", "The sea", "Stay at home"]
                        .map(Into::into)
                        .to_vec(),
                    said: None,
                }),
                ..Came::default()
            },
        ),
    ];
    s.dialogue.update(cx, |d, cx| {
        d.bring(None, cx);
        for (run, asked, came) in turns {
            d.pretend(run.into(), asked.into(), (None, None), came);
        }
        d.bring(Some(1_u128.into()), cx);
    });
}

fn works(s: &mut Shell, w: &mut Window, cx: &mut Context<Shell>) {
    s.connected.agent.live = true;
    let view = RunView {
        id: 0,
        asked: "Where is the Bose cheapest today?".into(),
        now: Now::Working("Reading 3 pages".into()),
        pages: vec![],
    };
    s.set_run(Some(view), w, cx);
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    let pages: Vec<CardId> = shots.bench.read(|s| {
        let page = |c: &&Arc<crate::model::Card>| matches!(c.kind, CardKind::Page(_));
        s.cards().iter().filter(page).map(|c| c.id).collect()
    });
    let page = *pages.first().ok_or_else(|| anyhow::anyhow!("no page"))?;
    tell(shots, |s, w, cx| s.toggle_talk(w, cx))?;
    shots.take("01-empty")?;
    let two: Vec<_> = pages.iter().take(2).map(|id| canvas_id(*id)).collect();
    tell(shots, |s, _, cx| {
        s.canvas.update(cx, |c, cx| {
            c.selection.ids = two.into_iter().collect();
            cx.notify();
        })
    })?;
    shots.take("02-chosen")?;
    tell(shots, |s, _, cx| talks(s, None, None, cx))?;
    shots.take("03-said")?;
    tell(shots, |s, w, cx| {
        s.canvas.update(cx, |c, _| c.selection = Default::default());
        works(s, w, cx);
        talks(s, Some(""), None, cx);
    })?;
    shots.take("04-works")?;
    tell(shots, |s, _, cx| {
        talks(
            s,
            Some("I found it at three shops. Two of them would deliver on Thursday."),
            None,
            cx,
        )
    })?;
    shots.film("05-writes", 12)?;
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, cx| d.open_all(cx));
        s.stop_before(
            Some(crate::shell::flow::StopView {
                command: "".into(),
                step: "Order the Bose at Otto for €279?".into(),
                site: "otto.de".into(),
                page: Some("Your order".into()),
                why: Some("It is there on Thursday".into()),
                target: None,
                kind: crate::shell::flow::Consequence::Pay,
                cost: None,
                always: None,
            }),
            cx,
        );
    })?;
    shots.take("05b-asks")?;
    tell(shots, |s, _, cx| s.stop_before(None, cx))?;
    tell(shots, |s, _, cx| waits(s, cx))?;
    shots.take("05c-waits")?;
    tell(shots, |s, w, cx| s.open_models(true, w, cx))?;
    shots.take("06-models")?;
    tell(shots, |s, w, cx| {
        s.close_models(w, cx);
        s.connected.agent.live = false;
        s.set_run(None, w, cx);
    })?;
    tell(shots, |s, w, cx| s.open_card(page, w, cx))?;
    shots.rest()?;
    tell(shots, |s, _, _| {
        let tools = Arc::make_mut(&mut s.front.tools);
        tools.presented = true;
        tools.epoch = 1;
        tools.about = Some(About {
            readable: true,
            kind: Some(PageKind::Product),
            ..About::default()
        });
    })?;
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, cx| d.bring(None, cx))
    })?;
    shots.take("07-page")?;
    tell(shots, |s, _, cx| {
        s.dialogue
            .update(cx, |d, cx| d.bring(Some(1_u128.into()), cx))
    })?;
    tell(shots, |s, _, cx| talks(s, None, Some(page), cx))?;
    shots.take("08-page-said")?;
    // One it composed comes word by word as well.
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, cx| {
            let mut ask = |live, view| {
                let came = Came {
                    aside: true,
                    live,
                    now: "Writing the answer".into(),
                    read: "Read 1 page".into(),
                    view,
                    ..Came::default()
                };
                let asked = "Is it worth staying until March?".into();
                d.pretend(5_u128.into(), asked, (Some(page), None), came);
            };
            ask(true, None);
            let (head, words) = LEAVES;
            ask(false, Some(composed(head, words, page)));
            cx.notify();
        })
    })?;
    shots.film("08a-told", 12)?;
    shots.rest()?;
    shots.take("08a-told-all")?;
    // The words never got through.
    tell(shots, |s, w, cx| {
        let asked = "What do people who own it say after a year?";
        s.connected.agent.key = None;
        s.connected.agent.words = asked.into();
        let lost = answer::RunView {
            id: 40,
            asked: asked.into(),
            now: answer::Now::Failed {
                what: "Can’t reach the answer service. Check your connection.".into(),
                remedies: vec![answer::Remedy::TryAgain],
            },
            pages: vec![],
        };
        s.dialogue.update(cx, |d, _| d.go_on());
        s.set_run(Some(lost), w, cx);
    })?;
    shots.take("08b-lost")?;
    tell(shots, |s, w, cx| s.set_run(None, w, cx))?;
    tell(shots, |s, _, _| s.chrome = Chrome::Windows)?;
    shots.take("09-windows")
}

/// Three at once: one on the canvas, two in the chat, then with the chat
/// closed, and what the bar opens into.
#[cfg(debug_assertions)]
pub(super) fn beside(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    let asked = [
        ("Plan a weekend in Kraków in January", false),
        ("Which train from Warsaw is direct?", true),
        ("How long is the Nile?", true),
    ];
    let mut runs = vec![];
    for (words, aside) in asked {
        let made = shots.bench.read(|s| s.store.link.made_up_run());
        let (key, _) = made.ok_or_else(|| anyhow::anyhow!("no run"))?;
        runs.push((key, words, aside));
    }
    let known = runs.clone();
    shots.bench.settle(
        |_| true,
        move |s| {
            let entries = &s.store.state.runs.entries;
            known.iter().all(|(key, ..)| entries.contains_key(&key.run))
        },
    )?;
    let trip = runs[0].0;
    tell(shots, move |s, w, cx| {
        let state = Arc::make_mut(&mut s.store.state);
        let rows = &mut Arc::make_mut(&mut state.runs).entries;
        for (key, words, aside) in &runs {
            if let Some(row) = rows.get_mut(&key.run).map(Arc::make_mut) {
                (row.words, row.aside) = ((*words).to_owned(), *aside);
            }
        }
        s.connected.agent.key = Some(trip);
        s.connected.agent.live = true;
        s.toggle_talk(w, cx);
        s.dialogue.update(cx, |d, cx| {
            for (key, words, _) in runs.iter().filter(|run| run.2) {
                let came = Came {
                    aside: true,
                    live: true,
                    now: "Reading 3 pages".into(),
                    did: read(&["Direct trains, by day"]),
                    ..Came::default()
                };
                d.pretend(key.run, (*words).into(), (None, None), came);
            }
            cx.notify();
        });
    })?;
    shots.take("01-chat")?;
    tell(shots, |s, w, cx| s.toggle_talk(w, cx))?;
    shots.take("02-bar")?;
    tell(shots, |s, _, cx| s.open_run(true, cx))?;
    shots.take("03-bar-open")
}
