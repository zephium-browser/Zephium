//! Answers to recorded pages, drawn by the product as it draws its own.
//!
//! `ZEPHIUM_ANSWERS` names a directory with one directory for each answer:
//! `asked.txt`, `answer.json` (its blocks) and `pages.json` (what was read),
//! and `N.img` for what page N looks like. `ZEPHIUM_ANSWER` keeps those whose
//! name contains it, and `film:writing` draws one while it is made.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zephium_canvas::model::Rect;
use zephium_host::cards::runs::{Block, Fate, Layout, Output, Part, Section, Source};

use super::super::answer::{self, AnswerView, Hit, Now, QuestionCard, RunView};
use super::super::*;
use super::Shots;
use crate::media;
use gpui::SharedString;

struct Kept {
    name: String,
    view: AnswerView,
    hits: Vec<Hit>,
    looks: Vec<(String, Arc<gpui::RenderImage>)>,
    blocks: Vec<Block>,
    pages: Vec<Source>,
}

/// How many of its blocks there are while it is written.
const WRITTEN: usize = 3;

fn kept(dir: &Path, s: &Shell) -> anyhow::Result<Kept> {
    let read = |name: &str| std::fs::read(dir.join(name));
    let blocks: Vec<Block> = serde_json::from_slice(&read("answer.json")?)?;
    let pages: Vec<Source> = serde_json::from_slice(&read("pages.json")?)?;
    let mut hits = Vec::new();
    let mut looks = Vec::new();
    let mut sources = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let url = page.page.as_ref().map(|(url, _)| url.clone());
        let site = url
            .as_deref()
            .and_then(media::site_name)
            .unwrap_or_default();
        let title: SharedString = page
            .page
            .as_ref()
            .map(|p| p.1.clone())
            .unwrap_or_default()
            .into();
        let site = answer::spelled(&site, &title);
        let icon = url
            .as_deref()
            .and_then(media::site)
            .and_then(|host| s.board.borrow().icons.bundled(&host));
        let picture = read(&format!("{}.img", i + 1))
            .ok()
            .and_then(|bytes| media::decode(&bytes, 960))
            .map(Arc::new);
        if let (Some(url), Some(picture)) = (&url, &picture) {
            looks.push((url.clone(), picture.clone()));
        }
        if let Some(url) = &url {
            hits.push(Hit {
                url: url.clone(),
                open: None,
                found: SharedString::default(),
                title: title.clone(),
                site: site.clone(),
                icon: icon.clone(),
                picture: picture.clone(),
                fate: Fate::Read,
            });
        }
        sources.push(answer::Source {
            card: None,
            site,
            icon,
            title,
            url: url.map(Into::into),
            live: false,
            entered: page.entered,
            picture: None,
        });
    }
    // A film is seen by a picture of it, which the recording has not.
    for block in &blocks {
        if let Part::Written {
            section: Section::Video { url, .. },
        } = &block.part
            && let Some((_, picture)) = looks.first()
        {
            let picture = picture.clone();
            looks.push((url.clone(), picture));
        }
    }
    let asked = String::from_utf8(read("asked.txt")?)?.trim().to_owned();
    Ok(Kept {
        name: dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        view: AnswerView {
            card: CardId::generate(),
            asked: asked.clone().into(),
            blocks: blocks
                .iter()
                .filter_map(|b| {
                    let out = match &b.part {
                        Part::Control { value, .. } => Output::Control(*value, Default::default()),
                        Part::Time { at, from, to, .. } => {
                            let (origin, destination, day_change) =
                                zephium_search::calculation::time(at, from, to).ok()?;
                            Output::Time {
                                origin,
                                destination,
                                day_change,
                            }
                        }
                        Part::Conversion {
                            value, from, to, ..
                        } => Output::Conversion(zephium_search::calculation::convert(
                            value, from, to,
                        )?),
                        Part::Figures { items } => Output::Figures(vec![None; items.len()]),
                        _ => Output::Static,
                    };
                    answer::read::shown(b, &out)
                })
                .collect(),
            sources,
            next: None,
            stands: answer::stands_as(Layout::of(&blocks, &pages, &asked)),
        },
        hits,
        looks,
        blocks,
        pages,
    })
}

