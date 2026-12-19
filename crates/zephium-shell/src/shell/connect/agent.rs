use super::*;
use runs::{Activity, Event, Update};
use zephium_host::cards::runs as core;

#[derive(Default)]
pub(in crate::shell) struct Agent {
    pub(in crate::shell) key: Option<runs::Key>,
    pub(in crate::shell) answer: Option<p::CardId>,
    pub(in crate::shell) document: Option<runs::Document>,
    pub(in crate::shell) driver: Option<Task<()>>,
    pub(in crate::shell) control: Option<runs::Control>,
    adjustments: Option<runs::Adjustments>,
    pub(in crate::shell) permission: Option<p::ResourceId>,
    pub(in crate::shell) load: Option<Task<()>>,
    pub(in crate::shell) edit: Option<Task<()>>,
    queue: Vec<AnswerIntent>,
    marks: HashMap<p::CardId, (RunState, SharedString)>,
    words: String,
    serial: u64,
    pause_on_start: bool,
    cancel_on_start: bool,
    history: Option<Task<()>>,
    pub(in crate::shell) plan: Vec<String>,
    reading: Option<p::CardId>,
    /// The addresses of the pages it reads right now, newest first.
    pages: Vec<String>,
    /// Results read without opening them, by search: address and what became of it.
    pub(in crate::shell) results: HashMap<p::CardId, Vec<(String, answer::Fate)>>,
    /// Sites whose icons were asked for.
    icons: std::collections::HashSet<String>,
    pub(in crate::shell) done: bool,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(in crate::shell) script: Option<runs::replay::Scripted>,
}

