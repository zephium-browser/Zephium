//! What words in the field lead to.

use zephium_host::memory;
use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;

use super::{card_sign, Pick, Row};
use crate::model::Title as _;
use crate::shell::{side, Shell};

/// The most things of the person's own the field offers at once.
const FOUND: usize = 6;

/// Something of the person's that the words name.
struct Match {
    score: f32,
    /// Return may go there before anything else is tried.
    goes: bool,
    row: Row,
}

impl Shell {
    /// What words lead to: a page whose address they begin, what they do
    /// themselves, then what is found of the person's own.
    pub(super) fn offer(&mut self, words: &str, here: bool) -> Vec<Row> {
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
        let target = match self.pages.borrow().search() {
            Some(source) => source.field_target(words),
            None => zephium_core::navigation::classify(words),
        };
        let go = target.map(|url| {
            let url = url.to_string();
            if zephium_core::navigation::is_query(words) {
                Row {
                    pick: Pick::Search {
                        url,
                        words: words.to_owned(),
                    },
                    lead: Lead::Sign(Sign::Search),
                    name: "Search the web".into(),
                    detail: words.to_owned().into(),
                    tag: None,
                }
            } else {
                Row {
                    lead: Lead::Sign(Sign::Page),
                    name: memory::address(&url).unwrap_or_else(|| url.clone()).into(),
                    detail: "Open the site".into(),
                    tag: None,
                    pick: Pick::Go(url),
                }
            }
        });
        // An address written in full is that address. It is offered once,
        // and where it is open it is gone to.
        let whole = match &go {
            Some(Row {
                pick: Pick::Go(url),
                ..
            }) => {
                let address = memory::address(url);
                let same = |m: &Match| address.is_some() && m.row.address() == address;
                let at = found.iter().position(same);
                at.map(|at| found.remove(at))
            }
            _ => None,
        };
        let begins = found.iter().position(|m| m.goes).filter(|_| {
            self.field.agent != Some(true)
                && matches!(&go, Some(row) if matches!(row.pick, Pick::Search { .. }))
        });
        let begins = begins.map(|at| found.remove(at).row);
        let go = whole.map(|m| m.row).or(go);
        let mut rows: Vec<Row> = begins.into_iter().collect();
        if here && !self.store.link.private {
            let ask = Row {
                pick: Pick::Agent(words.to_owned()),
                lead: Lead::Sign(Sign::Agent),
                name: "Ask the agent".into(),
                detail: words.to_owned().into(),
                tag: None,
            };
            // The switch decides over the guess, and only one of the two is a
            // row.
            let asks = self.field.agent.unwrap_or_else(|| {
                matches!(
                    go,
                    Some(Row {
                        pick: Pick::Search { .. },
                        ..
                    })
                ) && self.is_question(words)
            });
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
        rows.extend(found.into_iter().take(FOUND).map(|m| m.row));
        if here {
            rows.push(Row {
                pick: Pick::Note(words.to_owned()),
                lead: Lead::Sign(Sign::Note),
                name: "Write a note".into(),
                detail: words.to_owned().into(),
                tag: None,
            });
        }
        rows
    }

    // Only edits can leave the field. Restoring a draft, focusing it and
    // refreshing local matches must never submit the words again.
    pub(super) fn suggest_web(&mut self, window: &gpui::Window, cx: &mut gpui::Context<Self>) {
        use zephium_core::{preferences::Preference, search::remote_query_allowed};
        self.field.suggestions = None;
        let settings = &self.store.state.settings;
        let words = self.field.text(cx);
        if self.store.link.private
            || !settings.value.enabled(Preference::Suggestions)
            || !window.is_window_active()
            || !self.field.focused(window, cx)
            || !matches!(
                self.field.rows.first().map(|r| &r.pick),
                Some(Pick::Search { .. })
            )
            || !remote_query_allowed(&words)
        {
            return;
        }
        let Some(source) = self.search_source() else {
            return;
        };
        let engine = settings.value.search_engine();
        let revision = settings.revision;
        let scope = self.store.scope().0;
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
                // Append only. Late web text never changes Return or becomes an address.
                let before = this.field.rows.len();
                for row in rows {
                    if let zephium_search::Action::Search(phrase, _) = row.action
                        && !phrase.eq_ignore_ascii_case(words.trim())
                        && let Some(url) = engine.search(&phrase)
                    {
                        this.field.rows.push(Row {
                            pick: Pick::Search {
                                url: url.into(),
                                words: phrase.clone(),
                            },
                            lead: Lead::Sign(Sign::Search),
                            name: phrase.into(),
                            detail: "Search the web".into(),
                            tag: None,
                        });
                    }
                }
                if this.field.rows.len() != before {
                    cx.notify();
                }
            });
        }));
    }

    fn is_question(&self, words: &str) -> bool {
        let profile = self.store.scope().0.profile;
        let field = zephium_search::Field::new(profile, []);
        matches!(
            field.understand(profile, words),
            Ok(zephium_search::Action::Question(_))
        )
    }

    /// Workflows by their command, and recording a new one.
    pub(super) fn commands(&self, typed: &str) -> Vec<Row> {
        let typed = typed.trim_start_matches('/').to_lowercase();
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
    fn find_pages(&self, words: &str) -> Vec<Match> {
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
            let named = page.title != page.address;
            found.push(Match {
                score: hit.score,
                goes: hit.goes,
                row: Row {
                    pick,
                    lead: self.site_lead(&page.url, &page.title),
                    name: page.title.clone().into(),
                    detail: if named {
                        page.address.clone()
                    } else {
                        String::new()
                    }
                    .into(),
                    tag,
                },
            });
        }
        found
    }

    /// With nothing typed: what a finished run made, and the workspaces the
    /// person was in last.
    pub(super) fn offer_recent(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .result_name()
            .map(|name| Row {
                pick: Pick::Result,
                lead: Lead::Sign(Sign::Answer),
                name,
                detail: "The agent finished this".into(),
                tag: None,
            })
            .into_iter()
            .collect();
        let active = &self.store.state.places.active;
        let mut recent: Vec<_> = active
            .iter()
            .filter(|w| Some(w.id) != self.workspace())
            .filter(|w| w.day.is_some() || side::chosen(w.title()).is_some())
            .collect();
        recent.sort_by_key(|w| std::cmp::Reverse(w.changed));
        rows.extend(recent.into_iter().take(FOUND).map(workspace_row));
        rows
    }
}

impl Row {
    /// The page it opens, as its address is read.
    fn address(&self) -> Option<String> {
        match &self.pick {
            Pick::Go(url) => memory::address(url),
            _ => Some(self.detail.to_string()).filter(|a| !a.is_empty()),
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
