//! What words in the field lead to.

use zephium_host::memory;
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
    score: f32,
    /// Return may go there before anything else is tried.
    goes: bool,
    pub(super) row: Row,
}

impl Shell {
    // A complete address or shortcut owns Return even if a page title,
    // a draft or the agent switch also matches.
    fn direct(&self, input: &str, local: &[Suggestion]) -> Option<Row> {
        use zephium_core::navigation;
        let words = input.trim();
        if !navigation::is_query(words) {
            let url = navigation::classify(words)?.to_string();
            return Some(Row {
                lead: self.site_lead(&url, words),
                name: memory::address(&url)
                    .unwrap_or_else(|| words.to_owned())
                    .into(),
                detail: "Open page".into(),
                tag: None,
                pick: Pick::Go(url),
            });
        }
        if super::sites::owns(input)
            && let Some(row) = self.shortcut_row(local)
        {
            return Some(row);
        }
        match local.first()?.action {
            Action::Answer(ref answer) => Some(Row::answer(answer.quick(words))),
            _ => None,
        }
    }

    /// The site a key at the start of the words names.
    fn shortcut_row(&self, local: &[Suggestion]) -> Option<Row> {
        let site = local.first()?;
        if let Some(query) = &site.shortcut_query
            && let Action::Address(url) = &site.action
        {
            return Some(Row {
                lead: self.site_lead(url.as_str(), &site.title),
                name: if query.is_empty() {
                    format!("Open {}", site.title)
                } else {
                    format!("Search {}", site.title)
                }
                .into(),
                detail: if query.is_empty() {
                    "Type to search this site".into()
                } else {
                    query.to_owned().into()
                },
                tag: None,
                pick: Pick::Site(url.to_string()),
            });
        }
        None
    }

    /// The words as a search of the whole web.
    pub(super) fn web_row(&self, words: &str) -> Option<Row> {
        let url = match self.pages.borrow().search() {
            Some(source) => source.field_target(words),
            None => zephium_core::navigation::classify(words),
        }?;
        Some(Row {
            pick: Pick::Search {
                url: url.into(),
                words: words.to_owned(),
            },
            lead: Lead::Sign(Sign::Search),
            name: "Search the web".into(),
            detail: words.to_owned().into(),
            tag: None,
        })
    }

