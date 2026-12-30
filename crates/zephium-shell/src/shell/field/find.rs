//! What words in the field lead to.

use zephium_find::words::{self, Meant, Reader};
use zephium_find::{habits::Moment, pages, Found, Named, Sources, Thing, What};
use zephium_search::{Action, Suggestion};
use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;

use super::{card_sign, Pick, Row};
use crate::model::Title as _;
use crate::shell::{side, Shell};

/// The most things of the person's own the field offers at once.
const FOUND: usize = 6;

/// Something of the person's that the words name.
pub(super) struct Match {
    /// Return may go there before anything else is tried.
    goes: bool,
    pub(super) row: Row,
}

impl Shell {
    /// What complete words mean owns Return, even if a page title, a draft or
    /// the agent switch also matches.
    fn meant_row(&self, meant: Meant, words: &str) -> Row {
        let row = |pick, sign, name: String, detail: &str| Row {
            pick,
            lead: Lead::Sign(sign),
            name: name.into(),
            detail: detail.to_owned().into(),
            tag: None,
        };
        match meant {
            Meant::Address(url) => {
                let name = pages::address(&url).unwrap_or_else(|| url.clone());
                Row {
                    lead: self.site_lead(&url, &name),
                    name: name.into(),
                    detail: "Open page".into(),
                    tag: None,
                    pick: Pick::Go(url),
                }
            }
            Meant::Site { url, name, words } => {
                let (says, detail) = if words.is_empty() {
                    (format!("Open {name}"), "Type to search this site".into())
                } else {
                    (format!("Search {name}"), words)
                };
                Row {
                    lead: self.site_lead(&url, &name),
                    name: says.into(),
                    detail: detail.into(),
                    tag: None,
                    pick: Pick::Site(url),
                }
            }
            Meant::Answer(answer) => Row::answer(answer.quick(words)),
            Meant::Focus(minutes) => row(
                Pick::Focus(minutes),
                Sign::Clock,
                format!("Focus for {minutes} minutes"),
                "This workspace",
            ),
            Meant::Task(title) => row(Pick::Task(title.clone()), Sign::Task, title, "New task"),
        }
    }

    /// The words as a search of the whole web.
    pub(super) fn web_row(&self, words: &str) -> Option<Row> {
        let url = match self.pages.borrow().search() {
            Some(source) => source.field_target(words),
            None => zephium_core::navigation::classify(words),
        }?;
        use zephium_search::form::Grow;
        // All images of a thing stand beside what else was found of it.
        let wants = zephium_search::wants(words).filter(|_| self.maps_enabled());
        let (sign, name) = match wants {
            Some(Grow::Images) => (Sign::Picture, "Search images"),
            Some(_) => (Sign::Video, "Search videos"),
            None => (Sign::Search, "Search the web"),
        };
        Some(Row {
            pick: Pick::Search {
                url: url.into(),
                words: words.to_owned(),
            },
            lead: Lead::Sign(sign),
            name: name.into(),
            detail: words.to_owned().into(),
            tag: None,
        })
    }

    pub(super) fn offer(&mut self, input: &str, here: bool, selected: Option<&str>) -> Vec<Row> {
        let words = input.trim();
        let reader = self.word_reader();
        // Words the catalog cannot read, such as a long question, still get
        // the window's own rows.
        let local = reader.sites(input).unwrap_or_default();
        let meant = reader.meant(input, &local);
        let refused = meant.is_none() && reader.refuses(input);
        // A new task is among the choices of a window that keeps things.
        if let Some(meant) = meant.filter(|m| !matches!(m, Meant::Task(_))) {
            return vec![self.meant_row(meant, words)];
        }
        if refused {
            return Vec::new();
        }
        let mut found = self.find(words, here);
        let go = self.web_row(words);
        let begins = found.iter().position(|m| m.goes).filter(|_| {
            self.field.agent != Some(true)
                && matches!(&go, Some(row) if matches!(row.pick, Pick::Search { .. }))
        });
        let begins = begins.map(|at| found.remove(at).row);
        let mut rows: Vec<Row> = begins.into_iter().collect();
        if here && !self.store.link.private {
            let ask = Row {
                pick: Pick::Agent(words.to_owned()),
                lead: crate::shell::creature::lead(),
                name: crate::shell::creature::ask(),
                detail: words.to_owned().into(),
                tag: None,
            };
            // A search answers unless the person turned to the agent.
            let asks = self.field.agent == Some(true);
            let (first, other) = match go {
                Some(go) if asks => (ask, Some(go.pick)),
                Some(go) => (go, Some(ask.pick)),
                None => (ask, None),
            };
            self.field.other = other;
            rows.push(first);
        } else {
            rows.extend(go);
        }
        // "github copilot price" is a search first, and one of GitHub second.
        if self.field.agent != Some(true)
            && let Some(site) = words::site(&local)
        {
            rows.push(self.meant_row(site, words));
        }
        let own = if self.field.agent == Some(true) {
            3
        } else {
            FOUND
        };
        rows.extend(found.into_iter().take(own).map(|m| m.row));
        if rows.iter().any(|r| matches!(r.pick, Pick::Search { .. })) {
            self.complete_sites(local, &mut rows, selected);
        }
        if here && self.field.agent != Some(true) && !zephium_search::currency_query(words) {
            rows.push(Row {
                pick: Pick::Note(words.to_owned()),
                lead: Lead::Sign(Sign::Note),
                name: "Write a note".into(),
                detail: words.to_owned().into(),
                tag: None,
            });
        }
        if here
            && rows.iter().any(|r| matches!(r.pick, Pick::Search { .. }))
            && let Some(row) = self.engine_row(words)
        {
            rows.push(row);
        }
        rows
    }

