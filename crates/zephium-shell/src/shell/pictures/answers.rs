//! Answers to recorded pages, drawn by the product as it draws its own.
//!
//! `ZEPHIUM_ANSWERS` names a directory with one directory for each answer:
//! `asked.txt` and what they `said.txt`, what it `asks.txt` before it begins,
//! with an answer on each line after the first, `answer.json` (its blocks) and
//! `pages.json` (what was read),
//! `N.img` for what page N looks like and, for the way to it, `run.json`: what
//! was looked for and what was taken from each page. `ZEPHIUM_ANSWER` keeps those whose
//! name contains it, and `film:writing` draws one while it is made.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zephium_canvas::model::Point;
use zephium_host::cards::runs::{Asks, Block, Fate, Layout, Output, Part, Section, Source};

use zephium_ui::parts::Stand;

use super::super::answer::road::{By, LegView, Made, RoadView};
use super::super::answer::{self, AnswerView, Hit, Now, QuestionCard, RunView};
use super::super::*;
use super::Shots;
use crate::media;
use gpui::SharedString;

pub(super) struct Kept {
    name: String,
    pub view: AnswerView,
    threads: Vec<SharedString>,
    hits: Vec<Hit>,
    pub looks: Vec<(String, Arc<gpui::RenderImage>)>,
    blocks: Vec<Block>,
    pages: Vec<Source>,
    /// What they asked, and what they said on the way.
    theirs: String,
    asks: Option<Asks>,
    /// The pictures and maps of its blocks.
    stock: Option<super::blocks::Stock>,
}

/// How many of its blocks there are while it is written.
const WRITTEN: usize = 3;

pub(super) fn kept(dir: &Path, s: &Shell) -> anyhow::Result<Kept> {
    let read = |name: &str| std::fs::read(dir.join(name));
    let blocks: Vec<Block> = serde_json::from_slice(&read("answer.json")?)?;
    let pages: Vec<Source> = serde_json::from_slice(&read("pages.json")?)?;
    fetched(dir, &pages);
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
            .and_then(|host| s.board.borrow().icons.bundled(&host))
            .or_else(|| {
                let bytes = read(&format!("{}.mark", i + 1)).ok()?;
                media::decode(&bytes, 64).map(Arc::new)
            });
        let picture = read(&format!("{}.img", i + 1))
            .ok()
            .and_then(|bytes| media::decode(&bytes, 960))
            .map(Arc::new);
        if let (Some(url), Some(picture)) = (&url, &picture) {
            looks.push((url.clone(), picture.clone()));
        }
        // The page as it was at the line that was taken from it.
        let line = read(&format!("{}.line", i + 1)).ok();
        let line = line.and_then(|bytes| media::decode(&bytes, 960));
        let at_line = line.is_some();
        if let Some(url) = &url {
            hits.push(Hit {
                url: url.clone(),
                title: title.clone(),
                site: site.clone(),
                icon: icon.clone(),
                picture: line.map(Arc::new).or_else(|| picture.clone()),
                at_line,
                fate: Fate::Read,
                ..Default::default()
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
            // Not all of them are kept at once, and nobody reads one again here.
            picture,
        });
    }
    let mut threads = Vec::new();
    let mut road = None;
    if let Ok(run) = read("run.json") {
        let run: serde_json::Value = serde_json::from_slice(&run)?;
        let said =
            |v: &serde_json::Value| SharedString::from(v.as_str().unwrap_or_default().to_owned());
        road = way(&run["road"], s);
        threads.extend(run["threads"].as_array().into_iter().flatten().map(said));
        let was = std::mem::take(&mut hits);
        for page in run["pages"].as_array().into_iter().flatten() {
            let n = page["page"].as_u64().unwrap_or(1) as usize;
            let url = pages[n - 1].page.as_ref().map(|p| &p.0);
            if let Some(hit) = was.iter().find(|h| Some(&h.url) == url) {
                hits.push(Hit {
                    thread: page["thread"].as_u64().unwrap_or_default() as usize,
                    found: said(&page["found"]),
                    says: said(&page["says"]),
                    ..hit.clone()
                });
            }
        }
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
    let theirs = match read("said.txt") {
        Ok(said) => format!("{asked}\n{}", String::from_utf8(said)?.trim()),
        Err(_) => asked.clone(),
    };
    let line = |name: &str| {
        read(name)
            .ok()
            .and_then(|line| String::from_utf8(line).ok())
    };
    let told: serde_json::Value = match read("made.json") {
        Ok(made) => serde_json::from_slice(&made)?,
        Err(_) => serde_json::Value::Null,
    };
    let made = super::blocks::made_of("a run", &told)?;
    let got = serde_json::from_value(told["got"].clone()).unwrap_or_default();
    let made = answer::Blocks {
        made,
        got,
        planned: vec![],
        order: serde_json::from_value(told["order"].clone()).unwrap_or_default(),
        open: told["open"].as_str().unwrap_or_default().to_owned().into(),
    };
    let made = (!made.made.is_empty()).then(|| Arc::new(made));
    let stock = made
        .as_ref()
        .map(|made| super::blocks::Stock::of("a run", &made.got, &told));
    let mut layout = Layout::of(&blocks, &pages, &theirs);
    let asks = line("asks.txt").and_then(|asks| {
        let mut lines = asks.lines().map(ToOwned::to_owned);
        Some(Asks {
            question: lines.next()?,
            answers: lines.collect(),
            said: None,
        })
    });
    let told = asks.as_ref().map(|asks: &Asks| asks.question.clone());
    layout.told = told.zip(line("said.txt").map(|said| said.trim().to_owned()));
    Ok(Kept {
        asks,
        stock,
        name: dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        view: AnswerView {
            card: CardId::generate(),
            asked: asked.clone().into(),
            blocks: drawn(&blocks),
            sources,
            said: None,
            next: None,
            stands: answer::stands_as(layout),
            made,
            road,
        },
        threads,
        hits,
        looks,
        blocks,
        pages,
        theirs,
    })
}

/// What was announced and what of it stood there at first, or halfway.
fn stage(dir: &Path, state: &str) -> anyhow::Result<Option<answer::Blocks>> {
    if !matches!(state, "early" | "half" | "broke") {
        return Ok(None);
    }
    let all: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(dir.join("stages.json"))?)?;
    let some = |v: &serde_json::Value| v["made"].as_array().is_some_and(|m| !m.is_empty());
    let at = match state {
        "early" => all.first(),
        _ => all.iter().find(|v| some(v)),
    };
    let Some(at) = at else { return Ok(None) };
    Ok(Some(answer::Blocks {
        made: serde_json::from_value(at["made"].clone())?,
        got: serde_json::from_value(at["got"].clone())?,
        planned: serde_json::from_value(at["planned"].clone())?,
        order: serde_json::from_value(at["order"].clone()).unwrap_or_default(),
        open: SharedString::default(),
    }))
}

