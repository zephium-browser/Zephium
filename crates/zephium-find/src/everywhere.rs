//! What the words lead to for one who types them over any app. The person's
//! own things come first, then their apps, the pages they know, their files,
//! and what Zephium can do; what they picked before for these words comes before
//! all but a thing that is called exactly that.

use zephium_search::{Action, Suggestion};

use crate::fit::{self, fold, Sure, Typed, BEGINS};
use crate::list::{Found, Sources, What};
use crate::pages;
use crate::steady::BETTER;
use crate::words::{self, Meant, Reader};
use crate::Thing;

/// What the words lead to, in one order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub rows: Vec<Found>,
    /// Where the web is searched for the words, if it isn't a row.
    pub web: Option<String>,
}

fn plain(what: What, name: impl Into<String>, detail: impl Into<String>) -> Found {
    Found {
        what,
        name: name.into(),
        detail: detail.into(),
        tag: None,
        url: None,
        key: None,
        score: f32::MAX,
        goes: false,
        leads: true,
    }
}

/// So few letters begin a name. Anything else that has them is an accident.
const FEW: usize = 2;
/// What was picked for the very same words comes before all that fits.
pub(crate) const PICKED: f32 = 1000.;

pub(crate) fn few(typed: &Typed) -> bool {
    typed.plain.chars().count() <= FEW
}

/// Whether the words can mean this at all. One of our own commands is only
/// meant by its own words.
fn meant(thing: &Thing, fit: f32, typed: &Typed) -> bool {
    let lately = || thing.worth > APP && fit >= BEGINS;
    match thing.what {
        What::Command(_) => !few(typed) && fit >= BEGINS,
        What::App(_) if few(typed) => thing.begins(typed) || lately(),
        _ => !few(typed) || thing.begins(typed),
    }
}

/// How much a kind of thing counts, on top of how well its name fits (at
/// most 100). A whole word of one's own things, or the most of one, says more
/// than an app's name; its first letters say less.
fn worth(thing: &Thing, fit: f32, sure: Sure) -> f32 {
    match thing.what {
        What::Workspace(_) | What::Note(_) | What::Task(_) | What::Workflow(_) => {
            let sure = match sure {
                Sure::Whole => 110.,
                Sure::Begun => 95.,
                Sure::No => 55.,
            };
            // The shorter name is more of what was typed.
            fit + sure + thing.worth * 0.1 - (thing.name.len() as f32 * 0.1).min(8.)
        }
        What::App(_) | What::Own(_) => {
            let named = match fit {
                100. => 40.,
                fit if fit >= 82. => 10.,
                _ => 0.,
            };
            fit + 90. + named + (thing.worth - APP).clamp(-24., 12.)
        }
        // Its other names are what people say for it, not what it is called.
        What::Command(_) => fit.min(90.) + if sure > Sure::No { 85. } else { 45. },
        _ => fit.min(82.) + thing.worth * 0.5,
    }
}

/// What an app is worth of which nothing more is known.
pub const APP: f32 = 84.;
/// The most that a page counts for having been read often.
const READ: f32 = 48.;

fn weigh(page: &mut Found, typed: &Typed) -> bool {
    if matches!(page.what, What::Card(..)) {
        let named = Thing::new(page.what.clone(), &*page.name, 0.).sure(typed);
        let well = page.goes || named > Sure::No;
        page.score = page.score.min(130.) + if well { 60. } else { 20. };
        page.leads |= well;
    } else {
        page.score = page.score.min(102. + READ);
    }
    let open = matches!(page.what, What::Card(..));
    page.goes || open || !few(typed) || fold(&page.name).starts_with(&typed.plain)
}

