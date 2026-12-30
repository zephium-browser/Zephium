//! What the conversation is told: the runs of this workspace, and of each
//! what is worth saying beside the canvas or a page.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, SharedString};
use zephium_host::cards::runs::own::{self, Do, Is, Receipt};
use zephium_host::cards::runs::{self as runs, Activity, Asks, RunView, Section, Span, Stands};
use zephium_host::product as p;
use zephium_ui::sign::Sign;

use super::dialogue::{Came, Did, Fault, Listed, Made, Read};
use crate::media;
use crate::model::{CardId, ResourceId};
use crate::shell::answer::{self, AnswerView, Remedy, RunIntent};
use crate::shell::connect::agent::{doing, said_of};
use crate::shell::places::TaskState;
use crate::shell::status::RunLine;
use crate::shell::Shell;

/// So many steps say how it went.
const STEPS: usize = 40;
/// So many of what it did something with are named.
const TITLES: usize = 6;

type Cards = indexmap::IndexMap<CardId, p::Card>;

/// What there is to tell, to see at once that nothing of it changed.
#[derive(Clone)]
pub(in crate::shell) struct Seen {
    /// Held, so that no other can come to lie where it lay.
    cards: Arc<Cards>,
    revision: u64,
    page: Option<CardId>,
    current: Option<ResourceId>,
    starts: bool,
    said: SharedString,
    notes: usize,
    fault: Option<(SharedString, usize)>,
    sample: bool,
}

impl PartialEq for Seen {
    fn eq(&self, o: &Self) -> bool {
        let seen = |s: &Self| (s.revision, s.page, s.current, s.starts, s.notes, s.sample);
        let words = |s: &Self| (s.said.clone(), s.fault.clone());
        Arc::ptr_eq(&self.cards, &o.cards) && seen(self) == seen(o) && words(self) == words(o)
    }
}

/// The whole answer, where it is no more than a sentence or two.
fn brief(view: &AnswerView) -> Option<Section> {
    let layout = view.stands.as_deref()?;
    if !matches!(layout.stands, Stands::Said) || !layout.by.is_empty() {
        return None;
    }
    let mut words = layout.words.first()?.clone();
    for more in &layout.words[1..] {
        words.push(Span::Plain("\n".into()));
        words.extend(more.iter().cloned());
    }
    Some(Section::Text { words })
}

/// What takes a question up again where it stopped.
pub(super) fn goes_on(row: &RunView) -> Option<SharedString> {
    use runs::Error as E;
    use zephium_core::work::model::WorkModelError as M;
    if row.live || row.by.is_some() || row.state.closed() {
        return None;
    }
    match row.error {
        // Nobody knows what came of the last thing it did.
        Some(E::Unknown) => None,
        None | Some(E::Capacity | E::Model(M::ContextTooLong)) => Some("Continue".into()),
        Some(_) => Some("Try again".into()),
    }
}