/// What the pages look like and the marks of their sites, read once as the
/// product reads them where `ZEPHIUM_FETCH` is set, and kept beside the rest.
fn fetched(dir: &Path, pages: &[Source]) {
    if std::env::var_os("ZEPHIUM_FETCH").is_none() {
        return;
    }
    let runs = tokio::runtime::Handle::current();
    for (i, page) in pages.iter().enumerate() {
        let url = page.page.as_ref();
        let Some(url) = url.and_then(|(url, _)| url::Url::parse(url).ok()) else {
            continue;
        };
        let (look, mark) = (format!("{}.img", i + 1), format!("{}.mark", i + 1));
        let (has_look, has_mark) = (dir.join(&look).exists(), dir.join(&mark).exists());
        if has_mark {
            continue;
        }
        let read = runs.block_on(async {
            let reader = zephium_host::cards::public_pictures().await;
            let wait = std::time::Duration::from_secs(9);
            let shown = async {
                if has_look {
                    return None;
                }
                let picture = reader.of_page(&url).await.ok()?;
                Some(reader.fetch(&picture).await.ok()?.image().bytes.to_vec())
            };
            let icon = zephium_search::Picture {
                url: url.join("/favicon.ico").ok()?,
                width: None,
                height: None,
                shape: None,
            };
            let icon = async { Some(reader.fetch(&icon).await.ok()?.image().bytes.to_vec()) };
            let look = tokio::time::timeout(wait, shown).await.ok().flatten();
            let icon = tokio::time::timeout(wait, icon).await.ok().flatten();
            Some((look, icon))
        });
        let (shown, icon) = read.unwrap_or_default();
        let sizes = [&shown, &icon].map(|b| b.as_ref().map_or(0, Vec::len));
        println!("page {}: {sizes:?} bytes", i + 1);
        let _ = std::fs::write(dir.join(mark), icon.unwrap_or_default());
        if let Some(shown) = shown {
            let _ = std::fs::write(dir.join(look), shown);
        }
    }
}

/// What stands in each of them, worked out as the product does.
fn drawn(blocks: &[Block]) -> Vec<answer::Block> {
    blocks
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
                } => Output::Conversion(zephium_search::calculation::convert(value, from, to)?),
                Part::Figures { items } => Output::Figures(vec![None; items.len()]),
                _ => Output::Static,
            };
            answer::read::shown(b, &out)
        })
        .collect()
}