fn found(words: &str, sources: &Sources, many: usize) -> Vec<Found> {
    let typed = Typed::new(words);
    let worth = |thing: &Thing, fit: f32, sure: Sure| {
        meant(thing, fit, &typed).then(|| worth(thing, fit, sure))
    };
    // "turn off blocking" is about a command that can be turned, and nothing
    // else: the rest of the words say which.
    if let Some((on, rest)) = words::turned(words) {
        let mut turned = sources.ranked(rest, many, |t, fit, sure| worth(t, fit, sure), weigh);
        turned.retain(|row| matches!(row.what, What::Command(id) if sources.turns(id)));
        for row in &mut turned {
            if let What::Command(id) = row.what {
                row.what = What::Turn(id, on);
                row.leads = true;
            }
        }
        if !turned.is_empty() {
            let more = sources.ranked(words, many, worth, weigh);
            let new = |row: &Found| !turned.iter().any(|t| t.key == row.key);
            let more: Vec<_> = more.into_iter().filter(new).collect();
            turned.extend(more);
            return turned;
        }
    }
    let mut rows = sources.ranked(words, many, worth, weigh);
    // What was picked for these words before is what they mean, unless
    // something is called exactly that.
    let leaning = sources.leaning(words);
    if let Some(leaning) = &leaning {
        for row in &mut rows {
            let key = row.key.as_deref();
            let at = leaning.meant.iter().position(|meant| Some(*meant) == key);
            if is_called(row, &typed) {
                row.score += PICKED * 2.;
            } else if let Some(at) = at {
                row.score += PICKED + (100 - at.min(100)) as f32;
            }
        }
        rows.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    let mut rows = crate::files::last(rows);
    let used = |row: &Found| {
        let used = leaning.as_ref().zip(row.key.as_deref());
        used.is_some_and(|(leaning, key)| leaning.used.contains(&key))
    };
    commands_below(&mut rows, &typed, sources, used);
    sources.beside(rows)
}

/// One of the things somebody means by its whole name.
fn is_called(row: &Found, typed: &Typed) -> bool {
    let named = matches!(
        row.what,
        What::App(_)
            | What::Own(_)
            | What::Workspace(_)
            | What::Note(_)
            | What::Task(_)
            | What::Workflow(_)
            | What::Command(_)
    );
    named && fold(&row.name) == typed.plain
}

/// How much of a name the words are.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Part {
    None,
    Word,
    Beginning,
    Whole,
}

fn part(name: &str, typed: &Typed) -> Part {
    if name == typed.plain {
        Part::Whole
    } else if name.starts_with(&typed.plain) {
        Part::Beginning
    } else if fit::name(&typed.plain, name).is_some_and(|fit| fit >= BEGINS) {
        Part::Word
    } else {
        Part::None
    }
}

/// What can be done stands below every app, page and file that has the words
/// as well. Only what they did before for these words doesn't, and what is
/// called exactly that only stands below an own thing of the same name.
fn commands_below(
    rows: &mut Vec<Found>,
    typed: &Typed,
    sources: &Sources,
    used: impl Fn(&Found) -> bool,
) {
    // From the last one up, so that they keep their order among each other.
    for at in (0..rows.len()).rev() {
        let row = &rows[at];
        if !matches!(row.what, What::Command(_)) || used(row) {
            continue;
        }
        let called = is_called(row, typed);
        let names = sources
            .names(&row.what)
            .iter()
            .map(|name| part(name, typed));
        let own = names.fold(
            Part::None,
            |most, part| if part > most { part } else { most },
        );
        // A file nobody opened of late is in nobody's way.
        let counts = |other: &&Found| {
            !matches!(other.what, What::Command(_))
                && other.leads
                && (!called || is_called(other, typed))
                && (!matches!(other.what, What::File(_)) || sources.worth(&other.what) > 0.)
                && part(&fold(&other.name), typed) >= own
        };
        let Some(below) = rows
            .iter()
            .rposition(|other| counts(&other))
            .filter(|i| *i > at)
        else {
            continue;
        };
        let mut row = rows.remove(at);
        row.score = row.score.min(rows[below - 1].score - BETTER - 1.);
        rows.insert(below, row);
    }
}