impl Shell {
    /// Tells the conversation what is new. Called whenever the window is
    /// drawn and whenever words of a run came.
    pub(in crate::shell) fn tell_dialogue(&mut self, cx: &mut Context<Self>) {
        let state = self.store.state.clone();
        let page = self.open_page_id();
        let agent = &self.connected.agent;
        // It is on its way, or it did not get through and still stands here.
        let shows = self.running.as_ref().map(|r| &r.view.asked);
        let unheard = agent.key.is_none() && shows.is_some_and(|asked| **asked == agent.words);
        let starts = agent.start.is_some() || unheard;
        #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
        let sample = self.front.talk.as_ref().and_then(|t| t.sample.clone());
        #[cfg(not(any(test, all(debug_assertions, feature = "check-app"))))]
        let sample: Option<(AnswerView, String)> = None;
        let fault = self.fault();
        let seen = Seen {
            cards: state.canvas.run_cards.clone(),
            revision: state.runs.revision,
            page,
            current: agent.key.map(|key| key.run),
            starts,
            said: match starts {
                true => agent.words.clone().into(),
                false => SharedString::default(),
            },
            notes: self.cards().len(),
            fault: fault.as_ref().map(|f| (f.what.clone(), f.helps.len())),
            sample: sample.is_some(),
        };
        if self.companion.seen.as_ref() == Some(&seen) {
            return;
        }
        let before = self.companion.seen.replace(seen.clone());
        let anew = before
            .as_ref()
            .is_none_or(|b| !Arc::ptr_eq(&b.cards, &seen.cards));
        // Another page numbers what an answer rests on in another way.
        let turned = before.as_ref().is_none_or(|b| b.page != seen.page);
        let mut asked = Vec::new();
        for card in state.canvas.run_cards.values() {
            let p::CardKind::AgentSession(run) = card.kind else {
                continue;
            };
            if self.works_outside(run) {
                continue;
            }
            let page = match card.origin {
                p::Origin::Card(id) if state.canvas.bindings.pages.contains(&id) => Some(id),
                _ => None,
            };
            asked.push(Listed {
                run,
                asked: SharedString::from(card.title.clone()),
                page,
            });
        }
        let now = cx.background_executor().now();
        let known = self.dialogue.read(cx);
        let news: Vec<_> = asked
            .iter()
            .filter_map(|Listed { run, page, .. }| {
                let row = state.runs.entries.get(run)?;
                let page = page.filter(|_| row.beside);
                let same = known.knows(*run, row) && !(turned && page.is_some());
                (!same).then(|| {
                    let about = page.and_then(|page| self.asked_about(page, row));
                    (*run, row.clone(), (about, self.came(row, page)))
                })
            })
            .collect();
        let named = news.iter().flat_map(|(_, _, (_, came))| {
            let read = came.reads.iter().map(|read| read.url.clone());
            let view = came.view.iter().flat_map(|view| &view.sources);
            let made = came.made.iter().flat_map(|made| made.sites.clone());
            let did = came.did.iter().filter_map(|did| did.url.clone());
            read.chain(made)
                .chain(did)
                .chain(view.filter_map(|s| Some(s.url.as_ref()?.to_string())))
        });
        let named = named.collect();
        self.ask_icons(named);
        let kept: Vec<_> = asked
            .iter()
            .filter_map(|Listed { run, .. }| {
                let answer = state.runs.entries.get(run)?.answer?;
                Some((*run, self.kept_note(answer)))
            })
            .collect();
        // Where the run has a card already it is one of those.
        let sending =
            (starts && seen.current.is_none() && !seen.said.is_empty()).then_some(seen.said);
        let ask = self.running.is_some().then_some(seen.current).flatten();
        self.dialogue.update(cx, |dialogue, cx| {
            // First what they said themselves, or its run is taken for one
            // from elsewhere.
            dialogue.stands(ask, sending, fault, cx);
            if anew {
                dialogue.list(asked);
            }
            for (run, row, came) in news {
                dialogue.tell(run, row, came, now);
            }
            for (run, note) in kept {
                dialogue.keep(run, note);
            }
            #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
            if let Some((view, _)) = sample {
                let page = view.sources.iter().find_map(|s| s.card);
                let asked = view.asked.clone();
                let came = Came {
                    aside: true,
                    view: Some(Rc::new(view)),
                    ..Came::default()
                };
                dialogue.pretend(ResourceId::generate(), asked, (page, None), came);
            }
            #[cfg(not(any(test, all(debug_assertions, feature = "check-app"))))]
            let _ = sample;
        });
    }

    /// Why there is no answer to what was asked last, and what helps.
    fn fault(&self) -> Option<Fault> {
        let (what, helps) = match self.run_line()? {
            RunLine::Stopped { id, what } => {
                (what, vec![("Continue".into(), RunIntent::Continue(id))])
            }
            RunLine::Failed { id, what, remedies } => {
                let help = |remedy| match remedy {
                    Remedy::TryAgain => ("Try again".into(), RunIntent::TryAgain(id)),
                    Remedy::Continue => ("Continue".into(), RunIntent::Continue(id)),
                    Remedy::Open(card, name) => (name, RunIntent::Open(card)),
                    Remedy::SetUp => ("Choose a model".into(), RunIntent::SetUp),
                };
                (what, remedies.into_iter().map(help).collect())
            }
            _ => return None,
        };
        Some(Fault { what, helps })
    }