    pub(super) fn offer(&mut self, input: &str, here: bool, selected: Option<&str>) -> Vec<Row> {
        let profile = self.store.scope().0.profile;
        let words = input.trim();
        let field = self.local_field();
        let local = field.suggest(profile, input, None);
        let refused = local.is_err() && super::sites::owns(input) && field.rejects_shortcut(input);
        // Words the catalog cannot read, such as a long question, still get
        // the window's own rows.
        let local = local.unwrap_or_default();
        if let Some(row) = self.direct(input, &local) {
            return vec![row];
        }
        if refused {
            return Vec::new();
        }
        if let Some(minutes) = words
            .trim()
            .strip_prefix("focus ")
            .and_then(|s| s.trim().parse::<u16>().ok())
            && (zephium_core::time::FocusPlan {
                minutes,
                breaks: false,
            })
            .valid()
        {
            return vec![Row {
                pick: Pick::Focus(minutes),
                lead: Lead::Sign(Sign::Clock),
                name: format!("Focus for {minutes} minutes").into(),
                detail: "This workspace".into(),
                tag: None,
            }];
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
                lead: Lead::Sign(Sign::Agent),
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
            && let Some(site) = self.shortcut_row(&local)
        {
            rows.push(site);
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

    fn local_field(&mut self) -> &zephium_search::Field {
        let profile = self.store.scope().0.profile;
        let settings = &self.store.state.settings;
        if self
            .field
            .local
            .as_ref()
            .is_some_and(|(owner, rev, _)| *owner != profile || *rev != settings.revision)
        {
            self.field.local = None;
        }
        let (_, _, field) = self.field.local.get_or_insert_with(|| {
            (
                profile,
                settings.revision,
                zephium_search::Field::new(profile, []).with_shortcuts(settings.value.shortcuts()),
            )
        });
        field
    }

    // The window already has its own live personal rows. Only the local
    // destinations are needed here, before any web completions arrive.
    fn complete_sites(&self, local: Vec<Suggestion>, rows: &mut Vec<Row>, selected: Option<&str>) {
        for (i, suggestion) in local.into_iter().enumerate() {
            let Action::Address(url) = suggestion.action else {
                continue;
            };
            let url = url.to_string();
            let Some(address) = memory::address(&url) else {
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
            let first = i == 0
                && (keep
                    || rows
                        .first()
                        .is_none_or(|r| matches!(r.pick, Pick::Search { .. })));
            if !first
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
        let plain = words.to_lowercase();
        let mut found = self.find_pages(words);
        if here && plain.len() >= 3 {
            let named = |name: &str| memory::fits(&plain, &name.to_lowercase(), "");
            found.extend(self.flow.workflows.iter().filter_map(|w| {
                Some(Match {
                    score: named(&w.name)? + 18.,
                    goes: false,
                    row: workflow_row(w),
                })
            }));
        }
        let board = self.board.borrow();
        for card in self.cards() {
            let Some(face) = board.faces.get(&card.id).filter(|f| f.url.is_none()) else {
                continue;
            };
            let Some(fit) = memory::fits(&plain, &face.title.to_lowercase(), "") else {
                continue;
            };
            found.push(Match {
                score: fit + 22.,
                goes: false,
                row: Row {
                    pick: Pick::Card(card.id),
                    lead: Lead::Sign(card_sign(&card.kind)),
                    name: face.title.clone(),
                    detail: "".into(),
                    tag: Some("On this canvas".into()),
                },
            });
        }
        let active = &self.store.state.places.active;
        let others = active.iter().filter(|w| Some(w.id) != self.workspace());
        found.extend(others.filter_map(|w| {
            Some(Match {
                score: memory::fits(&plain, &w.title().to_lowercase(), "")? + 20.,
                goes: false,
                row: workspace_row(w),
            })
        }));
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found
    }

    /// Open pages, apps, bookmarks and where the person has been.
    pub(super) fn find_pages(&self, words: &str) -> Vec<Match> {
        let Some(memory) = self.everyday.view.as_ref().map(|v| v.memory.value.clone()) else {
            return Vec::new();
        };
        let (here, open) = (self.workspace(), self.front_card());
        let hits = memory.find(words, FOUND + 2);
        let places = &self.store.state.places;
        let mut found = Vec::new();
        for hit in hits {
            let page = hit.page;
            // The page it is typed over is no news.
            if open.is_some_and(|id| page.open.iter().any(|(_, card)| *card == id)) {
                continue;
            }
            let on = page.open.iter().find(|(w, _)| Some(*w) == here);
            let away = page.open.iter().find_map(|(w, card)| {
                let there = places.active.iter().find(|row| row.id == *w)?;
                Some((there, *card))
            });
            let (pick, tag) = if let Some((_, card)) = on {
                (Pick::Card(*card), Some("Open".into()))
            } else if let Some((there, card)) = away {
                let tag = format!("Open in {}", there.title()).into();
                (Pick::Away(there.id, card), Some(tag))
            } else if let Some(app) = page.app {
                (Pick::App(app), Some("App".into()))
            } else {
                let tag = if page.kept { "Bookmark" } else { "History" };
                (Pick::Go(page.url.clone()), Some(tag.into()))
            };
            found.push(Match {
                score: hit.score,
                goes: hit.goes,
                row: Row {
                    pick,
                    lead: self.site_lead(&page.url, &page.title),
                    name: page.title.clone().into(),
                    detail: page.address.clone().into(),
                    tag,
                },
            });
        }
        found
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
            Pick::Go(url) => memory::address(url),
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
        let profile = self.store.scope().0.profile;
        let local = self.local_field().suggest(profile, site, None).ok()?;
        if let Some(row) = self.direct(site, &local)
            && matches!(row.pick, Pick::Go(_) | Pick::Site(_))
        {
            return Some(row.pick);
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

    pub(in crate::shell) fn spoken_search(&self, words: &str) -> Option<Pick> {
        use zephium_core::preferences::{Preference, PreferenceValue};
        // "Search for example.org" must never navigate to example.org.
        let settings = &self.store.state.settings.value;
        let PreferenceValue::Text(template) = settings.value(Preference::CustomSearch) else {
            return None;
        };
        let url = settings
            .search_engine()
            .configured_search(words, &template)?;
        Some(Pick::Search {
            url: url.into(),
            words: words.to_owned(),
        })
    }
}
