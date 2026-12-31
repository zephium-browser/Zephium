//! The conversation in the form it has from the first word on: what is said
//! last at the top, large, and what was said before getting shorter.
//!
//! `ZEPHIUM_THINGS` names a directory with what the things look like
//! (`p/t-sony.png` and so on) and the marks of the sites (`i/sony.png`).
//! `told` says the answers of `ZEPHIUM_ANSWERS` one after the other.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, SharedString};
use zephium_host::cards::outside::Reading;
use zephium_host::cards::runs::own::{self, Do, Is, Receipt};
use zephium_host::cards::runs::{self, Asks};
use zephium_ui::sign::Sign;

use super::window::{fill, tell};
use super::*;
use crate::media;
use crate::shell::answer::{self, AnswerView, Block, Part, Source};
use crate::shell::conversation::dialogue::{Came, Did, Read};

const THREE: [(&str, &str); 3] = [
    ("sony", "https://www.sony.de/headphones/wh-1000xm6"),
    ("bose", "https://www.bose.de/p/quietcomfort-ultra"),
    ("air", "https://www.apple.com/shop/airpods-max-2"),
];
const TESTS: [(&str, &str); 2] = [
    (
        "rtings",
        "https://www.rtings.com/headphones/sony-wh-1000xm6",
    ),
    (
        "soundguys",
        "https://www.soundguys.com/bose-quietcomfort-ultra",
    ),
];

/// The three with what is known of them, after the words.
const TABLE: &str = " table";

pub(super) const FLIGHTS: &str =
    "# The Sony\n\nIt takes out the most engine noise, and costs €100 less than \
the Bose. The AirPods weigh half as much again. [4]";
const GLASSES: &str = "Then the Bose. With glasses, the Sony’s soft pads lose their seal and the \
engine comes in. The Bose keeps it, for €100 more. [4][5]";
const CHARGE: &str = "30 hours. With noise cancelling on. Tokyo and back. [2]";
const NILE: &str =
    "6,650 km. By Britannica. Wikipedia says 7,088, counting from another spring. [6]";
const RENT: &str =
    "Until 12 January you get all of it back, €2,400. After that the landlord keeps \
one month, and he has to say so in writing within two weeks.\n\n1. The rent rises with the index \
each March, without a letter.\n2. Small repairs up to €120 are yours, but not more than €350 in \
a year.\n\n| Leave by | You get back |\n|---|---|\n| 12 January | €2,400 |\n| 31 March | €1,600 |";

fn dir(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_default())
}

/// Its words with the marks of the pages they rest on, as the product reads
/// them.
fn marked(part: serde_json::Value) -> serde_json::Value {
    use serde_json::{json, Value};
    match part {
        Value::Array(all) => {
            let mut out = vec![];
            for one in all {
                let Some(words) = one.get("plain").and_then(Value::as_str) else {
                    out.push(marked(one));
                    continue;
                };
                for (n, bit) in words.split('[').enumerate() {
                    let cite = bit.split_once(']').filter(|_| n > 0);
                    let cite = cite.and_then(|(at, rest)| Some((at.parse::<u16>().ok()?, rest)));
                    let rest = match cite {
                        Some((at, rest)) => {
                            out.push(json!({ "cite": at }));
                            rest
                        }
                        None => bit,
                    };
                    if !rest.trim().is_empty() {
                        out.push(json!({ "plain": rest }));
                    }
                }
            }
            Value::Array(out)
        }
        Value::Object(all) => all.into_iter().map(|(k, v)| (k, marked(v))).collect(),
        other => other,
    }
}