    /// What the page was called when this was asked beside it.
    fn asked_about(&self, page: CardId, row: &RunView) -> Option<SharedString> {
        let read = row.document.as_ref().and_then(|doc| {
            let source = doc.sources.iter().rev().find(|s| s.card == page)?;
            Some(source.page.as_ref()?.1.clone())
        });
        let title = read.or_else(|| self.card(page).map(|c| c.title.clone()))?;
        (!title.trim().is_empty()).then(|| self.called(page, &title).into())
    }

    fn came(&self, row: &RunView, page: Option<CardId>) -> Came {
        let doc = row.document.as_ref();
        let view = row.answer.zip(doc).map(|(card, doc)| {
            let view = self.answer_view(card, doc);
            match page {
                Some(page) => {
                    self.on_page(page, view, |i| doc.sources.get(i).map(|s| s.text.clone()))
                }
                None => view,
            }
        });
        // What was asked on the canvas is answered there, and only there.
        let aside = page.is_some() || row.aside;
        let short = view.as_ref().filter(|_| aside).and_then(brief);
        // It was told to do something, and that stands there. One word more
        // of it says nothing.
        let deeds = !row.did.is_empty() && row.did.iter().all(|did| did.done);
        let word = |words: &str| !words.trim().contains(char::is_whitespace);
        let quiet = deeds && short.as_ref().is_some_and(|s| word(&super::pace::plain(s)));
        let (view, short) = match quiet {
            true => (None, None),
            false => (view, short),
        };
        let lies = (!aside).then(|| match row.waits_for() {
            Some(_) => Some("It asks you something on the canvas"),
            _ => view.as_ref().map(|_| "On the canvas"),
        });
        let lies = lies.flatten().map(|words| self.tr(words).into());
        // What is theirs is asked about where they talk, and nowhere else.
        let here = row.permission.as_deref();
        let here = here.filter(|q| aside && q.effect == runs::Effect::Here);
        let decide = here.is_some();
        let why = here.filter(|q| !q.why.is_empty());
        let why = why.map(|q| q.why.clone().into());
        let asks = match here {
            Some(q) => Some(Asks {
                question: format!("{}?", q.preview),
                answers: vec!["Go ahead".into(), "Leave it".into()],
                said: None,
            }),
            None => row.asks.clone().filter(|_| aside),
        };
        let (did, read) = self.did(row);
        let over = !row.live && row.state != p::TaskState::Done;
        Came {
            aside,
            live: row.live,
            said: row.said.iter().map(SharedString::from).collect(),
            now: match row.live {
                true => self.at_now(row),
                false => SharedString::default(),
            },
            read,
            did,
            reads: match row.live && aside {
                true => self.reads(row),
                false => vec![],
            },
            back: row.did.iter().any(|receipt| receipt.back),
            made: row.did.iter().map(|receipt| self.made(receipt)).collect(),
            decide,
            why,
            quiet,
            short,
            lies,
            streaming: match aside {
                true if deeds && word(&row.streaming) => Arc::default(),
                true => row.streaming.clone(),
                false => Arc::default(),
            },
            asks,
            goes_on: goes_on(row),
            ended: (over || row.error.is_some()).then(|| match row.error {
                Some(_) => said_of(row),
                None => "Stopped".into(),
            }),
            kept: None,
            view: view.map(Rc::new),
        }
    }

