use super::*;
use runs::{Activity, RunAsk};
use std::sync::Arc;
use zephium_host::cards::runs as core;
use zephium_host::contract::{Outcome, Refusal, Ticket};

#[derive(Default)]
pub(in crate::shell) struct Agent {
    pub(in crate::shell) key: Option<runs::Key>,
    pub(in crate::shell) answer: Option<p::CardId>,
    pub(in crate::shell) document: Option<Arc<runs::Document>>,
    pub(in crate::shell) live: bool,
    pub(in crate::shell) permission: Option<p::ResourceId>,
    pub(in crate::shell) start: Option<Ticket>,
    pub(in crate::shell) edit: Option<Ticket>,
    pub(in crate::shell) load: Option<Ticket>,
    pub(in crate::shell) projected: Option<Arc<runs::RunView>>,
    /// The page of the run the view last went to.
    shown: Option<CardId>,
    words: String,
    serial: u64,
    stop_after_start: Option<bool>,
    /// Sites whose icons were asked for.
    icons: std::collections::HashSet<String>,
    pub(in crate::shell) done: bool,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) script: Option<runs::replay::Scripted>,
}

fn project(block: &runs::Block, output: &runs::Output) -> Option<answer::Block> {
    use answer::{InputKind, Part};
    use core::{Input, Output as O, Part as P};
    let part = match (&block.part, output) {
        (
            P::Text {
                title,
                text,
                sources,
                cases,
                values,
            },
            out,
        ) => {
            let (case, numbers) = match out {
                O::Lead { case, values } => (*case, values.as_slice()),
                _ => (0, &[][..]),
            };
            let (title, text) = case
                .checked_sub(1)
                .and_then(|i| cases.get(i))
                .map_or((title, text), |c| {
                    (if c.title.is_empty() { title } else { &c.title }, &c.text)
                });
            let fill = |words: &str| {
                let mut words = plain(words);
                for (i, (n, v)) in numbers.iter().zip(values).enumerate() {
                    words = words.replace(&format!("{{{}}}", i + 1), &answer::amount(*n, &v.unit));
                }
                words
            };
            Part::Text {
                title: fill(title).into(),
                text: fill(text).into(),
                sources: sources.clone(),
                live: !cases.is_empty() || !values.is_empty(),
            }
        }
        (P::Figures { items }, O::Figures(values)) => Part::Figures {
            items: items
                .iter()
                .zip(values)
                .map(|(f, v)| {
                    let (shown, source) = match (&f.fact, &f.amount, v) {
                        (Some(fact), _, _) => (fact.text.clone(), Some(fact.source)),
                        (None, Some(a), Some(n)) => (answer::amount(*n, &a.unit), None),
                        _ => (String::new(), None),
                    };
                    (f.label.clone().into(), shown.into(), source)
                })
                .collect(),
        },
        (
            P::Diagram {
                title,
                nodes,
                edges,
            },
            _,
        ) => Part::Diagram {
            title: title.clone().into(),
            nodes: nodes
                .iter()
                .map(|n| answer::Node {
                    label: n.label.clone().into(),
                    note: n.note.clone().into(),
                    source: n.source,
                })
                .collect(),
            edges: edges
                .iter()
                .filter_map(|e| {
                    let at = |id: &str| nodes.iter().position(|n| n.id == id);
                    Some((at(&e.from)?, at(&e.to)?, e.label.clone().into()))
                })
                .collect(),
        },
        (P::Excerpt { quote }, _) => Part::Excerpt {
            source: quote.source,
            quote: quote.text.clone().into(),
        },
        (P::Image { source, alt }, _) => Part::Image {
            source: *source,
            alt: alt.clone().into(),
            picture: None,
        },
        (
            P::Plan {
                title,
                days,
                items,
                tasks,
            },
            _,
        ) => Part::Plan {
            title: title.clone().into(),
            days: *days,
            items: items
                .iter()
                .map(|f| (plain(&f.text).into(), f.source))
                .collect(),
            tasks: *tasks,
        },
        (P::Control { label, input, .. }, O::Control(value)) => Part::Control {
            label: label.clone().into(),
            value: *value,
            input: match input {
                Input::Choice(v) => InputKind::Choice(v.iter().cloned().map(Into::into).collect()),
                Input::Number { min, max } => InputKind::Number {
                    min: *min,
                    max: *max,
                },
                Input::Range { min, max, step } => InputKind::Range {
                    min: *min,
                    max: *max,
                    step: *step,
                },
            },
        },
        (
            P::Table {
                title,
                columns,
                rows,
                units,
                ..
            },
            O::Table(values, pick),
        ) => {
            let mut sources = Vec::new();
            for cell in rows.iter().flatten() {
                match cell {
                    core::Cell::Observed(f) => sources.push(f.source),
                    core::Cell::Calculated(ops) => {
                        sources.extend(ops.iter().filter_map(|op| match op {
                            core::Op::Value { source, .. } | core::Op::Money { source, .. } => {
                                Some(*source)
                            }
                            _ => None,
                        }))
                    }
                    core::Cell::Label(_) => {}
                }
            }
            sources.sort_unstable();
            sources.dedup();
            Part::Table {
                title: title.clone().into(),
                columns: columns.iter().cloned().map(Into::into).collect(),
                rows: values
                    .iter()
                    .zip(rows)
                    .map(|(row, cells)| {
                        row.iter()
                            .zip(cells)
                            .enumerate()
                            .map(|(i, (s, cell))| match cell {
                                core::Cell::Observed(f) => {
                                    answer::Cell::Observed(s.clone().into(), f.source)
                                }
                                core::Cell::Calculated(ops) => answer::Cell::Text(
                                    s.parse::<i64>()
                                        .map(|n| {
                                            answer::amount(
                                                n,
                                                match ops.last() {
                                                    Some(core::Op::Unit(unit)) => unit,
                                                    _ => units.get(i).map_or("", String::as_str),
                                                },
                                            )
                                        })
                                        .unwrap_or_else(|_| s.clone())
                                        .into(),
                                ),
                                core::Cell::Label(_) => answer::Cell::Label(s.clone().into()),
                            })
                            .collect()
                    })
                    .collect(),
                sources,
                pick: *pick,
            }
        }
        (
            P::Chart {
                points,
                unit,
                title,
            },
            O::Chart(values),
        ) => Part::Chart {
            title: title.clone().into(),
            unit: unit.clone().into(),
            points: points
                .iter()
                .zip(values)
                .map(|(p, v)| (p.label.text.clone().into(), p.label.source, *v))
                .collect(),
        },
        (P::Comparison { .. } | P::Shortlist { .. }, O::Comparison { rows, .. }) => {
            let (fields, sources): (Vec<SharedString>, Vec<_>) = match &block.part {
                P::Comparison { fields, options } => (
                    fields.iter().cloned().map(Into::into).collect(),
                    options.iter().map(|o| o.name.source).collect(),
                ),
                P::Shortlist { options, .. } => {
                    let mut fields = vec!["From the page".into()];
                    if options.first()?.price.is_some() {
                        fields.push("Price".into());
                    }
                    (fields, options.iter().map(|o| o.name.source).collect())
                }
                _ => return None,
            };
            Part::Comparison {
                fields,
                options: sources
                    .into_iter()
                    .filter_map(|src| {
                        let (rank, r) = rows
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.name.source == src)?;
                        Some(answer::Candidate {
                            name: r.name.text.clone().into(),
                            source: r.name.source,
                            values: r.values.iter().map(|v| v.text.clone().into()).collect(),
                            rank,
                            eligible: r.eligible,
                        })
                    })
                    .collect(),
            }
        }
        _ => return None,
    };
    Some(answer::Block { id: block.id, part })
}