    /// The engine's own page, one step away whatever is drawn here.
    fn engine_row(&self, words: &str) -> Option<Row> {
        let engine = self.store.state.settings.value.search_engine();
        let url = engine.search(words)?.to_string();
        Some(Row {
            lead: self.site_lead(&url, engine.name()),
            name: format!("{}’s own page", engine.name()).into(),
            detail: "".into(),
            tag: None,
            pick: Pick::Engine(url),
        })
    }

    /// What reads the words, made again when a setting changed.
    fn word_reader(&mut self) -> std::rc::Rc<Reader> {
        let profile = self.store.scope().0.profile;
        let settings = &self.store.state.settings;
        if let Some((owner, revision, reader)) = &self.field.reader
            && *owner == profile
            && *revision == settings.revision
        {
            return reader.clone();
        }
        let reader = std::rc::Rc::new(crate::shell::over::reader(profile, &settings.value));
        self.field.reader = Some((profile, settings.revision, reader.clone()));
        reader
    }

    // The window already has its own live personal rows. Only the local
    // destinations are needed here, before any web completions arrive.
    fn complete_sites(&self, local: Vec<Suggestion>, rows: &mut Vec<Row>, selected: Option<&str>) {
        for (i, suggestion) in local.into_iter().enumerate() {
            let Action::Address(url) = suggestion.action else {
                continue;
            };
            // Return opens what one uses there, and searches a name.
            let used = zephium_search::used_for(&url).is_some();
            let url = url.to_string();
            let Some(address) = pages::address(&url) else {
                continue;
            };
            if rows
                .iter()
                .any(|r| matches!(&r.pick, Pick::Site(there) if *there == url))
            {
                continue;
            }
            let keep = selected == Some(url.as_str())
                && !rows
                    .iter()
                    .any(|r| matches!(&r.pick, Pick::Go(other) if other == &url));
            let leads = i == 0
                && (keep
                    || rows
                        .first()
                        .is_none_or(|r| matches!(r.pick, Pick::Search { .. })));
            let first = leads && used;
            if !leads
                && !keep
                && rows.iter().any(|r| {
                    r.address().is_some_and(|p| {
                        p == address || p.split(['/', '?']).next() == Some(&address)
                    })
                })
            {
                continue;
            }
            let row = Row {
                lead: self.site_lead(&url, &suggestion.title),
                pick: Pick::Go(url),
                name: suggestion.title.into(),
                detail: address.into(),
                tag: suggestion.kind.map(Into::into),
            };
            if first {
                rows.insert(0, row);
            } else if leads {
                rows.insert(1.min(rows.len()), row);
            } else {
                rows.push(row);
            }
        }
    }

