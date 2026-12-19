//! What words in the field lead to.

use zephium_ui::parts::Lead;
use zephium_ui::sign::Sign;

use super::{card_sign, Pick, Row};
use crate::model::Title as _;
use crate::shell::{side, Shell};

/// The most things of the person's own the field offers at once.
const FOUND: usize = 5;

impl Shell {
    /// What words lead to: what they do themselves, then what is found here,
    /// then keeping them as a note.
    pub(super) fn offer(&mut self, words: &str, here: bool) -> Vec<Row> {
        let go = zephium_core::navigation::classify(words).map(|url| {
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
                }
            } else {
                Row {
                    lead: Lead::Sign(Sign::Page),
                    name: crate::media::site(&url)
                        .map(|site| format!("{site}{}", path_of(&url)))
                        .unwrap_or_else(|| url.clone())
                        .into(),
                    detail: "Open the site".into(),
                    pick: Pick::Go(url),
                }
            }
        });
        if !here {
            return go.into_iter().collect();
        }
        let ask = Row {
            pick: Pick::Agent(words.to_owned()),
            lead: Lead::Sign(Sign::Agent),
            name: "Ask the agent".into(),
            detail: words.to_owned().into(),
        };
        // The switch decides over the guess, and only one of the two is a row.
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
        let mut rows = vec![first];
        rows.extend(self.find(&words.to_lowercase()).into_iter().take(FOUND));
        rows.push(Row {
            pick: Pick::Note(words.to_owned()),
            lead: Lead::Sign(Sign::Note),
            name: "Write a note".into(),
            detail: words.to_owned().into(),
        });
        rows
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
            });
        }
        rows
    }

    /// The person's own things that `words` names: workflows, cards here,
    /// other workspaces, apps.
    fn find(&self, words: &str) -> Vec<Row> {
        let long = words.len() >= 3;
        let workflows = self.flow.workflows.iter();
        let mut rows: Vec<Row> = workflows
            .filter(|w| long && w.name.to_lowercase().contains(words))
            .map(workflow_row)
            .collect();
        let board = self.board.borrow();
        for card in self.cards() {
            let Some(face) = board.faces.get(&card.id) else {
                continue;
            };
            let address = face.url.as_deref().unwrap_or("").to_lowercase();
            if !face.title.to_lowercase().contains(words) && !address.contains(words) {
                continue;
            }
            rows.push(Row {
                pick: Pick::Card(card.id),
                lead: board
                    .icon(card.id, face.site.as_deref())
                    .map_or(Lead::Sign(card_sign(&card.kind)), Lead::Picture),
                name: face.title.clone(),
                detail: "On this canvas".into(),
            });
        }
        let places = &self.store.state.places;
        rows.extend(
            places
                .active
                .iter()
                .filter(|w| Some(w.id) != self.workspace())
                .filter(|w| w.title().to_lowercase().contains(words))
                .map(workspace_row),
        );
        for app in &places.apps {
            if app.title.to_lowercase().starts_with(words) {
                let site = crate::media::site(&app.url);
                rows.push(Row {
                    pick: Pick::App(app.id),
                    lead: board
                        .site_icon(site.as_deref().unwrap_or(""))
                        .map_or_else(|| Lead::Letter(app.title.clone().into()), Lead::Picture),
                    name: app.title.clone().into(),
                    detail: "App".into(),
                });
            }
        }
        rows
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
            })
            .into_iter()
            .collect();
        let active = &self.store.state.places.active;
        let mut recent: Vec<_> = active
            .iter()
            .filter(|w| Some(w.id) != self.workspace())
            .filter(|w| w.day.is_some() || side::chosen(&w.name).is_some())
            .collect();
        recent.sort_by_key(|w| std::cmp::Reverse(w.changed));
        rows.extend(recent.into_iter().take(FOUND).map(workspace_row));
        rows
    }
}

fn path_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.path().trim_end_matches('/').to_owned())
        .unwrap_or_default()
}

fn workflow_row(workflow: &crate::shell::flow::WorkflowItem) -> Row {
    Row {
        pick: Pick::Workflow(workflow.id),
        lead: Lead::Sign(Sign::Play),
        name: workflow.name.clone(),
        detail: workflow.command.clone(),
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
        detail: "Workspace".into(),
    }
}
