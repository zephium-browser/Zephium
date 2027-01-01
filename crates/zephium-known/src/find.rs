//! How things are looked for. The encyclopedia is asked for all the names in
//! one request and searched for the few it has no page for, then the database
//! for the facts of everything found. It is made to ask little, and to say at
//! once what it has when a source asks to wait.

use futures_util::future::join_all;
use tokio::time::{timeout_at, Instant};
use zephium_core::thing::{Kind, Thing};

use crate::{
    facts::{self, MOST},
    net::{Failed, Net},
    others, places, whose,
    wiki::{self, Candidate, Look, Wanted},
    words, DAY,
};

/// Names looked up in one call; more are left for the next.
const MAX_NAMES: usize = 20;
/// Names searched for one by one, in each language asked.
const PAGE_SEARCHES: usize = 6;
/// Names asked of the other sources in one call.
const SEARCHES: usize = 3;
/// Languages of other countries in which places are looked for in one call.
const THERE: usize = 2;
/// Other languages asked for a photograph of what has only a drawing here.
const PICTURED: usize = 2;
/// Facts give up this long before the whole answer does, so that the rest of
/// it still arrives.
const MARGIN: std::time::Duration = std::time::Duration::from_millis(150);
const THING_KEPT: i64 = 14 * DAY;
const NOTHING_KEPT: i64 = DAY;
/// Where the town list and the encyclopedia mean the same town.
pub(crate) const SAME_TOWN_KM: f64 = 50.0;

pub(crate) struct Answer {
    pub thing: Option<Thing>,
    /// For how many seconds it may be kept; None: it is to be asked again.
    pub kept: Option<i64>,
}

#[derive(Default)]
struct State {
    thing: Option<Thing>,
    settled: bool,
    /// A source that was asked about it did not answer.
    failed: bool,
    /// It was not asked about everywhere, to spare requests.
    skipped: bool,
    /// The thing is told, but not all that could be.
    partial: bool,
    /// Its number where facts are kept.
    item: Option<String>,
}

pub(crate) async fn all(
    net: &Net,
    wanted: &[Wanted],
    language: &str,
    deadline: Instant,
) -> Vec<Answer> {
    let mut states: Vec<State> = wanted.iter().map(|_| State::default()).collect();
    for state in states.iter_mut().skip(MAX_NAMES) {
        state.skipped = true;
    }
    let mut closed = false;
    let mut languages = vec![language];
    if language != "en" {
        languages.push("en");
    }
    let own = languages.len();
    // A place is often only known by its name there.
    for there in wanted.iter().filter_map(|w| w.there) {
        if !languages.contains(&there) && languages.len() < own + THERE {
            languages.push(there);
        }
    }
    'rounds: for (round, language) in languages.into_iter().enumerate() {
        let foreign = round >= own;
        let mut searches = match foreign {
            true => SEARCHES,
            false => PAGE_SEARCHES,
        };
        for searching in [false, true] {
            let mut open: Vec<usize> = (0..wanted.len().min(MAX_NAMES))
                .filter(|&i| !states[i].settled)
                .filter(|&i| !foreign || wanted[i].there == Some(language))
                .collect();
            if open.is_empty() {
                break;
            }
            if net.closed("wikipedia.org") {
                closed = true;
                break 'rounds;
            }
            let looks: Vec<(usize, Result<Look, Failed>)> = if searching {
                // What was not asked there is no reason to ask everywhere again.
                for &i in open.iter().skip(searches).filter(|_| !foreign) {
                    states[i].skipped = true;
                }
                open.truncate(searches);
                searches -= open.len();
                join_all(open.into_iter().map(|i| async move {
                    let search = wiki::search(net, language, &wanted[i], language == "en");
                    (i, timeout_at(deadline, search).await.unwrap_or(Err(Failed)))
                }))
                .await
            } else {
                let batch: Vec<&Wanted> = open.iter().map(|&i| &wanted[i]).collect();
                let titles = wiki::titles(net, language, &batch);
                match timeout_at(deadline, titles).await.unwrap_or(Err(Failed)) {
                    Ok(looks) => open.into_iter().zip(looks.into_iter().map(Ok)).collect(),
                    Err(Failed) => open.into_iter().map(|i| (i, Err(Failed))).collect(),
                }
            };
            let before: Vec<bool> = states.iter().map(|s| s.thing.is_some()).collect();
            settle(net, wanted, &mut states, looks, deadline).await;
            let found = states.iter_mut().zip(before).filter(|(_, had)| !had);
            if foreign {
                // How it looks and where it is needs no language. What is said
                // of it there, they may not read.
                for thing in found.filter_map(|(state, _)| state.thing.as_mut()) {
                    (thing.what, thing.words) = Default::default();
                }
            }
        }
    }
    let closed = closed || net.closed("wikipedia.org");
    if !closed {
        elsewhere(net, wanted, &mut states, deadline).await;
    }
    series(net, wanted, &mut states, deadline).await;
    photographs(net, &mut states, language, deadline).await;
    wanted
        .iter()
        .zip(states)
        .map(|(wanted, state)| answer(wanted, state, closed))
        .collect()
}