    // Only edits can leave the field. Restoring a draft, focusing it and
    // refreshing local matches must never submit the words again.
    pub(super) fn suggest_web(&mut self, window: &gpui::Window, cx: &mut gpui::Context<Self>) {
        use zephium_core::{preferences::Preference, search::remote_query_allowed};
        self.field.suggestions = None;
        let settings = &self.store.state.settings;
        let words = self.field.text(cx);
        let money = zephium_search::currency_query(&words);
        if self.store.link.private
            || !(money || settings.value.enabled(Preference::Suggestions))
            || !window.is_window_active()
            || !self.field.focused(window, cx)
            || !matches!(
                self.field.rows.first().map(|r| &r.pick),
                Some(Pick::Search { .. })
            )
            || !money && !remote_query_allowed(&words)
        {
            return;
        }
        let Some(source) = self.search_source() else {
            return;
        };
        let engine = settings.value.search_engine();
        let revision = settings.revision;
        let scope = self.store.scope().0;
        if money {
            self.field.suggestions = Some(cx.spawn(async move |this, cx| {
                let mut work = tokio::task::JoinSet::new();
                let input = words.clone();
                work.spawn(async move { source.answer(&input).await });
                if let Some(Ok(Some(answer))) = work.join_next().await {
                    let _ = this.update(cx, |s, cx| {
                        if s.store.scope().0 == scope && s.store.state.settings.revision == revision
                        {
                            s.show_rate(&words, answer, cx);
                        }
                    });
                }
            }));
            return;
        }
        self.field.suggestions = Some(cx.spawn(async move |this, cx| {
            let mut work = tokio::task::JoinSet::new();
            let input = words.clone();
            work.spawn(async move {
                let mut results = Vec::new();
                source.suggest(input, |rows| results = rows).await.ok()?;
                Some(results)
            });
            let Some(Ok(Some(rows))) = work.join_next().await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if !this.field.open
                    || this.field.folded
                    || this.field.text(cx) != words
                    || this.store.scope().0 != scope
                    || this.store.state.settings.revision != revision
                    || this.agent_first()
                {
                    return;
                }
                // Late web text never changes Return or becomes an address: it
                // comes after everything but the last two rows, and the
                // chosen row stays chosen.
                let mut at = this
                    .field
                    .rows
                    .iter()
                    .position(|r| matches!(r.pick, Pick::Note(_) | Pick::Engine(_)))
                    .unwrap_or(this.field.rows.len())
                    .max(1);
                let before = this.field.rows.len();
                for row in rows {
                    if let zephium_search::Action::Search(phrase, _) = row.action
                        && !phrase.eq_ignore_ascii_case(words.trim())
                        && let Some(url) = engine.search(&phrase)
                    {
                        let row = Row {
                            pick: Pick::Search {
                                url: url.into(),
                                words: phrase.clone(),
                            },
                            lead: Lead::Sign(Sign::Search),
                            name: phrase.into(),
                            detail: "".into(),
                            tag: None,
                        };
                        this.field.rows.insert(at, row);
                        if this.field.highlight >= at {
                            this.field.highlight += 1;
                        }
                        at += 1;
                    }
                }
                if this.field.rows.len() != before {
                    cx.notify();
                }
            });
        }));
    }

    /// The quote belongs to the exact edit that requested it.
    pub fn show_rate(
        &mut self,
        words: &str,
        answer: zephium_search::InstantAnswer,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.field.open
            && !self.field.folded
            && self.field.highlight == 0
            && self.field.text(cx) == words
            && !self.agent_first()
            && matches!(answer, zephium_search::InstantAnswer::Currency { .. })
        {
            self.field.rows = vec![Row::answer(answer.quick(words))];
            self.field.rate = Some((words.to_owned(), answer));
            self.field.other = None;
            cx.notify();
        }
    }

    /// Workflows by their command, and recording a new one.
    pub(super) fn commands(&self, typed: &str) -> Vec<Row> {
        let starter = !self.flow.workflows.iter().any(|w| {
            w.command
                .trim_start_matches('/')
                .eq_ignore_ascii_case("morning")
        });
        if starter && let Some(site) = typed.strip_prefix("/morning ") {
            let site = site.trim();
            let mut rows = Vec::new();
            if !site.is_empty()
                && !zephium_core::navigation::is_query(site)
                && let Some(url) = zephium_core::navigation::classify(site)
                && matches!(url.scheme(), "https" | "http")
                && url.username().is_empty()
                && url.password().is_none()
                && let Some(host) = crate::media::site(url.as_str())
            {
                rows.push(Row {
                    pick: Pick::MorningAddress(url.to_string()),
                    lead: Lead::Sign(Sign::Open),
                    name: format!("Open {host}").into(),
                    detail: "Then press Record and show what to collect".into(),
                    tag: None,
                });
            }
            for card in self.cards() {
                if rows.len() == FOUND {
                    break;
                }
                let Some(url) = self.store.address(card.id) else {
                    continue;
                };
                let Some(host) = crate::media::site(url) else {
                    continue;
                };
                if !host.contains(site) {
                    continue;
                }
                rows.push(Row {
                    pick: Pick::MorningPage(card.id),
                    lead: Lead::Sign(Sign::Record),
                    name: format!("Start with {host}").into(),
                    detail: "Press Record there, then visit the other sites you want".into(),
                    tag: None,
                });
            }
            if rows.is_empty() {
                rows.push(Row {
                    pick: Pick::Morning,
                    lead: Lead::Sign(Sign::Open),
                    name: "Which site should we start with?".into(),
                    detail: "Type its address after /morning".into(),
                    tag: None,
                });
            }
            return rows;
        }
        let typed = typed.trim().trim_start_matches('/').to_lowercase();
        let mut rows: Vec<Row> = self
            .flow
            .workflows
            .iter()
            .filter(|w| {
                let command = w.command.to_lowercase();
                command.trim_start_matches('/').starts_with(&typed)
            })
            .take(FOUND)
            .map(workflow_row)
            .collect();
        if starter && "morning".starts_with(&typed) {
            rows.push(Row {
                pick: Pick::Morning,
                lead: Lead::Sign(Sign::Today),
                name: "/morning · Choose your sites".into(),
                detail: "Record what to read. Each run puts the results on Today.".into(),
                tag: None,
            });
        }
        if "calendar".starts_with(&typed) {
            rows.push(Row {
                pick: Pick::Calendar,
                lead: Lead::Sign(Sign::Calendar),
                name: "Calendar".into(),
                detail: "Plan your day or week".into(),
                tag: None,
            });
        }
        if "record".starts_with(&typed) {
            rows.push(Row {
                pick: Pick::Record,
                lead: Lead::Sign(Sign::Record),
                name: "Record a workflow".into(),
                detail: "Show it once, run it later".into(),
                tag: None,
            });
        }
        rows
    }

    /// The person's own things that the words name, best first: their pages
    /// however they know them, other cards here, workspaces and workflows.
    fn find(&self, words: &str, here: bool) -> Vec<Match> {
        let mut named = Vec::new();
        if here && words.chars().count() >= 3 {
            let workflows = self.flow.workflows.iter();
            named.extend(workflows.map(|w| {
                Thing::new(What::Workflow(w.id), w.name.clone(), 18.).detail(w.command.clone())
            }));
        }
        if let Some(room) = self.workspace() {
            let board = self.board.borrow();
            let faces = self
                .cards()
                .iter()
                .filter_map(|c| Some((c, board.faces.get(&c.id)?)));
            let bare = faces.filter(|(_, face)| face.url.is_none());
            named.extend(
                bare.map(|(card, f)| Thing::new(What::Card(room, card.id), f.title.clone(), 22.)),
            );
        }
        let active = &self.store.state.places.active;
        let others = active.iter().filter(|w| Some(w.id) != self.workspace());
        named.extend(others.map(|w| Thing::new(What::Workspace(w.id), w.title(), 20.)));
        self.known(words, &Named(named), FOUND + 2)
    }

    /// Open pages, apps, bookmarks and where the person has been.
    pub(super) fn find_pages(&self, words: &str) -> Vec<Match> {
        self.known(words, &Named::default(), FOUND + 2)
    }

    fn known(&self, words: &str, named: &Named, many: usize) -> Vec<Match> {
        let mind = self.everyday.view.as_ref().map(|v| v.memory.value.clone());
        let places = &self.store.state.places;
        let room = |id| {
            let row = places.active.iter().find(|row| row.id == id)?;
            Some(row.title().to_owned())
        };
        let sources = Sources {
            memory: mind.as_ref().map(|m| &*m.pages),
            named: &[named],
            habits: mind.as_ref().map(|m| &*m.habits),
            now: Moment::now(),
            here: self.workspace(),
            front: self.front_card(),
            room: &room,
        };
        let found = sources.own(words, many).into_iter();
        found.filter_map(|f| self.own_row(f)).collect()
    }

    fn own_row(&self, found: Found) -> Option<Match> {
        let goes = found.goes;
        let sign = |sign| Lead::Sign(sign);
        let lead = found
            .url
            .as_ref()
            .map(|url| self.site_lead(url, &found.name));
        let (pick, bare) = match found.what {
            What::Page(url) | What::Site(url) => (Pick::Go(url), Sign::Page),
            What::Own(app) => (Pick::App(app), Sign::Page),
            What::Card(room, card) if Some(room) == self.workspace() => {
                let kind = self.card(card).map(|c| {
                    if self.is_pdf(card) {
                        Sign::Pdf
                    } else {
                        card_sign(&c.kind)
                    }
                });
                (Pick::Card(card), kind.unwrap_or(Sign::File))
            }
            What::Card(room, card) => (Pick::Away(room, card), Sign::Page),
            What::Workspace(id) => {
                let mut active = self.store.state.places.active.iter();
                let row = workspace_row(active.find(|w| w.id == id)?);
                return Some(Match { goes: false, row });
            }
            What::Workflow(id) => {
                let row = self.flow.workflows.iter().find(|w| w.id == id)?;
                return Some(Match {
                    goes: false,
                    row: workflow_row(row),
                });
            }
            // The rest has rows of its own in the field.
            _ => return None,
        };
        let here = lead.is_none().then(|| "On this canvas".to_owned());
        Some(Match {
            goes,
            row: Row {
                pick,
                lead: if bare == Sign::Pdf {
                    sign(bare)
                } else {
                    lead.unwrap_or_else(|| sign(bare))
                },
                name: found.name.into(),
                detail: found.detail.into(),
                tag: here.or(found.tag).map(Into::into),
            },
        })
    }

    /// With nothing typed: the workspaces the person was in last.
    pub(super) fn offer_recent(&self) -> Vec<Row> {
        let active = &self.store.state.places.active;
        let mut recent: Vec<_> = active
            .iter()
            .filter(|w| Some(w.id) != self.workspace())
            .filter(|w| w.day.is_some() || side::chosen(w.title()).is_some())
            .collect();
        recent.sort_by_key(|w| std::cmp::Reverse(w.changed));
        recent.into_iter().take(FOUND).map(workspace_row).collect()
    }
}