/// The steps after an answer, as if they had been started.
fn way(road: &serde_json::Value, s: &Shell) -> Option<Arc<RoadView>> {
    let said =
        |v: &serde_json::Value| SharedString::from(v.as_str().unwrap_or_default().to_owned());
    let legs: Vec<_> = road
        .as_array()
        .filter(|legs| !legs.is_empty())?
        .iter()
        .map(|leg| {
            let doer = match leg["by"].as_str().unwrap_or_default() {
                "codex" => work::Doer::Agent("Codex".into()),
                "claude code" => work::Doer::Agent("Claude Code".into()),
                _ => work::Doer::Zephium,
            };
            let (by, who) = match leg["by"].as_str() {
                Some("you") => (By::You(s.whose().0, s.whose().1), "You".into()),
                _ => (By::Other(s.doer_face(&doer)), doer.name()),
            };
            let (stand, at) = match leg["at"].as_str().unwrap_or_default() {
                "done" => (Stand::Done, work::At::Done),
                "works" => (Stand::Doing, work::At::Working),
                "asks" => (Stand::Waiting, work::At::Asks),
                _ => (Stand::Todo, work::At::Planned),
            };
            let made = &leg["made"];
            LegView {
                title: said(&leg["title"]),
                line: said(&leg["line"]),
                loud: at == work::At::Asks,
                stand,
                at,
                by,
                ends: who == "You" && !stand.closed(),
                who,
                opens: false,
                makes: said(&leg["makes"]),
                made: made.is_object().then(|| Made {
                    head: said(&made["head"]),
                    words: said(&made["words"]),
                    picture: None,
                }),
            }
        })
        .collect();
    Some(Arc::new(RoadView {
        legs,
        begun: true,
        open: true,
    }))
}

/// The same before the person has started it.
fn offered(road: &RoadView) -> RoadView {
    let mut road = road.clone();
    road.begun = false;
    for leg in &mut road.legs {
        leg.stand = Stand::Todo;
        leg.at = work::At::Planned;
        leg.loud = false;
        leg.ends = false;
        leg.made = None;
        leg.line = match leg.who.as_ref() {
            "Codex" | "Claude Code" => "In a folder you choose".into(),
            // Its day.
            "You" => continue,
            _ => "".into(),
        };
    }
    road
}

/// How far a run has come.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// It knows what to look for, and has opened nothing yet.
    Begins,
    /// It reads, and has nothing to say yet.
    Reading,
    /// It asks before it opens a site as the person.
    Asking,
    /// It has to know something from them first.
    Asks,
    Writing,
    Done,
    /// The way there has been started.
    Works,
    Failed,
    /// They stopped it while it read, and while it wrote.
    Stopped,
    Cut,
}

fn put(s: &mut Shell, kept: &mut Kept, at: At, w: &mut Window, cx: &mut Context<Shell>) {
    s.set_travel(Duration::ZERO, cx);
    let mut hits = kept.hits.clone();
    if at == At::Reading {
        // Every other one is still being read.
        for hit in hits.iter_mut().skip(1).step_by(2) {
            hit.fate = Fate::Reading;
            hit.found = SharedString::default();
        }
    }
    if matches!(at, At::Asking | At::Asks | At::Begins) {
        hits.clear();
    }
    let question = QuestionCard {
        hits,
        asks: kept.asks.clone().filter(|_| at == At::Asks),
        given: None,
        threads: kept.threads.clone(),
        pages: vec![],
        shows: None,
        at: Point::new(0., 0.),
        words: kept.view.asked.clone(),
        plan: vec![],
        done: matches!(at, At::Done | At::Works),
    };
    let doing: SharedString = answer::short(&kept.view.asked, 40).into();
    let now = match at {
        At::Done | At::Works => Now::Done("The answer is on the canvas".into()),
        At::Failed => Now::Failed {
            what: "The connection broke off".into(),
            remedies: vec![answer::Remedy::Continue],
        },
        At::Stopped | At::Cut => Now::Stopped("It stopped here.".into()),
        At::Asks => Now::Asks(
            (kept.asks.as_ref()).map_or_else(SharedString::default, |a| a.question.clone().into()),
        ),
        _ => Now::Working(doing.clone()),
    };
    let mut view = kept.view.clone();
    view.road = view.road.filter(|_| matches!(at, At::Done | At::Works));
    if at == At::Done {
        view.road = view.road.map(|road| Arc::new(offered(&road)));
    }
    if matches!(at, At::Writing | At::Cut) {
        view.blocks.truncate(WRITTEN);
        view.next = (at == At::Writing).then_some(doing);
        let there = &kept.blocks[..kept.blocks.len().min(WRITTEN)];
        view.stands = answer::stands_as(match at {
            At::Cut => Layout::of(there, &kept.pages, &kept.theirs),
            _ => Layout::so_far(there, &kept.pages, &kept.theirs),
        });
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
            cost: None,
            always: Some("github.com".into()),
            command: "".into(),
            step: "Open GitHub signed in as you?".into(),
            site: "".into(),
            page: None,
            why: None,
            target: Some("github.com/notifications\ngithub.com/pulls".into()),
            kind: flow::Consequence::Enter,
        }),
        cx,
    );
    // It broke off with some of it standing there.
    let broke = at == At::Failed && view.made.is_some() && kept.blocks.is_empty();
    if broke {
        view.stands = None;
    }
    let said = broke || matches!(at, At::Done | At::Works | At::Writing | At::Cut);
    s.show_answer(said.then_some(view), cx);
    if !said {
        // As the product does with a question's first pages.
        s.face_question(Point::new(0., 0.), cx);
    }
    give(s, kept, cx);
    s.quiet(cx);
}