/// Everything the words lead to, for one who types them over any app.
pub fn everywhere(input: &str, reader: &Reader, sources: &Sources, many: usize) -> List {
    let words = input.trim();
    if words.is_empty() || words.len() > 4096 {
        return List::default();
    }
    let sites = reader.sites(input).unwrap_or_default();
    let web = reader.web(words);
    if let Some(meant) = reader.meant(input, &sites) {
        let row = match meant {
            Meant::Address(url) => {
                let mut rows = sources.own(words, many.min(6));
                let address = pages::address(&url);
                let there = rows
                    .iter()
                    .position(|r| Some(&r.detail) == address.as_ref());
                let row = there.map(|at| rows.remove(at)).unwrap_or_else(|| Found {
                    url: Some(url.clone()),
                    ..plain(
                        What::Page(url),
                        address.unwrap_or_else(|| words.to_owned()),
                        "Open page",
                    )
                });
                rows.insert(0, row);
                return List { rows, web };
            }
            Meant::Site { url, name, words } => {
                let (name, detail) = if words.is_empty() {
                    (format!("Open {name}"), "Type to search this site".into())
                } else {
                    (format!("Search {name}"), words)
                };
                Found {
                    url: Some(url.clone()),
                    ..plain(What::Site(url), name, detail)
                }
            }
            Meant::Answer(answer) => {
                let quick = answer.quick(words);
                let (name, detail) = (quick.value.clone(), quick.label.clone());
                plain(What::Answer(Box::new(quick)), name, detail)
            }
            Meant::Focus(minutes) => plain(
                What::Focus(minutes),
                format!("Focus for {minutes} minutes"),
                "",
            ),
            Meant::Task(title) => plain(What::NewTask(title.clone()), title, "New task"),
        };
        return List {
            rows: vec![row],
            web,
        };
    }
    if reader.refuses(input) {
        return List::default();
    }
    let mut rows = found(words, sources, many);
    let site = words::site(&sites);
    // A site they have never been to doesn't come before what is theirs.
    let alone = rows.is_empty();
    // One or two letters don't bring it at all while anything of theirs fits.
    let short = few(&Typed::new(words));
    for site in sites.iter().filter(|_| alone || !short) {
        add_site(site, alone, &mut rows);
    }
    // A site named first and searched with the rest comes after the search
    // of everything.
    if let Some(Meant::Site { url, name, words }) = site
        && !words.is_empty()
    {
        rows.insert(
            0,
            Found {
                url: Some(url.clone()),
                leads: false,
                ..plain(What::Site(url), format!("Search {name}"), words)
            },
        );
    }
    if let Some(given) = sources.given(words) {
        rows.retain(|row| row.key != given.key);
        rows.insert(
            0,
            Found {
                score: f32::MAX,
                ..given
            },
        );
    }
    let leads = rows.first().is_some_and(|r| r.leads);
    match web {
        Some(url) if !leads => {
            let search = What::Search {
                url,
                words: words.to_owned(),
            };
            rows.insert(0, plain(search, words, "Search the web"));
            rows.truncate(many);
            List { rows, web: None }
        }
        web => {
            rows.truncate(many);
            List { rows, web }
        }
    }
}

fn add_site(site: &Suggestion, alone: bool, rows: &mut Vec<Found>) {
    let (Action::Address(url), None) = (&site.action, &site.shortcut_query) else {
        return;
    };
    // Return opens what one uses there, and searches a name.
    let alone = alone && zephium_search::used_for(url).is_some();
    let url = url.to_string();
    let Some(address) = pages::address(&url) else {
        return;
    };
    let known = |r: &Found| r.url.is_some() && r.detail.split(['/', '?']).next() == Some(&address);
    if rows.iter().any(known) {
        return;
    }
    rows.push(Found {
        what: What::Site(url.clone()),
        name: site.title.clone(),
        detail: address.clone(),
        tag: site.kind.map(Into::into),
        key: Some(format!("page:{address}")),
        url: Some(url),
        score: 0.,
        goes: alone,
        leads: alone,
    });
}