    /// What it did with what is theirs: one thing by its own name, several by
    /// how many they are.
    pub(in crate::shell) fn made(&self, did: &Receipt) -> Made {
        let titles = |things: &[own::Thing]| {
            let all: Vec<_> = things.iter().map(|t| t.title.trim()).collect();
            let more = all.len().saturating_sub(TITLES);
            let mut line = all[..all.len() - more].join(", ");
            if more > 0 {
                line.push_str(&format!(" and {more} more"));
            }
            SharedString::from(line)
        };
        let says = SharedString::from(did.says.clone());
        // What they were put into goes first.
        let first = did.things.first();
        let into = matches!(did.does, Some(Do::Move | Do::Workspace));
        let task = |thing: &own::Thing| matches!(thing.is, Some(Is::Task(_)));
        let dated = did.things.len() == 1 && first.is_some_and(|t| task(t) && !t.facts.is_empty());
        let (name, line, one) = match did.things.as_slice() {
            [] => (says.clone(), None, None),
            [one] => {
                let words = answer::short(one.text.trim(), 200);
                // When a task is due stands under it, so that its name has room.
                let words = match dated {
                    true => format!("{}\n{words}", one.facts).trim_end().to_owned(),
                    false => words,
                };
                let line = Some(words).filter(|line| !line.is_empty());
                (one.title.clone().into(), line.map(Into::into), Some(one))
            }
            [to, rest @ ..] if into => (to.title.clone().into(), Some(titles(rest)), Some(to)),
            all => (says.clone(), Some(titles(all)), None),
        };
        let end = match (did.undone, one) {
            (true, _) => "Taken back".into(),
            (_, None) => SharedString::default(),
            (_, Some(one)) if one.facts.is_empty() => says,
            (_, Some(_)) if dated => SharedString::default(),
            (_, Some(one)) => one.facts.clone().into(),
        };
        let task = |id: &ResourceId| Some(self.places_task(*id)?.state == TaskState::Done);
        let done = one.and_then(|one| match &one.is {
            Some(Is::Task(id)) if !did.gone => {
                Some(task(id).unwrap_or(did.does == Some(Do::Finish) && !did.undone))
            }
            _ => None,
        });
        let made = matches!(
            did.does,
            Some(Do::Task | Do::Note | Do::Workspace | Do::Bookmark | Do::Ask)
        );
        // Taken back, what was gone is there, and what was made is not.
        let gone = !did.done || if did.undone { made } else { did.gone };
        let here = self.workspace();
        let sites = did.things.iter().filter_map(|t| match &t.is {
            Some(Is::Card(_, card)) => t.url.clone().or_else(|| self.card_url(*card)),
            Some(Is::Page(url) | Is::Bookmark(_, url)) => Some(url.clone()),
            _ => None,
        });
        Made {
            sign: match (did.does, first.and_then(|thing| thing.is.as_ref())) {
                _ if !did.done => Sign::Info,
                (Some(Do::ForgetHistory), _) => Sign::Clock,
                (Some(Do::Focus), _) => Sign::Clock,
                (Some(Do::Undo), _) => Sign::Return,
                (_, Some(Is::Workspace(_))) => Sign::Canvas,
                (_, Some(Is::Task(_) | Is::Project(_))) => Sign::Done,
                (_, Some(Is::Note(_))) => Sign::Note,
                (_, Some(Is::Bookmark(..))) => Sign::Bookmark,
                (_, Some(Is::Folder(_))) => Sign::Folder,
                (_, Some(Is::Download(_))) => Sign::Download,
                (_, Some(Is::Agent(_))) => Sign::Agent,
                (_, Some(Is::Setting(_))) => Sign::Settings,
                _ => Sign::Page,
            },
            sites: match into {
                true => vec![],
                false => sites.take(3).collect(),
            },
            to: one.and_then(|one| one.is.clone()),
            card: one.and_then(|one| match one.is {
                Some(Is::Card(room, card)) if Some(room) == here && !gone => Some(card),
                Some(Is::Note(note)) if !gone => self.note_here(note),
                _ => None,
            }),
            name,
            line,
            end,
            done,
            gone,
        }
    }

    /// What it is at. That it writes is seen by the words.
    fn at_now(&self, row: &RunView) -> SharedString {
        match row.permission.is_some() || row.needs_page.is_some() {
            true => said_of(row),
            false => doing(row, &self.store),
        }
    }