/// How far a run has come.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// It reads, and has nothing to say yet.
    Reading,
    /// It asks before it opens a site as the person.
    Asking,
    Writing,
    Done,
    Failed,
}

fn put(s: &mut Shell, kept: &mut Kept, at: At, w: &mut Window, cx: &mut Context<Shell>) {
    s.set_travel(Duration::ZERO, cx);
    let mut hits = kept.hits.clone();
    if at == At::Reading {
        hits.truncate(hits.len().div_ceil(2));
    }
    if at == At::Asking {
        hits.clear();
    }
    let question = QuestionCard {
        hits,
        pages: vec![],
        at: zephium_canvas::model::Point::new(0., 0.),
        words: kept.view.asked.clone(),
        plan: vec![],
        kept: "Kept what it read.".into(),
        done: at == At::Done,
    };
    let doing: SharedString = match at {
        At::Writing => "Writing the answer".into(),
        At::Asking => "Waiting for you".into(),
        _ => "Reading Rotten Tomatoes".into(),
    };
    let now = match at {
        At::Done => Now::Done("The answer is on the canvas".into()),
        At::Failed => Now::Failed {
            what: "The connection broke off".into(),
            remedies: vec![answer::Remedy::Continue],
        },
        _ => Now::Working(doing.clone()),
    };
    let mut view = kept.view.clone();
    if at == At::Writing {
        view.blocks.truncate(WRITTEN);
        view.next = Some(doing);
        let there = &kept.blocks[..kept.blocks.len().min(WRITTEN)];
        view.stands = answer::stands_as(Layout::so_far(there, &kept.pages, &view.asked));
    }
    s.answer_layer.update(cx, |l, cx| {
        l.set_answer(None, cx);
        l.set_question(None, cx);
        l.set_question(Some(question), cx);
    });
    let run = RunView {
        id: 1 + at as u64,
        asked: view.asked.clone(),
        now,
        pages: vec![],
    };
    s.set_run(Some(run), w, cx);
    s.stop_before(
        (at == At::Asking).then(|| flow::StopView {
            always: Some("github.com".into()),
            command: "".into(),
            step: "Open GitHub signed in as you?".into(),
            site: "".into(),
            target: Some("github.com/notifications\ngithub.com/pulls".into()),
            kind: flow::Consequence::Enter,
        }),
        cx,
    );
    let said = matches!(at, At::Done | At::Writing);
    s.show_answer(said.then_some(view), cx);
    if !said {
        // As the product does with a question's first pages.
        s.face(Rect::new(0., 0., answer::WIDE, 420.), cx);
    }
    let looks = kept.looks.clone();
    s.answer_layer.update(cx, |l, _| l.show_looks(looks));
    s.quiet(cx);
}

/// The same beside an open page, in the narrow panel.
fn beside(shots: &mut Shots, mut view: AnswerView, name: &str) -> anyhow::Result<()> {
    let url = view.sources.iter().find_map(|s| s.url.clone());
    let url = url.unwrap_or_default().to_string();
    shots
        .bench
        .update(|s, _, _| s.open_page(url, crate::model::Origin::Field))?;
    shots
        .bench
        .settle(|_| true, |s| s.open_page_id().is_some())?;
    shots.bench.update(|s, w, cx| {
        let page = s.open_page_id();
        for source in &mut view.sources {
            source.card = page;
        }
        s.open_talk(w, cx);
        if let Some(talk) = &mut s.front.talk {
            talk.sample = Some((view, "What the page says at this place.".into()));
        }
        s.quiet(cx);
        cx.notify();
    })?;
    shots.take(&format!("{name}-beside"))
}