fn view(words: &str) -> Rc<AnswerView> {
    let (title, words) = match words.strip_prefix("# ") {
        Some(rest) => rest.split_once("\n\n").unwrap_or((rest, "")),
        None => ("", words),
    };
    let mut reading = Reading::default();
    let mut parts: Vec<serde_json::Value> = vec![];
    if !title.is_empty() {
        parts.push(serde_json::json!({ "is": "title", "text": title }));
    }
    let (words, table) = match words.strip_suffix(TABLE) {
        Some(words) => (words, true),
        None => (words, false),
    };
    let read = reading.read(words, true);
    parts.extend(
        read.iter()
            .filter_map(|part| serde_json::to_value(&**part).ok()),
    );
    if table {
        let row = |n: u8, name: &str, price: &str, weight: &str| {
            let cell = |words: &str| serde_json::json!([{ "plain": words }]);
            serde_json::json!({ "cells": [cell(name), cell(price), cell(weight)],
                "source": n, "picked": n == 1 })
        };
        parts.push(
            serde_json::json!({ "is": "grid", "columns": ["Headphones", "Price", "Weight"],
            "rows": [row(1, "Sony WH-1000XM6 [1]", "€350 [1]", "254 g [1]"),
                row(2, "Bose QuietComfort Ultra [2]", "€450 [2]", "250 g [2]"),
                row(3, "AirPods Max 2 [3]", "€579 [3]", "386 g [3]")] }),
        );
    }
    let parts: Vec<runs::Section> = (parts.into_iter())
        .map(|part| serde_json::from_value(marked(part)).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    let pages = THREE.iter().chain(&TESTS).copied();
    let pages = pages.chain([("britannica", "https://www.britannica.com/place/Nile-River")]);
    let pages: Vec<_> = pages.collect();
    let told: Vec<runs::Block> = (parts.into_iter().enumerate())
        .map(|(n, section)| runs::Block {
            id: n as u16,
            part: runs::Part::Written { section },
        })
        .collect();
    let read = pages.iter().filter_map(|(name, url)| {
        let title = match *name {
            "sony" => "Sony WH-1000XM6 headphones",
            "bose" => "Bose QuietComfort Ultra",
            "air" => "Buy AirPods Max 2",
            other => other,
        };
        let source = serde_json::json!({
            "card": CardId::generate(), "changed": 1, "kind": { "Search": 1 }, "detail": null,
            "text": "€350 254 g €450 250 g €579 386 g", "page": [url, title],
            "extraction": crate::model::ResourceId::generate(),
        });
        serde_json::from_value::<runs::Source>(source).ok()
    });
    let read: Vec<_> = read.collect();
    assert_eq!(read.len(), pages.len());
    let sources = pages.iter().map(|(_, url)| Source {
        card: None,
        site: media::site_name(url).unwrap_or_default().into(),
        icon: None,
        title: "".into(),
        url: Some((*url).to_owned().into()),
        live: false,
        entered: false,
        picture: None,
    });
    Rc::new(AnswerView {
        card: CardId::generate(),
        asked: "".into(),
        blocks: (told.iter())
            .filter_map(|b| match &b.part {
                runs::Part::Written { section } => Some(Block {
                    id: b.id,
                    part: Part::Written(section.clone()),
                }),
                _ => None,
            })
            .collect(),
        sources: sources.collect(),
        next: None,
        said: None,
        stands: answer::stands_as(runs::Layout::of(&told, &read, "")),
        made: None,
        road: None,
    })
}

pub(super) fn said(words: &str) -> Came {
    Came {
        aside: true,
        view: Some(view(words)),
        did: vec![Did {
            sign: Sign::Page,
            words: "Sony WH-1000XM6 Review".into(),
            url: Some(TESTS[0].1.into()),
            given: false,
        }],
        ..Came::default()
    }
}

fn works(streaming: &str, reads: Vec<Read>) -> Came {
    Came {
        aside: true,
        live: true,
        streaming: streaming.into(),
        reads,
        ..Came::default()
    }
}

fn read(n: usize, title: &str, words: &str) -> Read {
    let url = TESTS.get(n).map_or(THREE[1].1, |(_, url)| url);
    Read {
        url: url.into(),
        title: title.to_owned().into(),
        site: media::site_name(url).unwrap_or_default().into(),
        words: words.to_owned().into(),
    }
}

/// So many hours before now something was asked.
pub(super) fn ago(hours: u64, n: u64) -> crate::model::ResourceId {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let ms = now.map_or(0, |now| now.as_millis() as u64) - hours * 3_600_000;
    ((u128::from(ms) << 80) | u128::from(n)).into()
}

pub(super) fn say(
    s: &mut Shell,
    run: crate::model::ResourceId,
    asked: &str,
    came: Came,
    cx: &mut Context<Shell>,
) {
    let asked = SharedString::from(asked.to_owned());
    s.dialogue.update(cx, |d, cx| {
        d.pretend(run, asked, (None, None), came);
        cx.notify();
    });
}

pub(super) fn looks(s: &mut Shell, cx: &mut Context<Shell>) {
    let dir = dir("ZEPHIUM_THINGS");
    let image = |name: String, side| {
        let bytes = std::fs::read(dir.join(name)).ok()?;
        media::decode(&bytes, side).map(Arc::new)
    };
    let all = THREE.iter().chain(&TESTS);
    let all = all.chain(&[("britannica", "https://www.britannica.com/place/Nile-River")]);
    for (name, url) in all {
        if let Some(picture) = image(format!("p/t-{name}.png"), 272) {
            s.dialogue.update(cx, |d, cx| d.show_look(url, picture, cx));
        }
        let mark = if *name == "air" { "apple" } else { name };
        if let (Some(icon), Some(site)) = (image(format!("i/{mark}.png"), 64), media::site(url)) {
            s.board.borrow_mut().media.set_site_icon(site, icon, cx);
        }
    }
}

const LONG_AGO: [(&str, &str); 7] = [
    (
        "When does the new one come out?",
        "Not before March. That is what two shops say. [4]",
    ),
    (
        "What time is it in Tokyo?",
        "14:30. Eight hours ahead of you.",
    ),
    (
        "What does Obsidian sync cost?",
        "Four ways to sync. The own one is €4 a month, the others are free. [6]",
    ),
    ("What do I get back if I leave in March?", RENT),
    (
        "Write to him that we stay until March",
        "The mail is in your drafts. Nothing was sent.",
    ),
    (
        "Which of these should I read first?",
        "The one by Hooks. It is short, and the other two lean on it. [5]",
    ),
    ("How long is the Nile?", NILE),
];

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    tell(shots, |s, w, cx| {
        looks(s, cx);
        s.toggle_talk(w, cx);
    })?;
    shots.take("a-chosen")?;
    tell(shots, |s, _, cx| {
        s.canvas.update(cx, |c, _| c.selection = Default::default());
    })?;
    shots.take("a-empty")?;
    for (n, (asked, words)) in LONG_AGO.iter().enumerate() {
        let hours = if n < 4 { 26 } else { 3 };
        let run = ago(hours, n as u64);
        tell(shots, |s, _, cx| say(s, run, asked, said(words), cx))?;
    }
    let flights = format!("{FLIGHTS}{TABLE}");
    tell(shots, |s, _, cx| {
        looks(s, cx);
        let asked = "Which of these three is best for long flights?";
        say(s, ago(2, 1), asked, said(&flights), cx);
    })?;
    shots.take("b1-first")?;
    let asked = "And if I wear glasses?";
    tell(shots, |s, w, cx| {
        s.write_here(asked, w, cx);
    })?;
    shots.take("k-writing")?;
    // As it is sent: first without a run, then with one.
    tell(shots, |s, w, cx| {
        s.write_here("", w, cx);
        s.dialogue
            .update(cx, |d, cx| d.stands(None, Some(asked.into()), None, cx));
    })?;
    shots.film("c0-sent", 9)?;
    shots.take("c1-asked")?;
    let run = ago(1, 1);
    let first =
        "Their softer pads are more prone to seal interruptions from physical factors like \
                 glasses or slight shifts in positioning. This can lead to inconsistent sound and \
                 less isolation than the Bose.";
    let reads = vec![
        read(0, "Sony WH-1000XM6 Review", first),
        read(
            1,
            "Bose QuietComfort Ultra review",
            "It keeps its seal with glasses.",
        ),
        read(9, "QuietComfort Ultra", ""),
    ];
    let went = reads.clone();
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, _| d.begun(run));
        say(s, run, asked, works("", reads), cx)
    })?;
    shots.film("c2-reads", 9)?;
    shots.take("c2-reading")?;
    let mut next = went.clone();
    next.swap(0, 1);
    tell(shots, |s, _, cx| say(s, run, asked, works("", next), cx))?;
    shots.film("c2b-next", 8)?;
    tell(shots, |s, _, cx| {
        let words = "Then the Bose. With glasses, the Sony’s soft pads";
        say(s, run, asked, works(words, went), cx)
    })?;
    shots.film("c3-words", 10)?;
    shots.take("c3-first")?;
    tell(shots, |s, _, cx| say(s, run, asked, said(GLASSES), cx))?;
    shots.take("b2-second")?;
    let room = shots.bench.read(|s| s.size);
    shots.point({
        let half = zephium_ui::tokens::size::agent() / 2.;
        gpui::point(gpui::px(room.0) - half, half)
    })?;
    shots.take("b3-pointed")?;
    let older = ago(3, 6);
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, cx| d.turn_over(older, cx))
    })?;
    shots.film("o-opens", 8)?;
    shots.take("o-opened")?;
    tell(shots, |s, _, cx| {
        s.dialogue.update(cx, |d, cx| d.turn_over(older, cx));
        s.stop_before(
            Some(crate::shell::flow::StopView {
                command: "".into(),
                step: "Order the Bose for €449.95?".into(),
                site: "bose.de".into(),
                page: Some("Your order".into()),
                why: None,
                target: Some("your card at bose.de".into()),
                kind: crate::shell::flow::Consequence::Pay,
                cost: None,
                always: None,
            }),
            cx,
        );
    })?;
    shots.film("f-hangs", 7)?;
    shots.take("f-the-yes")?;
    tell(shots, |s, _, cx| s.stop_before(None, cx))?;
    deeds(shots)?;
    tell(shots, |s, _, cx| {
        let came = Came {
            aside: true,
            asks: Some(Asks {
                question: "Where should it go?".into(),
                answers: ["A city by train", "Mountains", "The sea", "Stay at home"]
                    .map(Into::into)
                    .to_vec(),
                said: None,
            }),
            ..Came::default()
        };
        say(s, ago(0, 6), "Plan a weekend for me and my wife", came, cx);
    })?;
    shots.take("g-asks")?;
    tell(shots, |s, _, cx| {
        say(
            s,
            ago(0, 7),
            "How long does it last on one charge?",
            said(CHARGE),
            cx,
        );
    })?;
    shots.take("h-many")?;
    tell(shots, |s, _, cx| {
        say(s, ago(0, 8), "And if I stay longer?", said(RENT), cx);
    })?;
    shots.take("l-long")
}