/// Takes from what the encyclopedia showed the first that can be meant, with
/// one request for the facts of all of them and one, beside it, for whose
/// their pictures are.
async fn settle(
    net: &Net,
    wanted: &[Wanted],
    states: &mut [State],
    looks: Vec<(usize, Result<Look, Failed>)>,
    deadline: Instant,
) {
    let mut found: Vec<(usize, Vec<Candidate>)> = Vec::new();
    for (i, look) in looks {
        let Ok(look) = look else {
            states[i].failed = true;
            continue;
        };
        // A name of several things, and nothing to say which.
        if look.several && wanted[i].near.is_empty() && !words::tells_apart(wanted[i].kind) {
            states[i].settled = true;
            continue;
        }
        found.push((i, look.candidates));
    }
    let items: Vec<(&str, Kind)> = found
        .iter()
        .flat_map(|(i, candidates)| {
            candidates
                .iter()
                .filter_map(|c| Some((c.item.as_deref()?, wanted[*i].kind)))
        })
        .collect();
    let files: Vec<whose::File> = found
        .iter()
        .flat_map(|(_, candidates)| candidates.iter().filter_map(|c| c.file.clone()))
        .collect();
    let (facts, makers) = tokio::join!(
        timeout_at(deadline - MARGIN, facts::of(net, &items)),
        timeout_at(deadline - MARGIN, whose::of(net, &files)),
    );
    let facts = facts.unwrap_or(Err(Failed));
    let makers = makers.unwrap_or_default();
    for (i, candidates) in found {
        let state = &mut states[i];
        for candidate in candidates {
            let item = candidate.item.as_deref();
            let told = item.and_then(|item| facts.as_ref().ok()?.get(item));
            if candidate.doubtful {
                if facts.is_err() {
                    state.failed = true;
                    continue;
                }
                if !told.is_some_and(|facts| facts.fits(wanted[i].kind)) {
                    continue;
                }
            }
            let mut thing = candidate.thing;
            if let Some(file) = candidate.file {
                let maker = makers.get(&file).cloned();
                state.partial |= maker.is_none();
                thing.shown_by = vec![maker.unwrap_or_else(|| file.unnamed())];
            }
            if let Some(item) = item {
                match told {
                    Some(facts) => facts.tell(item, &mut thing),
                    None => state.partial |= facts.is_err(),
                }
            }
            state.item = item.map(str::to_owned);
            state.thing = Some(thing);
            state.settled = true;
            break;
        }
    }
}

/// What the encyclopedia has nothing on may be a package or a series.
async fn elsewhere(net: &Net, wanted: &[Wanted], states: &mut [State], deadline: Instant) {
    let open: Vec<usize> = (0..wanted.len())
        .filter(|&i| !states[i].settled && !states[i].skipped)
        .filter(|&i| matches!(wanted[i].kind, Kind::Program | Kind::Film))
        .collect();
    for &i in open.iter().skip(SEARCHES) {
        states[i].skipped = true;
    }
    let asked = open.into_iter().take(SEARCHES).map(|i| async move {
        let wanted = &wanted[i];
        let find = others::find(net, &wanted.name, wanted.kind, &wanted.near);
        (i, timeout_at(deadline, find).await.unwrap_or(Err(Failed)))
    });
    for (i, other) in join_all(asked).await {
        match other {
            Ok(Some(thing)) => (states[i].thing, states[i].settled) = (Some(thing), true),
            Ok(None) => {}
            Err(Failed) => states[i].failed = true,
        }
    }
}