    /// The pages it is at, the latest first, with the words it takes.
    fn reads(&self, row: &RunView) -> Vec<Read> {
        let read = |url: &str, title: &str, words: &str| {
            let site = SharedString::from(media::site_name(url)?);
            Some(Read {
                url: url.to_owned(),
                title: match zephium_core::item::title_without_site(
                    title.trim(),
                    media::site(url).as_deref().unwrap_or_default(),
                ) {
                    "" => site.clone(),
                    title => title.to_owned().into(),
                },
                site,
                words: answer::short(words.trim(), 400).into(),
            })
        };
        let mut reads: Vec<Read> = (row.findings.iter().rev())
            .filter_map(|(url, (_, title, words))| read(url, title, words))
            .collect();
        for step in row.activity.iter().rev() {
            let (Activity::Read(card, ..) | Activity::Visited(card)) = step else {
                continue;
            };
            let Some(url) = self.card_url(*card) else {
                continue;
            };
            if !reads.iter().any(|r| r.url == url) {
                let title = self.card(*card).map(|c| c.title.as_str());
                reads.extend(read(&url, title.unwrap_or_default(), ""));
            }
        }
        reads.truncate(4);
        reads
    }

    /// What it did on the way, and in a few words how much that was.
    fn did(&self, row: &RunView) -> (Vec<Did>, SharedString) {
        let mut did: Vec<Did> = Vec::new();
        for step in &row.activity {
            let Activity::Search(id) = step else { continue };
            if let Some(subject) = self.store.search_results(*id) {
                did.push(Did {
                    sign: Sign::Search,
                    words: subject.request().query.clone().into(),
                    url: None,
                    given: false,
                });
            }
        }
        let searched = did.len();
        let page = |url: &str, title: &str| Did {
            sign: Sign::Page,
            words: match title.trim().is_empty() {
                true => media::site_name(url).unwrap_or_default().into(),
                false => title.trim().to_owned().into(),
            },
            url: Some(url.to_owned()),
            given: false,
        };
        for (url, (_, title, _)) in &row.findings {
            did.push(page(url, title));
        }
        for step in &row.activity {
            let (Activity::Read(card, ..) | Activity::Visited(card)) = step else {
                continue;
            };
            let Some(url) = self.card_url(*card) else {
                continue;
            };
            if !did.iter().any(|d| d.url.as_ref() == Some(&url)) {
                let title = self.card(*card).map(|c| c.title.as_str());
                let own = |a: &Activity| match a {
                    Activity::Opened(id) | Activity::Visited(id) => id == card,
                    _ => false,
                };
                did.push(Did {
                    given: !row.activity.iter().any(own),
                    ..page(&url, title.unwrap_or_default())
                });
            }
        }
        did.retain(|d| !d.words.is_empty());
        let read = did.len().saturating_sub(searched);
        did.truncate(STEPS);
        let words = match (read, searched) {
            (0, 0) => SharedString::default(),
            (0, 1) => "Searched once".into(),
            (0, n) => format!("Searched {n} times").into(),
            (1, _) => "Read 1 page".into(),
            (n, _) => format!("Read {n} pages").into(),
        };
        (did, words)
    }

    /// The answer with its places on this page numbered in the order they are
    /// relied on.
    fn on_page(
        &self,
        page: CardId,
        mut view: AnswerView,
        passage: impl Fn(usize) -> Option<String>,
    ) -> AnswerView {
        let mut order = Vec::new();
        for n in view.blocks.iter().flat_map(answer::Block::citations) {
            if !order.contains(&n) {
                order.push(n);
            }
        }
        for (at, n) in order.into_iter().enumerate() {
            let i = usize::from(n).wrapping_sub(1);
            let Some(s) = view.sources.get_mut(i) else {
                continue;
            };
            let Some(quote) = passage(i).filter(|_| s.card == Some(page)) else {
                continue;
            };
            s.site = (at + 1).to_string().into();
            s.title = answer::short(&quote, 180).into();
            s.icon = None;
        }
        view
    }

    /// The key of a run of this workspace.
    pub(in crate::shell) fn run_key(&self, run: ResourceId) -> Option<runs::Key> {
        let scope = self.store.state.canvas.scope;
        Some(runs::Key {
            profile: scope.profile,
            space: scope.space,
            workspace: scope.workspace?,
            run,
        })
    }
}