/// What it did in the browser: one thing, several, one that did not work, and
/// what it asks before it does it.
pub(super) fn deeds(shots: &mut Shots) -> anyhow::Result<()> {
    let thing = |is: Is, title: &str, facts: &str, text: &str| own::Thing {
        is: Some(is),
        title: title.into(),
        facts: facts.into(),
        url: None,
        text: text.into(),
    };
    let did = |does, says: &str, things| Receipt {
        does: Some(does),
        back: true,
        ..Receipt::done(says, things)
    };
    let page = |(name, url): (&str, &str)| thing(Is::Page(url.into()), name, "", "");
    let task = |title: &str, when: &str| {
        thing(
            Is::Task(crate::model::ResourceId::generate()),
            title,
            when,
            "",
        )
    };
    let note = |title: &str, text: &str| {
        thing(
            Is::Note(crate::model::ResourceId::generate()),
            title,
            "",
            text,
        )
    };
    let closed = Receipt {
        gone: true,
        ..did(
            Do::Close,
            "3 pages closed",
            THREE.iter().copied().map(page).collect(),
        )
    };
    let bank = did(
        Do::Task,
        "Task",
        vec![task("Call the bank", "tomorrow, 09:00")],
    );
    let bose = did(
        Do::Note,
        "Note",
        vec![note("Headphones", "The Bose was softer.")],
    );
    let price = did(
        Do::Note,
        "Note, beside mediamarkt.pl",
        vec![note(
            "Sony WH-1000XM6 price",
            "1,247 zł black, 1,249 zł blue or silver, 1,228 zł pink",
        )],
    );
    let room = thing(Is::Workspace(9.into()), "Lisbon", "", "");
    let moved = [vec![room], THREE.iter().copied().map(page).collect()].concat();
    let moved = did(Do::Move, "New workspace", moved);
    let failed = Receipt::not("Private pages don’t keep history.");
    let back = Receipt {
        back: false,
        undone: true,
        ..closed.clone()
    };
    let show = |shots: &mut Shots, n: u64, asked: &'static str, did: Vec<Receipt>, says| {
        tell(shots, move |s, _, cx| {
            let came = Came {
                aside: true,
                back: did.iter().any(|did| did.back),
                made: did.iter().map(|did| s.made(did)).collect(),
                ..match says {
                    "" => Came::default(),
                    says => said(says),
                }
            };
            say(s, ago(0, n), asked, came, cx);
        })
    };
    let one = "Remind me tomorrow at nine to call the bank";
    show(shots, 100, one, vec![bank.clone()], "")?;
    shots.take("e1-one")?;
    let three = "Close the headphones, write down that the Bose was softer and remind me tomorrow at nine to call the bank";
    show(shots, 101, three, vec![closed, bose, bank], "")?;
    shots.take("e2-three")?;
    let beside = "put the best one next to a note with the price";
    show(shots, 105, beside, vec![price], "")?;
    shots.take("e6-beside")?;
    show(shots, 102, "Undo that", vec![back], "")?;
    shots.take("e3-back")?;
    let left = "One stayed. The page of the tax office is about something else.";
    show(
        shots,
        103,
        "Put the trip in its own workspace",
        vec![moved, failed],
        left,
    )?;
    shots.take("e4-said")?;
    tell(shots, |s, _, cx| {
        let came = Came {
            aside: true,
            decide: true,
            why: Some("This can’t be taken back.".into()),
            asks: Some(Asks {
                question: "Clear all of your history?".into(),
                answers: vec!["Go ahead".into(), "Leave it".into()],
                said: None,
            }),
            ..Came::default()
        };
        say(s, ago(0, 104), "Clear my history", came, cx);
    })?;
    shots.take("e5-asks")
}