/// From the question to the answer, frame by frame, as it comes in.
fn comes(shots: &mut Shots, kept: &mut Kept) -> anyhow::Result<()> {
    let name = kept.name.clone();
    shots.bench.update(|s, w, cx| {
        put(s, kept, At::Reading, w, cx);
    })?;
    shots.take(&format!("{name}-comes-0"))?;
    let mut view = kept.view.clone();
    view.blocks.truncate(WRITTEN);
    view.next = Some("Writing the answer".into());
    let there = &kept.blocks[..kept.blocks.len().min(WRITTEN)];
    view.stands = answer::stands_as(Layout::so_far(there, &kept.pages, &view.asked));
    shots.bench.update(|s, w, cx| {
        let run = RunView {
            id: 1 + At::Writing as u64,
            asked: view.asked.clone(),
            now: Now::Working("Writing the answer".into()),
            pages: vec![],
        };
        s.set_run(Some(run), w, cx);
        s.show_answer(Some(view), cx);
    })?;
    shots.film(&format!("{name}-comes-1"), 4)?;
    shots.take(&format!("{name}-comes-2"))?;
    let done = kept.view.clone();
    shots
        .bench
        .update(|s, _, cx| s.show_answer(Some(done), cx))?;
    shots.film(&format!("{name}-comes-3"), 4)
}

/// Asked on from: the answer stays, and what comes of it stands beside it.
fn goes_on(shots: &mut Shots, kept: &mut Kept, next: &mut Kept) -> anyhow::Result<()> {
    let name = kept.name.clone();
    shots
        .bench
        .update(|s, w, cx| put(s, kept, At::Done, w, cx))?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        let at = s.next_turn(cx).unwrap_or_default();
        let asked = next.view.asked.clone();
        s.answer_layer
            .update(cx, |l, cx| l.extend_answer(asked, at, cx));
        s.show_answer(None, cx);
        let looks = next.looks.clone();
        s.answer_layer.update(cx, |l, _| l.show_looks(looks));
        s.show_answer(Some(next.view.clone()), cx);
    })?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| s.face_answer(cx))?;
    shots.take(&format!("{name}-on"))?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.take(&format!("{name}-on-all"))
}

pub(super) fn answers(shots: &mut Shots) -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::var("ZEPHIUM_ANSWERS").unwrap_or_default());
    let only = std::env::var("ZEPHIUM_ANSWER").unwrap_or_default();
    let (only, state) = only.split_once(':').unwrap_or((&only, ""));
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join("answer.json").exists())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| only.split(',').any(|o| n.to_string_lossy().contains(o)))
        })
        .collect();
    dirs.sort();
    for dir in dirs {
        let mut kept = shots.bench.read(|s| kept(&dir, s))?;
        let states = [
            (At::Reading, "reading"),
            (At::Asking, "asking"),
            (At::Writing, "writing"),
            (At::Failed, "failed"),
            (At::Done, ""),
        ];
        for (at, word) in states {
            if word != state {
                continue;
            }
            let name = match word {
                "" => kept.name.clone(),
                word => format!("{}-{word}", kept.name),
            };
            shots
                .bench
                .update(|s, w, cx| put(s, &mut kept, at, w, cx))?;
            shots.bench.settle(|_| true, |_| true)?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| s.face_answer(cx))?;
            shots.take(&name)?;
        }
        if state == "comes" {
            comes(shots, &mut kept)?;
        }
        if state == "on" {
            let next = std::env::var("ZEPHIUM_NEXT").unwrap_or_default();
            let dir = dir.with_file_name(next);
            let mut next = shots.bench.read(|s| self::kept(&dir, s))?;
            goes_on(shots, &mut kept, &mut next)?;
        }
        // What they set is another value now than the one it was written for.
        if state == "moved" {
            shots.bench.update(|s, w, cx| {
                put(s, &mut kept, At::Done, w, cx);
                let control = kept.view.blocks.iter().find_map(|b| match b.part {
                    answer::Part::Control { value, .. } => Some((b.id, value)),
                    _ => None,
                });
                let (id, value) = control.ok_or_else(|| anyhow::anyhow!("nothing to set"))?;
                s.answer_layer
                    .update(cx, |l, cx| l.set_control(id, value * 2 / 3, cx));
                s.face_answer(cx);
                anyhow::Ok(())
            })??;
            shots.rest()?;
            shots.take(&format!("{}-moved", kept.name))?;
        }
        if state == "beside" {
            beside(shots, kept.view.clone(), &kept.name)?;
        }
    }
    Ok(())
}