/// Model text is shown as written words: emphasis marks and inline source
/// numbers are dropped, since the sources row carries the citations.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**").or_else(|| rest.strip_prefix("__")) {
            rest = after;
            continue;
        }
        if c == '['
            && let Some(end) = rest.find(']')
            && end > 1
            && rest[1..end]
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b',' || b == b' ')
        {
            rest = &rest[end + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".")
        .replace(" ,", ",")
        .replace(" ;", ";")
}

impl Shell {
    pub(in crate::shell) fn start_agent(
        &mut self,
        words: String,
        resume: Option<runs::Key>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connected.agent.live
            || self.connected.agent.start.is_some()
            || self.connected.workflow.busy()
        {
            self.field_accepted(false, window, cx);
            return self.notice("Finish the current run first", cx);
        }
        if self.place != Place::Canvas {
            self.go_back(window, cx)
        }
        self.focus_canvas(window, cx);
        let ask = resume.map_or_else(
            || {
                RunAsk::Start(runs::Request {
                    words: words.clone(),
                    selected: vec![],
                    workspace: false,
                    workflows: vec![],
                })
            },
            RunAsk::Continue,
        );
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let ask = if let Some(script) = self.connected.agent.script.clone() {
            RunAsk::Script(script, words.clone(), resume)
        } else {
            ask
        };
        let ticket = self.track(self.store.link.ask(m::Ask::Run(ask)), true, None);
        self.question_serial += 1;
        let a = &mut self.connected.agent;
        a.serial = self.question_serial;
        a.start = Some(ticket);
        a.words = words.clone();
        a.key = resume;
        a.stop_after_start = None;
        a.projected = None;
        a.shown = None;
        self.set_run(
            Some(RunView {
                id: self.question_serial,
                asked: words.into(),
                now: Now::Starting,
                pages: vec![],
            }),
            window,
            cx,
        );
    }
    pub(in crate::shell) fn run_settled(
        &mut self,
        ticket: Ticket,
        result: &Outcome,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = &mut self.connected.agent;
        if agent.start == Some(ticket) {
            agent.start = None;
            let ok = matches!(result, Outcome::Done(_));
            self.field_accepted(ok, w, cx);
            if !ok {
                let now = match result {
                    Outcome::Refused(Refusal::NotSetUp) => Now::NotSetUp,
                    Outcome::Refused(Refusal::Off) => Now::Failed {
                        what: "The agent is turned off. Turn it on in Settings, under Agent."
                            .into(),
                        remedies: Vec::new(),
                    },
                    Outcome::Refused(Refusal::Run(e)) => failure(*e),
                    Outcome::Refused(Refusal::Busy) => failure(runs::Error::Capacity),
                    _ => failure(runs::Error::Stale),
                };
                let a = &self.connected.agent;
                self.set_run(
                    Some(RunView {
                        id: a.serial,
                        asked: a.words.clone().into(),
                        now,
                        pages: vec![],
                    }),
                    w,
                    cx,
                );
                return;
            }
            if let Outcome::Done(done) = result {
                self.connected.agent.key = done.run;
            }
            self.restore_agent(w, cx);
            if let Some(cancel) = self.connected.agent.stop_after_start.take()
                && let Some(k) = self.connected.agent.key
            {
                self.enqueue(m::Ask::Run(if cancel {
                    RunAsk::Stop(k)
                } else {
                    RunAsk::Pause(k)
                }));
            }
        } else if agent.edit == Some(ticket) {
            agent.edit = None;
            self.connected.agent.projected = None;
            self.restore_agent(w, cx);
        } else if agent.load == Some(ticket) {
            agent.load = None;
            if !matches!(result, Outcome::Done(_)) {
                self.notice("Could not read the answer", cx)
            }
        }
    }
    /// A run that stopped at its limit keeps what it read and wrote, and
    /// says so; continuing goes on from there.
    fn stopped_at_limit(&self, error: runs::Error) -> Option<Now> {
        use zephium_core::work::model::WorkModelError as M;
        if !matches!(
            error,
            runs::Error::Capacity | runs::Error::Model(M::ContextTooLong)
        ) {
            return None;
        }
        Some(Now::Failed {
            what: format!("Reached its limit. {}.", self.stopped_words()).into(),
            remedies: vec![answer::Remedy::Continue],
        })
    }
    /// How many pages the run has read.
    fn pages_read(&self) -> usize {
        self.connected
            .agent
            .projected
            .as_ref()
            .map_or(0, |r| r.pages_read())
    }