/// Only what it did, beside a workspace.
pub(super) fn deeds_alone(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    tell(shots, |s, w, cx| {
        looks(s, cx);
        s.toggle_talk(w, cx);
    })?;
    deeds(shots)
}

/// Answers it once gave to recorded pages, one after the other.
pub(super) fn told(shots: &mut Shots) -> anyhow::Result<()> {
    let only = std::env::var("ZEPHIUM_ANSWER").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir("ZEPHIUM_ANSWERS"))?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join("answer.json").exists())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| only.split(',').any(|o| n.to_string_lossy().contains(o)))
        })
        .collect();
    dirs.sort();
    tell(shots, |s, w, cx| s.toggle_talk(w, cx))?;
    for (n, dir) in dirs.into_iter().enumerate() {
        let kept = shots.bench.read(|s| super::answers::kept(&dir, s))?;
        tell(shots, |s, _, cx| {
            for (url, look) in &kept.looks {
                s.dialogue
                    .update(cx, |d, cx| d.show_look(url, look.clone(), cx));
            }
            let asked = kept.view.asked.clone();
            let of = |name: &str| std::fs::read(dir.join(name)).unwrap_or_default();
            let did: Vec<Receipt> = serde_json::from_slice(&of("did.json")).unwrap_or_default();
            let read: Vec<String> = serde_json::from_slice(&of("read.json")).unwrap_or_default();
            let read = read.into_iter().map(|url| Did {
                sign: Sign::Page,
                words: url.clone().into(),
                url: Some(url),
                given: false,
            });
            let came = Came {
                aside: true,
                view: Some(Rc::new(kept.view)),
                made: did.iter().map(|did| s.made(did)).collect(),
                back: did.iter().any(|did| did.back),
                did: read.collect(),
                ..Came::default()
            };
            say(s, ago(1, n as u64), &asked, came, cx);
        })?;
        shots.take(&format!("{n:02}"))?;
    }
    Ok(())
}