/// A series the encyclopedia told of has a rating and more facts elsewhere.
async fn series(net: &Net, wanted: &[Wanted], states: &mut [State], deadline: Instant) {
    let shows: Vec<usize> = (0..wanted.len())
        .filter(|&i| wanted[i].kind == Kind::Film)
        .filter(|&i| {
            states[i]
                .thing
                .as_ref()
                .is_some_and(|t| !t.words.is_empty() && words::series(&t.what))
        })
        .collect();
    for &i in shows.iter().skip(SEARCHES) {
        states[i].partial = true;
    }
    let asked = shows.into_iter().take(SEARCHES).filter_map(|i| {
        let known = states[i].thing.clone()?;
        let name = &wanted[i].name;
        Some(async move {
            let show = others::series(net, name, Some(&known));
            (
                i,
                timeout_at(deadline - MARGIN, show)
                    .await
                    .unwrap_or(Err(Failed)),
            )
        })
    });
    for (i, show) in join_all(asked).await {
        match (show, &mut states[i].thing) {
            (Ok(Some(more)), Some(thing)) => {
                thing.learn(more);
                thing.facts.truncate(MOST);
            }
            (Err(Failed), _) => states[i].partial = true,
            _ => {}
        }
    }
}

/// What is made and sold often has only a drawing or a mark in one language and
/// a photograph in another.
async fn photographs(net: &Net, states: &mut [State], language: &str, deadline: Instant) {
    let others = crate::LANGUAGES.into_iter();
    let others = others.filter(|other| *other != language && *other != "en");
    for other in others.take(PICTURED) {
        let bare = |state: &State| {
            let thing = state.thing.as_ref()?;
            let is = thing.kind == Kind::Ware && thing.pictures.is_empty();
            let item = state.item.clone().filter(|_| is)?;
            Some((thing.name.clone(), item))
        };
        let bare: Vec<_> = states.iter().filter_map(bare).collect();
        if bare.is_empty() || net.closed("wikipedia.org") {
            return;
        }
        let asked = wiki::pictured(net, other, &bare);
        let Ok(Ok(found)) = timeout_at(deadline - MARGIN, asked).await else {
            return;
        };
        let files: Vec<whose::File> = found.values().map(|(_, file)| file.clone()).collect();
        let makers = timeout_at(deadline, whose::of(net, &files)).await;
        let makers = makers.unwrap_or_default();
        for state in states.iter_mut() {
            let item = state.item.as_ref().and_then(|item| found.get(item));
            let (Some((picture, file)), Some(thing)) = (item, &mut state.thing) else {
                continue;
            };
            if !thing.pictures.is_empty() {
                continue;
            }
            let maker = makers.get(file).cloned();
            state.partial |= maker.is_none();
            thing.pictures = vec![picture.clone()];
            thing.shown_by = vec![maker.unwrap_or_else(|| file.unnamed())];
        }
    }
}

fn answer(wanted: &Wanted, state: State, closed: bool) -> Answer {
    let State {
        mut thing,
        settled,
        failed,
        skipped,
        partial,
        ..
    } = state;
    if let Some(thing) = &mut thing
        && wanted.kind == Kind::Place
    {
        town(wanted, thing);
    }
    let kept = match &thing {
        Some(_) if failed || skipped || partial => Some(NOTHING_KEPT),
        Some(_) => Some(THING_KEPT),
        // "Nobody knows" is only true where everybody was asked.
        None => (!failed && !skipped && (settled || !closed)).then_some(NOTHING_KEPT),
    };
    Answer { thing, kept }
}

/// A town of the list stands where the list says.
fn town(wanted: &Wanted, thing: &mut Thing) {
    let in_country = places::is_country(&wanted.near);
    let listed = [&thing.name, &wanted.name].into_iter().find_map(|name| {
        if in_country {
            places::place(&format!("{name}, {}", wanted.near))
        } else {
            places::place(name)
        }
    });
    let Some(listed) = listed else {
        return;
    };
    let listed = (listed.lat, listed.lon);
    let same = match thing.at {
        Some(at) => places::kilometres(at, listed) < SAME_TOWN_KM,
        None => words::town(&thing.what),
    };
    if same {
        thing.at = Some(listed);
    }
}