impl Row {
    fn answer(answer: zephium_search::Quick) -> Self {
        Self {
            lead: Lead::Sign(Sign::Copy),
            name: answer.value.clone().into(),
            detail: answer.label.clone().into(),
            tag: None,
            pick: Pick::Copy(Box::new(answer)),
        }
    }

    /// The page it opens, as its address is read.
    fn address(&self) -> Option<String> {
        match &self.pick {
            Pick::Go(url) => pages::address(url),
            Pick::App(_) | Pick::Card(_) | Pick::Away(..) if !self.detail.is_empty() => {
                Some(self.detail.to_string())
            }
            _ => None,
        }
    }
}

fn workflow_row(workflow: &crate::shell::flow::WorkflowItem) -> Row {
    Row {
        pick: Pick::Workflow(workflow.id),
        lead: Lead::Sign(Sign::Play),
        name: workflow.name.clone(),
        detail: workflow.command.clone(),
        tag: Some("Workflow".into()),
    }
}

fn workspace_row(workspace: &zephium_host::contract::WorkspaceRow) -> Row {
    let day = workspace.day.is_some();
    Row {
        pick: Pick::Workspace(workspace.id),
        lead: Lead::Sign(if day { Sign::Today } else { Sign::Canvas }),
        name: if day {
            "Today".into()
        } else {
            workspace.title().to_owned().into()
        },
        detail: "".into(),
        tag: Some("Workspace".into()),
    }
}

impl Shell {
    pub(in crate::shell) fn spoken_site(&mut self, site: &str) -> Option<Pick> {
        let reader = self.word_reader();
        let local = reader.sites(site).ok()?;
        match reader.meant(site, &local) {
            Some(Meant::Address(url)) => return Some(Pick::Go(url)),
            Some(Meant::Site { url, .. }) => return Some(Pick::Site(url)),
            _ => {}
        }
        let mut rows = Vec::new();
        self.complete_sites(local, &mut rows, None);
        rows.into_iter()
            .find(|row| {
                row.name.to_lowercase() == site.to_lowercase()
                    || row.detail.eq_ignore_ascii_case(site)
            })
            .map(|row| row.pick)
    }

    pub(in crate::shell) fn spoken_search(&mut self, words: &str) -> Option<Pick> {
        // "Search for example.org" must never navigate to example.org.
        Some(Pick::Search {
            url: self.word_reader().web(words)?,
            words: words.to_owned(),
        })
    }
}
