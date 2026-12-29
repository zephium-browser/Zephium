//! What the conversation is told: the runs of this workspace, and of each
//! what is worth saying beside the canvas or a page.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, SharedString};
use zephium_host::cards::runs::{self as runs, Activity, RunView, Section, Span, Stands};
use zephium_host::product as p;
use zephium_ui::sign::Sign;

use super::dialogue::{Came, Did, Fault, Listed};
use crate::media;
use crate::model::{CardId, ResourceId};
use crate::shell::answer::{self, AnswerView, Remedy, RunIntent};
use crate::shell::connect::agent::{doing, said_of};
use crate::shell::status::RunLine;
use crate::shell::Shell;

/// So many steps say how it went.
const STEPS: usize = 40;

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

/// The run each question and each answer on the canvas belongs to.
fn answers(cards: &Cards) -> HashMap<CardId, ResourceId> {
    let of = |card: &p::Card| {
        if let p::CardKind::AgentSession(run) = card.kind {
            return Some((card.id, run));
        }
        let (p::CardKind::Answer(_), p::Origin::Agent(session)) = (&card.kind, card.origin) else {
            return None;
        };
        match cards.get(&session)?.kind {
            p::CardKind::AgentSession(run) => Some((card.id, run)),
            _ => None,
        }
    };
    cards.values().filter_map(of).collect()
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
        let answers = answers(&state.canvas.run_cards);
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
                after: self.goes_on_from(run, card, &answers),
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

    /// The run this was asked after, or whose answer was at hand then: this
    /// goes on from it.
    fn goes_on_from(
        &self,
        run: ResourceId,
        card: &p::Card,
        answers: &HashMap<CardId, ResourceId>,
    ) -> Option<ResourceId> {
        let tasks = &self.store.state.attention.tasks;
        let with = tasks.get(&run).map(|(task, _)| task.context.cards.iter());
        let with = with.into_iter().flatten().copied();
        let from = match card.origin {
            p::Origin::Card(id) => Some(id),
            _ => None,
        };
        let of = |id: CardId| answers.get(&id).copied();
        with.chain(from)
            .filter_map(of)
            .filter(|of| *of != run && !self.works_outside(*of))
            .max()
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
        let lies = (!aside).then(|| match row.waits_for() {
            Some(_) => Some("It asks you something on the canvas"),
            _ => view.as_ref().map(|_| "On the canvas"),
        });
        let lies = lies.flatten().map(|words| self.tr(words).into());
        let asks = row.asks.clone().filter(|_| aside);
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
            short,
            lies,
            streaming: match aside {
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

    /// What it is at. That it writes is seen by the words.
    fn at_now(&self, row: &RunView) -> SharedString {
        match row.permission.is_some() || row.needs_page.is_some() {
            true => said_of(row),
            false => doing(row, &self.store),
        }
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
                did.push(page(&url, title.unwrap_or_default()));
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