fn project(block: &runs::Block, output: &runs::Output) -> Option<answer::Block> {
    use answer::{InputKind, Op, Part};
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
                                core::Cell::Calculated(_) => answer::Cell::Text(
                                    s.parse::<i64>()
                                        .map(|n| {
                                            answer::amount(
                                                n,
                                                units.get(i).map_or("", String::as_str),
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
                .map(|(p, v)| {
                    (
                        p.label.text.clone().into(),
                        p.label.source,
                        vec![Op::Num(*v)],
                    )
                })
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
                        let r = rows.iter().find(|r| r.name.source == src)?;
                        Some(answer::Candidate {
                            name: r.name.text.clone().into(),
                            source: r.name.source,
                            values: r.values.iter().map(|v| v.text.clone().into()).collect(),
                            numbers: vec![],
                            eligible: vec![Op::Num(i64::from(r.eligible))],
                            score: vec![Op::Num(r.score)],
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
        if self.connected.agent.driver.is_some() || self.connected.workflow.busy() {
            self.field_accepted(false, window, cx);
            return self.notice("Finish the current run first", cx);
        }
        let Some(runs) = self.runs() else {
            self.field_accepted(false, window, cx);
            return self.notice("Wait for the workspace to be ready", cx);
        };
        if self.place != Place::Canvas {
            self.go_back(window, cx)
        }
        self.focus_canvas(window, cx);
        self.question_serial += 1;
        let serial = self.question_serial;
        let agent = &mut self.connected.agent;
        agent.words = words.clone();
        agent.key = resume;
        agent.serial = serial;
        agent.pause_on_start = false;
        agent.cancel_on_start = false;
        agent.history = None;
        agent.reading = None;
        agent.pages.clear();
        agent.done = false;
        agent.load = None;
        agent.edit = None;
        agent.queue.clear();
        if resume.is_none() {
            agent.plan.clear();
            agent.marks.clear();
            agent.results.clear();
            agent.answer = None;
            agent.document = None;
            self.board.borrow_mut().runs.clear();
            self.show_answer(None, cx);
        }
        self.set_run(
            Some(RunView {
                id: serial,
                asked: words.clone().into(),
                now: Now::Starting,
                pages: Vec::new(),
            }),
            window,
            cx,
        );
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let script = self.connected.agent.script.clone();
        self.connected.agent.driver = Some(cx.spawn_in(window, async move |this, cx| {
            let start = async {
                #[cfg(all(debug_assertions, feature = "check-app"))]
                if let Some(script) = script {
                    return script.start(runs, words, resume).await;
                }
                match resume {
                    Some(key) => runs.continue_run(key).await,
                    None => runs.start(words, &[]).await,
                }
            }
            .await;
            let mut session = match start {
                Ok(s) => s,
                Err(e) => {
                    #[cfg(debug_assertions)]
                    if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                        eprintln!("START {e:?}");
                    }
                    let _ = this.update_in(cx, |s, w, cx| {
                        s.connected.agent.driver = None;
                        s.field_accepted(false, w, cx);
                        s.agent_now(
                            match e {
                                runs::StartError::NotSetUp => Now::NotSetUp,
                                runs::StartError::Run(error) => failure(error),
                            },
                            w,
                            cx,
                        );
                    });
                    return;
                }
            };
            if this
                .update_in(cx, |s, w, cx| {
                    s.field_accepted(true, w, cx);
                    let a = &mut s.connected.agent;
                    a.key = Some(session.key);
                    a.control = Some(session.control.clone());
                    a.adjustments = Some(session.adjustments());
                    if a.cancel_on_start {
                        if session.control.stop().is_err() {
                            s.notice("The run could not be cancelled", cx)
                        }
                    } else if a.pause_on_start && session.control.pause().is_err() {
                        s.notice("The run could not be paused", cx);
                    }
                    s.restore_agent(w, cx)
                })
                .is_err()
            {
                return;
            }
            loop {
                let update = session
                    .events
                    .recv()
                    .await
                    .unwrap_or(Update::End(Err(runs::Error::Unavailable)));
                let end = matches!(update, Update::End(_));
                if this
                    .update_in(cx, |s, w, cx| s.agent_update(update, w, cx))
                    .is_err()
                    || end
                {
                    break;
                }
            }
        }));
    }
    fn agent_now(&mut self, now: Now, w: &mut Window, cx: &mut Context<Self>) {
        let agent = &self.connected.agent;
        self.set_run(
            Some(RunView {
                id: agent.serial,
                asked: agent.words.clone().into(),
                now,
                pages: agent.pages.clone(),
            }),
            w,
            cx,
        );
    }
    fn agent_update(&mut self, u: Update, w: &mut Window, cx: &mut Context<Self>) {
        use Activity::*;
        match u {
            Update::Responding => {
                self.agent_now(Now::Working("Preparing the next step".into()), w, cx)
            }
            Update::Show(id) => {
                let card = self.card(id);
                if let Some(card) = card
                    && self.place == Place::Canvas
                {
                    // Pages draw live only at a readable size, so frame it at one.
                    let doc = self.board.borrow().doc_width;
                    let width = f32::from(card.bounds.width).max(1.);
                    let min = (board::READABLE * doc * 1.1 / width).min(1.);
                    self.look_near(card.bounds.rect(), min, cx)
                }
            }
            Update::Found(id, count) => {
                if self.connected.agent.reading == Some(id) {
                    self.agent_now(Now::Working(format!("Found {count} results").into()), w, cx);
                }
            }
            Update::Agent(Event::Plan(plan)) => {
                self.connected.agent.plan = plan;
                self.restore_agent(w, cx);
                self.agent_now(Now::Working("Looking for sources".into()), w, cx)
            }
            Update::Agent(Event::Permission(q)) => {
                use flow::Consequence as C;
                use runs::Effect as E;
                let kind = match q.effect {
                    E::Send => C::Send,
                    E::Pay => C::Pay,
                    E::Publish => C::Publish,
                    E::Delete => C::Delete,
                    E::Irreversible => C::Irreversible,
                    E::Local => return,
                };
                self.connected.agent.permission = Some(q.id);
                let site = media::site_name(&q.target).unwrap_or_else(|| "this site".into());
                self.stop_before(
                    Some(flow::StopView {
                        command: "".into(),
                        site: site.into(),
                        target: None,
                        kind,
                        step: q.preview.into(),
                    }),
                    cx,
                );
            }
            Update::Agent(Event::Step(step)) => {
                let words: SharedString = step.words().into();
                match step {
                    Opened(c) => {
                        if let Some(url) = self.card_url(c) {
                            self.reading_page(url, Some(true))
                        }
                    }
                    Read(c, _) | Used(c, _) => {
                        if let Some(url) = self.card_url(c) {
                            self.reading_page(url, Some(false))
                        }
                    }
                    Refused => {
                        if let Some(url) =
                            self.connected.agent.reading.and_then(|c| self.card_url(c))
                        {
                            self.reading_page(url, None)
                        }
                    }
                    _ => {}
                }
                let a = &mut self.connected.agent;
                let mark = match step {
                    Opened(c) | Search(c) => {
                        a.reading = Some(c);
                        Some((
                            c,
                            RunState::Working,
                            if matches!(step, Search(_)) {
                                "Searching"
                            } else {
                                "Reading"
                            },
                        ))
                    }
                    Read(c, _) | Used(c, _) => {
                        a.reading = None;
                        Some((c, RunState::Done, "Done"))
                    }
                    Refused => a
                        .reading
                        .take()
                        .map(|c| (c, RunState::Failed, "Couldn’t read")),
                    Asked(c, _) => Some((c, RunState::NeedsYou, "Waiting for you")),
                    _ => None,
                };
                if let Some((id, status, label)) = mark {
                    a.marks.insert(id, (status, label.into()));
                    if self.store.state.bindings.cards.contains_key(&id) {
                        self.mark_run(id, Some((status, label.into())), cx)
                    }
                }
                if matches!(step, Approved | Declined | Corrected | Paused | Stopped) {
                    self.connected.agent.permission = None;
                    self.connected.workflow.waiting = false;
                    self.stop_before(None, cx);
                    if let Some(a) = &mut self.running {
                        a.said = None
                    }
                    if matches!(step, Declined | Corrected) {
                        self.clear_waiting(cx)
                    }
                }
                if matches!(step, Part(_) | Read(..) | Opened(_) | Search(_)) {
                    self.restore_agent(w, cx);
                }
                if !matches!(step, Model(_)) {
                    self.agent_now(Now::Working(words), w, cx)
                }
            }
            Update::Agent(Event::Card(_, p::CardKind::AgentSession(_))) => {
                self.restore_agent(w, cx);
            }
            Update::Agent(Event::Card(id, p::CardKind::Answer(_))) => {
                self.connected.agent.answer = Some(id);
            }
            Update::Agent(Event::Part(..)) => {
                self.read_answer(self.connected.agent.document.is_none(), cx)
            }
            Update::Agent(Event::Result(search, url, fetch)) => {
                let fate = match fetch {
                    core::Fetch::Reading => answer::Fate::Reading,
                    core::Fetch::Read(_) => answer::Fate::Read,
                    core::Fetch::Failed => answer::Fate::Failed,
                };
                self.reading_page(
                    url.clone(),
                    match fate {
                        answer::Fate::Reading => Some(true),
                        answer::Fate::Read => Some(false),
                        answer::Fate::Failed | answer::Fate::Found => None,
                    },
                );
                let list = self.connected.agent.results.entry(search).or_default();
                match list.iter().position(|(u, _)| *u == url) {
                    Some(i) => list[i].1 = fate,
                    None if list.len() < 64 => list.push((url, fate)),
                    None => {}
                }
                let n = list.iter().filter(|r| r.1 == answer::Fate::Read).count();
                let reading = list.iter().filter(|r| r.1 == answer::Fate::Reading).count();
                self.restore_agent(w, cx);
                if reading > 0 {
                    self.agent_now(
                        Now::Working(format!("Reading {reading} pages, {n} read").into()),
                        w,
                        cx,
                    )
                } else if let Some(r) = &mut self.running
                    && r.view.id == self.connected.agent.serial
                {
                    r.view.pages = self.connected.agent.pages.clone();
                    cx.notify();
                }
            }
            Update::Agent(Event::Learned(_)) => {
                self.notice("A suggestion is waiting for review", cx)
            }
            Update::Agent(_) => {}
            Update::Workflow(event) => self.workflow_progress(event, w, cx),
            Update::End(result) => {
                #[cfg(debug_assertions)]
                if std::env::var_os("ZEPHIUM_AGENT_TRACE").is_some() {
                    eprintln!("ENDED {:?}", result.as_ref().err());
                }
                let agent = &mut self.connected.agent;
                agent.driver = None;
                agent.control = None;
                agent.adjustments = None;
                agent.permission = None;
                self.connected.workflow.waiting = false;
                agent.done = result == Ok(p::TaskState::Done);
                self.stop_before(None, cx);
                self.clear_waiting(cx);
                self.connected.agent.reading = None;
                self.connected.agent.pages.clear();
                self.restore_agent(w, cx);
                match result {
                    Ok(p::TaskState::Done) => {
                        let read = self.pages_read();
                        let what = match read {
                            0 => "The answer is on the canvas".to_string(),
                            1 => "An answer from 1 page".to_string(),
                            n => format!("An answer from {n} pages"),
                        };
                        self.agent_now(Now::Done(what.into()), w, cx);
                        self.frame_answer(cx);
                        self.read_answer(true, cx)
                    }
                    Ok(p::TaskState::Waiting) => {
                        let what = self.stopped_words();
                        self.agent_now(Now::Stopped(what.into()), w, cx)
                    }
                    Err(runs::Error::Unknown) => self.agent_now(
                        Now::Failed {
                            what: "The last action could not be confirmed. Check the page.".into(),
                            remedies: vec![],
                        },
                        w,
                        cx,
                    ),
                    Ok(p::TaskState::Cancelled) => {
                        self.set_run(None, w, cx);
                        self.notice("Run cancelled", cx);
                    }
                    Err(error) => {
                        let now = self
                            .stopped_at_limit(error)
                            .unwrap_or_else(|| failure(error));
                        self.agent_now(now, w, cx)
                    }
                    _ => self.agent_now(failure(runs::Error::Unavailable), w, cx),
                }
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
        let a = &self.connected.agent;
        a.results
            .values()
            .flatten()
            .filter(|r| r.1 == answer::Fate::Read)
            .count()
            + a.marks
                .values()
                .filter(|(st, _)| *st == RunState::Done)
                .count()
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

    /// Notes a page the run opened (`Some(true)`), finished reading
    /// (`Some(false)`, it keeps its place) or could not read (`None`, it
    /// leaves the list). The newest page comes first.
    fn reading_page(&mut self, url: String, reading: Option<bool>) {
        let pages = &mut self.connected.agent.pages;
        match reading {
            Some(true) => {
                pages.retain(|u| *u != url);
                pages.insert(0, url);
                pages.truncate(8);
            }
            Some(false) if !pages.contains(&url) => {
                pages.insert(0, url);
                pages.truncate(8);
            }
            Some(false) => {}
            None => pages.retain(|u| *u != url),
        }
    }

    fn clear_waiting(&mut self, cx: &mut Context<Self>) {
        self.connected
            .agent
            .marks
            .retain(|_, (st, _)| *st == RunState::Done);
        self.board
            .borrow_mut()
            .runs
            .retain(|_, (st, _)| *st == RunState::Done);
        self.canvas.update(cx, |_, cx| cx.notify());
    }
    pub(super) fn view_agent(&mut self, id: p::ResourceId, w: &mut Window, cx: &mut Context<Self>) {
        if self.connected.agent.driver.is_some() {
            return;
        }
        let Some((task, _)) = self.store.state.tasks.get(&id) else {
            return;
        };
        let Some(key) = self.runs().and_then(|r| r.key(task.id).ok()) else {
            return;
        };
        let state = task.state;
        let a = &mut self.connected.agent;
        self.question_serial += 1;
        a.serial = self.question_serial;
        a.edit = None;
        a.queue.clear();
        a.marks.clear();
        a.results.clear();
        self.board.borrow_mut().runs.clear();
        a.words = task.title.clone();
        a.plan.clear();
        a.reading = None;
        a.history = Some(cx.spawn_in(w, async move |this, cx| {
            let Ok(Some(runs)) = this.read_with(cx, |s, _| s.runs()) else {
                return;
            };
            let Ok((plan, history)) = runs.progress(key).await else {
                return;
            };
            let _ = this.update_in(cx, |s, w, cx| {
                let a = &mut s.connected.agent;
                if a.key != Some(key) || a.driver.is_some() {
                    return;
                }
                a.plan = plan;
                for step in history {
                    if let Activity::Read(id, ..) = step {
                        a.marks.insert(id, (RunState::Done, "Done".into()));
                    }
                }
                s.restore_agent(w, cx);
                s.canvas.update(cx, |_, cx| cx.notify());
            });
        }));
        a.done = state == p::TaskState::Done;
        a.key = Some(key);
        a.answer = None;
        a.load = None;
        a.document = None;
        self.show_answer(None, cx);
        if !state.closed() {
            self.agent_now(Now::Stopped("Continue this run".into()), w, cx)
        } else {
            self.set_run(None, w, cx)
        }
        self.restore_agent(w, cx)
    }
    pub(super) fn restore_agent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let cards = self.run_cards();
        let Some(key) = self.connected.agent.key else {
            if self.connected.agent.driver.is_none()
                && self.running.is_none()
                && let Some((&id, _)) = {
                    let p = &self.store;
                    p.state
                        .tasks
                        .iter()
                        .filter(|(_, (t, _))| {
                            t.context.owner == p::Owner::Agent
                                && t.context.workspace == p.state.native.workspace
                                && cards
                                    .values()
                                    .any(|c| c.kind == p::CardKind::AgentSession(t.id))
                        })
                        .max_by_key(|(_, (t, _))| {
                            cards
                                .values()
                                .find(|c| c.kind == p::CardKind::AgentSession(t.id))
                                .map(|c| c.changed)
                        })
                }
            {
                self.view_agent(id, w, cx)
            }
            return;
        };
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
                let fates = agent.results.get(&c.id);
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
                    None if agent.reading == Some(c.id) => "Searching".into(),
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
            plan: agent.plan.iter().cloned().map(Into::into).collect(),
            done: agent.done,
        };
        let first = self.answer_layer.read(cx).question.is_none();
        if first && agent.driver.is_some() && self.place == Place::Canvas {
            self.look_near(Rect::new(question.at.x, question.at.y, 360., 240.), 0.8, cx);
        }
        self.answer_layer.update(cx, |l, cx| {
            l.question = Some(question);
            cx.notify()
        });
        self.ask_icons(missing);
        for (id, m) in &self.connected.agent.marks {
            if self.store.state.bindings.cards.contains_key(id) {
                self.board.borrow_mut().runs.insert(*id, m.clone());
            }
        }
        if let Some(id) = answer {
            self.connected.agent.answer = Some(id);
            if self.connected.agent.document.is_none()
                && self.connected.agent.load.is_none()
                && self.connected.agent.driver.is_none()
            {
                self.read_answer(self.connected.agent.done, cx)
            } else {
                self.draw_answer(cx)
            }
        } else if self.connected.agent.document.is_some() {
            self.connected.agent.document = None;
            self.show_answer(None, cx)
        }
    }
    fn read_answer(&mut self, frame: bool, cx: &mut Context<Self>) {
        let (Some(runs), Some(id)) = (self.runs(), self.connected.agent.answer) else {
            return;
        };
        self.connected.agent.load = Some(cx.spawn(async move |this, cx| {
            let response = runs.document(id).await;
            let _ = this.update(cx, |s, cx| {
                s.connected.agent.load = None;
                if s.connected.agent.answer != Some(id) || s.connected.agent.edit.is_some() {
                    return;
                }
                if let Ok(doc) = response {
                    s.connected.agent.document = Some(doc);
                    s.draw_answer(cx);
                    if frame {
                        s.frame_answer(cx)
                    }
                    s.project_pieces(cx)
                } else {
                    s.connected.agent.document = None;
                    s.show_answer(None, cx);
                    s.notice("Could not read the answer", cx)
                }
            });
        }));
    }
    /// Brings the whole answer into view, its top first when it is tall.
    fn frame_answer(&mut self, cx: &mut Context<Self>) {
        if let Some(mut rect) = self.answer_bounds(cx) {
            rect.size.y = rect
                .size
                .y
                .min((self.area().free.size.y / 0.8 - 80.).max(200.));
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
            .filter(|id| self.store.state.bindings.cards.contains_key(id))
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
            next: agent.control.as_ref().map(|_| "Working".into()),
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
            Say { run, text } if *run == a.serial => {
                a.control.as_ref().map(|c| c.correct(text.clone()))
            }
            Cancel(id) if *id == a.serial && a.control.is_none() && a.driver.is_some() => {
                self.connected.agent.cancel_on_start = true;
                return self.agent_now(Now::Stopping, w, cx);
            }
            Cancel(id) if *id == a.serial => a.control.as_ref().map(|c| c.stop()),
            Stop(id) if *id == a.serial && a.control.is_none() && a.driver.is_some() => {
                self.connected.agent.pause_on_start = true;
                return self.agent_now(Now::Stopping, w, cx);
            }
            Stop(id) if *id == a.serial => a.control.as_ref().map(|c| c.pause()),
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
        if !matches!(result, Some(Ok(()))) {
            // The stop did not reach the run: it still works, and says so.
            if matches!(i, Stop(_) | Cancel(_))
                && let Some(r) = &mut self.running
                && matches!(r.view.now, Now::Stopping)
            {
                r.view.now = Now::Working("Still working".into());
            }
            self.notice("The run could not accept that change", cx)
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
                    self.enqueue(
                        self.store.state.scope,
                        m::Job::Native(edit),
                        m::After::Page(Origin::Card(*id), None),
                    );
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
            AnswerIntent::Tasks(card, block) => return self.make_tasks(*card, *block, cx),
            AnswerIntent::OpenSource(id) => return self.open_card(*id, w, cx),
            AnswerIntent::Set { card, .. } | AnswerIntent::Rewrite(card) => *card,
        };
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.bindings.cards.contains_key(id))
            != Some(card)
        {
            return;
        }
        if self.runs().is_none() {
            self.draw_answer(cx);
            return self.notice("This workspace is no longer active", cx);
        }
        let a = &mut self.connected.agent;
        if let AnswerIntent::Set { block, value, .. } = i {
            if a.document
                .as_mut()
                .is_none_or(|doc| doc.recalculate(*block, *value).is_err())
            {
                return self.draw_answer(cx);
            }
            a.queue
                .retain(|q| !matches!(q,AnswerIntent::Set{block:b,..} if b==block));
        }
        if a.queue.len() < 64 {
            a.queue.push(i.clone())
        }
        self.draw_answer(cx);
        self.send_adjustment(cx)
    }
    /// A plan's steps, saved as the person's own tasks in this workspace.
    fn make_tasks(&mut self, card: CardId, block: u16, cx: &mut Context<Self>) {
        if self
            .connected
            .agent
            .answer
            .filter(|id| self.store.state.bindings.cards.contains_key(id))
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
        let workspace = self.store.state.native.workspace;
        let answer = self.connected.agent.answer;
        let tasks: Vec<_> = items
            .iter()
            .take(16)
            .map(|item| p::Task {
                id: p::ResourceId::generate(),
                title: item.text.chars().take(200).collect(),
                notes: String::new(),
                due: None,
                due_time: None,
                deadline: None,
                repeat: None,
                project: None,
                state: p::TaskState::Ready,
                run: false,
                review: false,
                context: p::TaskContext {
                    owner: p::Owner::Person,
                    workspace,
                    cards: answer.into_iter().collect(),
                    source: None,
                    watch: None,
                },
            })
            .collect();
        let count = tasks.len();
        for task in tasks {
            self.enqueue(
                self.store.state.scope,
                m::Job::Native(p::Intent::SaveTask(Box::new(task))),
                m::After::Sync,
            );
        }
        if count > 0 {
            self.notice("Added to Tasks", cx)
        }
    }
    fn send_adjustment(&mut self, cx: &mut Context<Self>) {
        let Some(runs) = self.runs() else { return };
        let a = &mut self.connected.agent;
        let Some(key) = a.key else { return };
        if a.edit.is_some() || a.queue.is_empty() {
            return;
        }
        let intent = a.queue.remove(0);
        let live = a.adjustments.clone();
        a.edit = Some(cx.spawn(async move |this, cx| {
            let result = match intent {
                AnswerIntent::Set { block, value, .. } => match live {
                    Some(handle) => handle.adjust(block, value).await,
                    None => runs.adjust(key, block, value).await.map(|_| ()),
                },
                AnswerIntent::Rewrite(_) => runs.rewrite(key).await,
                _ => return,
            };
            let _ = this.update(cx, |s, cx| {
                s.connected.agent.edit = None;
                if result.is_err() {
                    s.notice("The answer could not be changed", cx)
                }
                if s.connected.agent.queue.is_empty() {
                    s.read_answer(false, cx)
                } else {
                    s.send_adjustment(cx)
                }
            });
        }));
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