/// Its pictures. Nobody fetches them again here once they were out of sight.
fn give(s: &mut Shell, kept: &Kept, cx: &mut gpui::Context<Shell>) {
    let looks = kept.looks.clone();
    s.answer_layer.update(cx, |l, cx| {
        l.show_looks(looks);
        if let Some((view, stock)) = l.made_view().zip(kept.stock.as_ref()) {
            view.update(cx, |view, cx| stock.give(view, cx));
        }
    });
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
    let all = kept.hits.clone();
    // First one page for each thing that is looked for, then all of them,
    // and then what they gave.
    let mut threads = HashSet::new();
    kept.hits.retain(|h| threads.insert(h.thread));
    shots.bench.update(|s, w, cx| {
        put(s, kept, At::Reading, w, cx);
    })?;
    shots.film(&format!("{name}-comes-0"), 3)?;
    kept.hits = all;
    for (n, read) in [(0, 2), (1, usize::MAX)] {
        let mut hits = kept.hits.clone();
        for hit in hits.iter_mut().skip(read) {
            hit.fate = Fate::Reading;
        }
        let threads = kept.threads.clone();
        let words = kept.view.asked.clone();
        shots.bench.update(|s, _, cx| {
            let question = QuestionCard {
                hits,
                asks: None,
                given: None,
                threads,
                pages: vec![],
                shows: None,
                at: Point::new(0., 0.),
                words,
                plan: vec![],
                done: false,
            };
            s.answer_layer
                .update(cx, |l, cx| l.set_question(Some(question), cx));
        })?;
        shots.film(&format!("{name}-comes-0{n}"), 4)?;
    }
    let mut view = kept.view.clone();
    view.blocks.truncate(WRITTEN);
    view.next = Some("Writing the answer".into());
    let there = &kept.blocks[..kept.blocks.len().min(WRITTEN)];
    view.stands = answer::stands_as(Layout::so_far(there, &kept.pages, &kept.theirs));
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

/// From its first word to its last value, as `steps.json` has it, and then the
/// way it stays.
fn fills(shots: &mut Shots, dir: &Path, kept: &mut Kept) -> anyhow::Result<()> {
    let name = kept.name.clone();
    let steps = std::fs::read(dir.join("steps.json"))?;
    let steps: Vec<Vec<Block>> = serde_json::from_slice(&steps)?;
    shots
        .bench
        .update(|s, w, cx| put(s, kept, At::Reading, w, cx))?;
    shots.rest()?;
    // The side has folded away by now where the window is narrow.
    shots
        .bench
        .update(|s, _, cx| s.face_question(Point::new(0., 0.), cx))?;
    shots.rest()?;
    let done = kept.view.clone();
    for (n, blocks) in steps.iter().enumerate() {
        let mut view = kept.view.clone();
        view.blocks = drawn(blocks);
        view.road = None;
        view.next = Some("Writing the answer".into());
        let layout = Layout::so_far(blocks, &kept.pages, &kept.theirs);
        view.stands = answer::stands_as(layout);
        shots.bench.update(|s, w, cx| {
            let run = RunView {
                id: 1 + At::Writing as u64,
                asked: view.asked.clone(),
                now: Now::Working(view.next.clone().unwrap_or_default()),
                pages: vec![],
            };
            s.set_run(Some(run), w, cx);
            s.show_answer(Some(view), cx);
        })?;
        shots.rest()?;
        shots.take(&format!("{name}-fills-{n:02}"))?;
    }
    shots.bench.update(|s, w, cx| {
        let run = RunView {
            id: 1 + At::Writing as u64,
            asked: done.asked.clone(),
            now: Now::Done("The answer is on the canvas".into()),
            pages: vec![],
        };
        s.set_run(Some(run), w, cx);
        s.show_answer(Some(done), cx);
    })?;
    shots.rest()?;
    shots.take(&format!("{name}-fills-end"))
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

fn hand(shots: &mut Shots, at: &str) -> anyhow::Result<()> {
    use gpui::{point, px, MouseButton, PlatformInput};
    let at_press = at.trim_end_matches('!');
    let (x, y) = at_press.split_once(',').unwrap_or_default();
    let position = point(px(x.parse()?), px(y.parse()?));
    let button = MouseButton::Left;
    let moves = PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position,
        ..Default::default()
    });
    let down = PlatformInput::MouseDown(gpui::MouseDownEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    });
    let up = PlatformInput::MouseUp(gpui::MouseUpEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    });
    let does = match at.ends_with('!') {
        true => vec![moves, down, up],
        false => vec![moves],
    };
    for event in does {
        let window = shots.bench.window;
        shots.bench.cx.update_window(window, |_, w, cx| {
            w.dispatch_event(event, cx);
        })?;
        shots.rest()?;
    }
    Ok(())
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
        if let Some(made) = stage(&dir, state)? {
            kept.view.made = Some(Arc::new(made));
            kept.view.blocks.clear();
            kept.blocks.clear();
        }
        let states = [
            (At::Begins, "begins"),
            (At::Reading, "reading"),
            (At::Asking, "asking"),
            (At::Asks, "asks"),
            (At::Writing, "writing"),
            (At::Writing, "early"),
            (At::Writing, "half"),
            (At::Failed, "failed"),
            (At::Failed, "broke"),
            (At::Stopped, "stopped"),
            (At::Cut, "cut"),
            (At::Works, "works"),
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
            // The side has folded away by now where the window is narrow.
            shots.bench.update(|s, _, cx| match at {
                At::Asks | At::Begins => s.face_question(Point::new(0., 0.), cx),
                _ => s.face_answer(cx),
            })?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| give(s, &kept, cx))?;
            // The agent's place is opened beside it, as a person does.
            if std::env::var_os("ZEPHIUM_ASIDE").is_some() {
                shots.rest()?;
                shots.bench.update(|s, w, cx| s.toggle_talk(w, cx))?;
                shots.rest()?;
                shots.bench.update(|s, _, cx| {
                    let here = s.workspace().map(|id| (id, "Today".into()));
                    s.set_tasks(super::window::works(here), cx);
                })?;
            }
            shots.take(&name)?;
        }
        if state == "all" {
            shots
                .bench
                .update(|s, w, cx| put(s, &mut kept, At::Done, w, cx))?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| s.show_all(cx))?;
            shots.rest()?;
            shots.take(&format!("{}-all", kept.name))?;
        }
        // As somebody sees it who goes on to its end.
        if state == "end" {
            shots
                .bench
                .update(|s, w, cx| put(s, &mut kept, At::Done, w, cx))?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| s.face_answer(cx))?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| {
                let (free, end) = (s.area().free, s.answer_bounds(cx));
                s.canvas.update(cx, |canvas, cx| {
                    let now = canvas.camera();
                    let shown = now.project(end.unwrap_or_default(), s.area().view);
                    let by = (shown.end().x - free.end().x + 24.) / now.zoom();
                    let to = Camera::new(now.center + Point::new(by, 0.), now.zoom());
                    canvas.glide(to, cx);
                });
            })?;
            shots.rest()?;
            shots.take(&format!("{}-end", kept.name))?;
        }
        // With the pointer at "x,y" of the window, pressed there with "x,y!".
        if state == "hand" {
            shots
                .bench
                .update(|s, w, cx| put(s, &mut kept, At::Done, w, cx))?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| s.face_answer(cx))?;
            shots.rest()?;
            shots.bench.update(|s, _, cx| give(s, &kept, cx))?;
            shots.rest()?;
            hand(shots, &std::env::var("ZEPHIUM_HAND").unwrap_or_default())?;
            shots.take(&format!("{}-hand", kept.name))?;
        }
        if state == "comes" {
            comes(shots, &mut kept)?;
        }
        if state == "fills" {
            fills(shots, &dir, &mut kept)?;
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