/// What is seen while it reads for a while: a page that gives nothing, the
/// first one that does, the next one after it, and one alone for long.
pub(super) fn reads(shots: &mut Shots) -> anyhow::Result<()> {
    fill(shots)?;
    tell(shots, |s, w, cx| {
        looks(s, cx);
        s.toggle_talk(w, cx);
    })?;
    let run = ago(0, 1);
    let price = "WH-1000XM6, black, in stock: €349.00, with you on Friday.";
    let pads = "With glasses the seal of the pads opens and the engine comes in.";
    let bare = read(9, "QuietComfort Ultra", "");
    let first = read(0, "Sony WH-1000XM6 Review", price);
    let second = read(1, "Bose QuietComfort Ultra review", pads);
    let now = |shots: &mut Shots, name: &str, reads: Vec<Read>, after: f32| {
        tell(shots, |s, _, cx| {
            let came = Came {
                now: "Reading 3 pages".into(),
                ..works("", reads)
            };
            say(s, run, "which headphones under 300 euro", came, cx)
        })?;
        // So that it is seen from now on.
        shots.rest()?;
        let after = std::time::Duration::from_secs_f32(after);
        shots.bench.cx.advance_clock(after);
        shots.take(name)
    };
    now(shots, "1-bare", vec![bare.clone()], 1.)?;
    now(shots, "2-rests", vec![bare.clone()], 5.)?;
    now(shots, "3-first", vec![first.clone(), bare.clone()], 1.)?;
    now(shots, "4-old", vec![first.clone(), bare.clone()], 5.)?;
    let all = vec![second, first, bare];
    now(shots, "5-second", all.clone(), 1.)?;
    now(shots, "6-turns", all, 5.)
}