    /// What a stopped run finished and kept, as the field says it after
    /// its state.
    fn stopped_words(&self) -> String {
        let parts = self
            .connected
            .agent
            .document
            .as_ref()
            .map_or(0, |d| d.answer.blocks().len());
        let read = match self.pages_read() {
            0 => "Nothing read yet".to_string(),
            1 => "Read 1 page".to_string(),
            n => format!("Read {n} pages"),
        };
        let kept = match parts {
            0 => "nothing written yet".to_string(),
            1 => "the first part of the answer is kept".to_string(),
            n => format!("{n} parts of the answer are kept"),
        };
        format!("{read}; {kept}")
    }

    /// The address of a card the run opened.
    pub(super) fn card_url(&self, card: p::CardId) -> Option<String> {
        self.board.borrow().faces.get(&card)?.url.clone()
    }

    pub(super) fn view_agent(&mut self, id: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        if self.connected.agent.live || self.connected.agent.start.is_some() {
            return;
        }
        let scope = self.store.state.canvas.scope;
        let Some(workspace) = scope.workspace else {
            return;
        };
        let key = runs::Key {
            profile: scope.profile,
            space: scope.space,
            workspace,
            run: id,
        };
        let agent = &mut self.connected.agent;
        agent.key = Some(key);
        agent.projected = None;
        agent.shown = None;
        agent.document = None;
        agent.edit = None;
        self.question_serial += 1;
        agent.serial = self.question_serial;
        self.show_answer(None, cx);
        if !self.store.state.runs.entries.contains_key(&id) {
            self.connected.agent.load = Some(self.track(
                self.store.link.ask(m::Ask::Run(RunAsk::Inspect(key))),
                true,
                None,
            ));
        } else {
            self.restore_agent(w, cx)
        }
    }
    /// Keeps the page a run is at live, also when the view is elsewhere. A
    /// page with the person's sign-in is never read unseen, so it is not kept.
    fn keep_needed(&self, cx: &mut Context<Self>) {
        let state = &self.store.state;
        let needed = state
            .runs
            .entries
            .values()
            .rev()
            .filter(|r| r.live)
            .find_map(|r| r.needs_page.or(r.show))
            .filter(|id| state.canvas.bindings.anonymous.contains(id));
        if self.board.borrow().needed != needed {
            self.board.borrow_mut().needed = needed;
            self.canvas.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn restore_agent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.keep_needed(cx);
        if self.connected.agent.start.is_some() {
            return;
        }
        let state = self.store.state.clone();
        let cards = &state.canvas.run_cards;
        let Some(key) = self.connected.agent.key else {
            if self.running.is_none()
                && let Some(id) = state
                    .runs
                    .entries
                    .values()
                    .find(|r| r.live && r.key.scope() == state.canvas.scope)
                    .map(|r| r.key.run)
                    .or_else(|| {
                        cards
                            .values()
                            .filter_map(|c| match c.kind {
                                p::CardKind::AgentSession(id) => Some((c.changed, id)),
                                _ => None,
                            })
                            .max()
                            .map(|v| v.1)
                    })
            {
                self.view_agent(id, w, cx)
            }
            return;
        };
        let Some(row) = state
            .runs
            .entries
            .get(&key.run)
            .filter(|r| r.key == key && key.scope() == state.canvas.scope)
        else {
            return;
        };
        let agent = &mut self.connected.agent;
        let changed = agent
            .projected
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, row));
        let frame_answer = changed
            && row.document.is_some()
            && (agent.document.is_none() || (!agent.done && row.state == p::TaskState::Done));
        if changed {
            agent.projected.replace(row.clone());
            agent.words = row.words.clone();
            agent.live = row.live;
            agent.done = row.state == p::TaskState::Done && row.error.is_none();
            if agent.edit.is_none() {
                agent.document = row.document.clone();
            }
            agent.answer = row.answer;
            let permission = row.permission.as_ref().map(|q| q.id);
            if agent.permission != permission {
                agent.permission = permission;
                self.connected.workflow.waiting = false;
                let view = row.permission.as_ref().and_then(|q| {
                    use flow::Consequence as C;
                    use runs::Effect as E;
                    let kind = match q.effect {
                        E::Send => C::Send,
                        E::Pay => C::Pay,
                        E::Publish => C::Publish,
                        E::Delete => C::Delete,
                        E::Irreversible => C::Irreversible,
                        E::Local => return None,
                    };
                    Some(flow::StopView {
                        command: "".into(),
                        site: media::site_name(&q.target)
                            .unwrap_or_else(|| "this site".into())
                            .into(),
                        target: None,
                        kind,
                        step: q.preview.clone().into(),
                    })
                });
                self.stop_before(view, cx);
            }
            let now = if let Some(e) = row.error {
                self.stopped_at_limit(e).unwrap_or_else(|| failure(e))
            } else if let Some(id) = row.needs_page {
                Now::NeedsPage(id)
            } else if row.live {
                Now::Working(row.status.clone().into())
            } else if row.state == p::TaskState::Done {
                Now::Done(match self.pages_read() {
                    0 => "The answer is on the canvas".into(),
                    1 => "An answer from 1 page".into(),
                    n => format!("An answer from {n} pages").into(),
                })
            } else {
                Now::Stopped(self.stopped_words().into())
            };
            let a = &self.connected.agent;
            if row.state == p::TaskState::Cancelled {
                self.set_run(None, w, cx)
            } else {
                self.set_run(
                    Some(RunView {
                        id: a.serial,
                        asked: row.words.clone().into(),
                        now,
                        pages: row.pages.clone(),
                    }),
                    w,
                    cx,
                );
            }
        }
        // The run may name a page before its card is on the canvas.
        if row.show != self.connected.agent.shown
            && let Some(id) = row.show
            && let Some(card) = self.card(id)
        {
            let at = card.bounds.rect();
            self.connected.agent.shown = Some(id);
            if self.place == Place::Canvas {
                self.follow_card(at, cx)
            }
        }
        let Some(parent) = cards
            .values()
            .find(|c| c.kind == p::CardKind::AgentSession(key.run))
        else {
            return;
        };
        let bounds = parent.bounds;
        let parent = parent.id;
        let answer = cards
            .values()
            .find(|c| {
                c.origin == p::Origin::Agent(parent) && matches!(c.kind, p::CardKind::Answer(_))
            })
            .map(|c| c.id);
        let agent = &self.connected.agent;
        let searches: Vec<answer::Findings> = cards
            .iter()
            .filter_map(|(&id, c)| {
                if c.origin != p::Origin::Agent(parent) || !matches!(c.kind, p::CardKind::Search(_))
                {
                    return None;
                }
                let subject = self.store.search_results(id);
                let fates = row.results.get(&c.id);
                let fate = |url: &str| {
                    fates
                        .and_then(|l| l.iter().find(|(u, _)| u == url))
                        .map_or(answer::Fate::Found, |r| r.1)
                };
                let all: Vec<_> = subject.into_iter().flat_map(|s| s.hits()).collect();
                // Results being read come first, so the card shows the work.
                let mut order: Vec<_> = all.iter().collect();
                order.sort_by_key(|h| fate(h.first.item.url.as_str()) == answer::Fate::Found);
                let media = &self.board.borrow().media;
                let hits: Vec<answer::Hit> = order
                    .into_iter()
                    .take(answer::FINDINGS_HITS)
                    .map(|hit| {
                        let item = &hit.first.item;
                        let url = item.url.as_str();
                        let host = media::site(url);
                        answer::Hit {
                            url: url.to_owned(),
                            key: item.id.clone(),
                            title: item.title.clone().into(),
                            site: media::site_name(url).unwrap_or_default().into(),
                            icon: host.as_deref().and_then(|h| media.site_icon(h)),
                            fate: fate(url),
                        }
                    })
                    .collect();
                let shown_read = hits.iter().filter(|h| h.fate == answer::Fate::Read).count();
                let more = fates
                    .map_or(0, |l| {
                        l.iter().filter(|r| r.1 == answer::Fate::Read).count()
                    })
                    .saturating_sub(shown_read);
                let status = match subject.map(|s| s.hits().len()) {
                    Some(0) => "No results".into(),
                    Some(1) => "1 result".into(),
                    Some(n) => format!("{n} results").into(),
                    None if row.reading == Some(c.id) => "Searching".into(),
                    None => "No results saved".into(),
                };
                Some(answer::Findings {
                    card: id,
                    at: Point::new(c.bounds.x as f32, c.bounds.y as f32),
                    query: c.title.clone().into(),
                    status,
                    hits,
                    more,
                })
            })
            .collect();
        let missing: Vec<String> = searches
            .iter()
            .flat_map(|f: &answer::Findings| &f.hits)
            .filter(|h| h.icon.is_none())
            .map(|h| h.url.clone())
            .collect();
        let pages = self
            .cards()
            .iter()
            .filter(|c| c.origin.parent() == Some(parent))
            .filter(|c| matches!(c.kind, CardKind::Page(_)))
            .map(|c| c.id)
            .collect();
        let question = answer::QuestionCard {
            searches,
            pages,
            at: Point::new(bounds.x as f32, bounds.y as f32),
            words: agent.words.clone().into(),
            plan: row.plan.iter().cloned().map(Into::into).collect(),
            done: agent.done,
        };
        let first = self.answer_layer.read(cx).question.is_none();
        // Once the run is at a page, that is what there is to see.
        if first && agent.live && agent.shown.is_none() && self.place == Place::Canvas {
            self.follow(Rect::new(question.at.x, question.at.y, 360., 240.), 0.8, cx);
        }
        self.answer_layer.update(cx, |l, cx| {
            l.question = Some(question);
            cx.notify()
        });
        self.ask_icons(missing);
        if changed {
            let mut board = self.board.borrow_mut();
            board.runs.clear();
            for step in &row.activity {
                if let Activity::Read(id, ..) | Activity::Used(id, ..) = step {
                    board.runs.insert(*id, (RunState::Done, "Done".into()));
                }
            }
            if row.live
                && let Some(id) = row.reading
            {
                board.runs.insert(id, (RunState::Working, "Reading".into()));
            }
            if let Some(id) = row.needs_page {
                board
                    .runs
                    .insert(id, (RunState::NeedsYou, "Waiting for you".into()));
            }
            drop(board);
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        if answer.is_some() && answer == row.answer {
            self.draw_answer(cx);
            if frame_answer && let Some(rect) = self.answer_head(cx) {
                self.follow(rect, 0.8, cx)
            }
        } else {
            self.show_answer(None, cx)
        }
    }
    /// The answer, or as much of its top as fits when it is tall.
    fn answer_head(&self, cx: &gpui::App) -> Option<Rect> {
        let mut rect = self.answer_bounds(cx)?;
        let room = (self.area().free.size.y / 0.8 - 80.).max(200.);
        rect.size.y = rect.size.y.min(room);
        Some(rect)
    }
    /// Brings the answer into view, as the person asks for it.
    fn frame_answer(&mut self, cx: &mut Context<Self>) {
        if let Some(rect) = self.answer_head(cx) {
            self.look_near(rect, 0.8, cx)
        }
    }
    /// Asks once per site for the icons results and sources are drawn with.
    fn ask_icons(&mut self, urls: Vec<String>) {
        for url in urls {
            let Some(site) = media::site(&url) else {
                continue;
            };
            if self.connected.agent.icons.len() < 256
                && self.board.borrow().media.site_icon(&site).is_none()
                && self.connected.agent.icons.insert(site)
            {
                self.pages.borrow_mut().fetch_icon(&url);
            }
        }
    }
    fn draw_answer(&mut self, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        let Some(card) = agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
        else {
            return;
        };
        let Some(doc) = agent.document.as_ref() else {
            return;
        };
        let sources: Vec<_> = doc
            .sources
            .iter()
            .map(|s| {
                let card = self
                    .store
                    .state
                    .canvas
                    .bindings
                    .cards
                    .contains_key(&s.card)
                    .then_some(s.card);
                let url = s.page.as_ref().map(|(url, _)| url.as_str());
                let host = url.and_then(media::site);
                let site = url
                    .and_then(media::site_name)
                    .unwrap_or_else(|| s.summary());
                // The layer tunes the icon to the appearance it draws on.
                let media = &self.board.borrow().media;
                let live = matches!(s.kind, p::CardKind::Page(_));
                let icon = if live {
                    card.and_then(|id| media.icon(id, host.as_deref()))
                } else {
                    host.as_deref().and_then(|h| media.site_icon(h))
                };
                answer::Source {
                    card,
                    site: site.into(),
                    icon,
                    title: s
                        .page
                        .as_ref()
                        .map(|(_, t)| t.clone())
                        .unwrap_or_else(|| s.summary())
                        .into(),
                    url: s.page.as_ref().map(|(u, _)| u.clone().into()),
                    live,
                }
            })
            .collect();
        let missing: Vec<String> = sources
            .iter()
            .filter(|s: &&answer::Source| s.icon.is_none())
            .filter_map(|s| s.url.as_ref().map(|u| u.to_string()))
            .collect();
        let blocks = doc
            .answer
            .blocks()
            .iter()
            .filter_map(|b| {
                let mut block = project(b, doc.outputs.get(&b.id)?)?;
                if let answer::Part::Image {
                    picture, source, ..
                } = &mut block.part
                {
                    *picture = sources
                        .get(usize::from(*source).checked_sub(1)?)
                        .and_then(|s| self.board.borrow().media.picture(s.card?));
                }
                Some(block)
            })
            .collect();
        let view = answer::AnswerView {
            card,
            asked: doc.request().to_owned().into(),
            blocks,
            sources,
            next: agent.live.then(|| "Working".into()),
        };
        let written = doc
            .answer
            .written_for()
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        let picks = doc
            .outputs
            .iter()
            .filter_map(|(&id, out)| match out {
                runs::Output::Comparison { recommended, .. } => Some((id, *recommended)),
                _ => None,
            })
            .collect();
        self.answer_layer.update(cx, |l, _| {
            l.written = written;
            l.picks = picks;
        });
        self.ask_icons(missing);
        self.show_answer(Some(view), cx)
    }
    pub(super) fn handle_run(&mut self, i: &RunIntent, w: &mut Window, cx: &mut Context<Self>) {
        use RunIntent::*;
        let a = &self.connected.agent;
        let result = match i {
            Stop(0) => return self.stop_workflow(),
            Say { run, text } if *run == a.serial => a.key.map(|k| RunAsk::Steer(k, text.clone())),
            Cancel(id) | Stop(id) if *id == a.serial && a.start.is_some() => {
                self.connected.agent.stop_after_start = Some(matches!(i, Cancel(_)));
                return;
            }
            Cancel(id) if *id == a.serial => a.key.map(RunAsk::Stop),
            Stop(id) if *id == a.serial => a.key.map(RunAsk::Pause),
            Continue(id) | TryAgain(id) if *id == a.serial => {
                return self.start_agent(a.words.clone(), a.key, w, cx)
            }
            SetUp => return self.start_agent(a.words.clone(), a.key, w, cx),
            Open(id) => return self.open_card(*id, w, cx),
            Result => {
                if self.place != Place::Canvas {
                    self.go_back(w, cx)
                }
                return self.frame_answer(cx);
            }
            _ => return,
        };
        if let Some(ask) = result {
            self.then(m::Ask::Run(ask), |s, d, _, cx| {
                if d.is_none() {
                    s.notice("The run could not accept that change", cx)
                }
            });
        }
    }
    pub(super) fn handle_answer(
        &mut self,
        i: &AnswerIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let card = match i {
            AnswerIntent::Result(id, hit) => {
                if let Some(subject) = self.store.search_results(*id)
                    && let Ok(edit) = subject.keep(*id, &[(hit, None)])
                {
                    let origin = Origin::Card(*id);
                    self.then(m::Ask::Edit(edit), move |this, d, w, cx| {
                        this.page_saved(origin, None, d, w, cx)
                    });
                }
                return;
            }
            AnswerIntent::OpenRead(id, url) => {
                let hit = self.store.search_results(*id).and_then(|s| {
                    s.hits()
                        .iter()
                        .find(|h| h.first.item.url.as_str() == url)
                        .map(|h| h.first.item.id.clone())
                });
                if let Some(hit) = hit {
                    self.handle_answer(&AnswerIntent::Result(*id, hit), w, cx)
                }
                return;
            }
            AnswerIntent::Tasks(card, block) => return self.make_tasks(*card, *block),
            AnswerIntent::OpenSource(id) => return self.open_card(*id, w, cx),
            AnswerIntent::Set { card, .. } | AnswerIntent::Rewrite(card) => *card,
        };
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
            != Some(card)
        {
            return;
        }
        if self.runs().is_none() {
            self.draw_answer(cx);
            return self.notice("This workspace is no longer active", cx);
        }
        let a = &mut self.connected.agent;
        if let AnswerIntent::Set { block, value, .. } = i
            && a.document
                .as_mut()
                .is_none_or(|doc| Arc::make_mut(doc).recalculate(*block, *value).is_err())
        {
            return self.draw_answer(cx);
        }
        let Some(key) = a.key else { return };
        let ask = match i {
            AnswerIntent::Set { block, value, .. } => RunAsk::Adjust(key, *block, *value),
            AnswerIntent::Rewrite(_) => RunAsk::Rewrite(key),
            _ => return,
        };
        self.connected.agent.edit =
            Some(self.track(self.store.link.ask(m::Ask::Run(ask)), false, None));
        self.draw_answer(cx);
    }
    /// A plan's steps, saved as the person's own tasks in this workspace.
    fn make_tasks(&mut self, card: CardId, block: u16) {
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.canvas.bindings.cards.contains_key(id))
            != Some(card)
        {
            return;
        }
        let Some(doc) = self.connected.agent.document.as_ref() else {
            return;
        };
        let Some(core::Part::Plan { items, .. }) = doc
            .answer
            .blocks()
            .iter()
            .find(|b| b.id == block)
            .map(|b| &b.part)
        else {
            return;
        };
        let remaining = std::rc::Rc::new(std::cell::Cell::new(items.len().min(16)));
        for item in items.iter().take(16) {
            let remaining = remaining.clone();
            self.then(
                m::Ask::AddTask {
                    answer: card,
                    title: item.text.chars().take(200).collect(),
                },
                move |this, done, _, cx| {
                    if done.is_some() {
                        remaining.set(remaining.get() - 1);
                        if remaining.get() == 0 {
                            this.notice("Added to Tasks", cx)
                        }
                    }
                },
            );
        }
    }
}

fn failure(error: runs::Error) -> Now {
    use runs::Error::*;
    use zephium_core::work::model::WorkModelError as M;
    let what = match error {
        Model(M::Network) => "Can’t reach the answer service. Check your connection.",
        Model(M::Unauthorized | M::MissingKey) => "The answer service needs a new session.",
        Model(M::RateLimited { .. } | M::Overloaded) => {
            "The answer service is busy. Try again shortly."
        }
        Model(M::OverBudget | M::PlanLimit | M::Hosted { .. }) => {
            "The service declined this request. Check your account limits."
        }
        Model(M::Protocol | M::BadRequest) => "The service couldn’t return a usable response.",
        Capacity | Model(M::ContextTooLong) => "This run reached its limit.",
        Stale | Missing => "The workspace changed. Check the source cards.",
        Unknown => {
            return Now::Failed {
                what: "The last action could not be confirmed. Check the page.".into(),
                remedies: vec![],
            }
        }
        _ => "The run could not continue.",
    };
    Now::Failed {
        what: what.into(),
        remedies: vec![answer::Remedy::TryAgain],
    }
}
