//! Bounded launcher search and asynchronous history reconciliation.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::store_reads::{BookmarkHit, Sources};
use zephium_core::home::{self, SearchId, SearchKind};
use zephium_core::search::{
    capacity_group, command_matches, host_completion, interleave_bookmarks, kind_capacity,
    match_quality, result_section, scoped_query, SearchScope, MAX_RESULTS,
};
use zephium_core::work::desk::{validate_desk_find, DeskCall, DeskReply, MAX_DESK_FIND_RESULTS};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

const MAX_ASYNC_SEARCH_QUERY_BYTES: usize = 4 * 1024;
const EMPTY_PANEL_TAB_LIMIT: usize = 5;

pub(super) struct PendingSearch {
    pub(super) generation: u64,
    pub(super) profile: ProfileId,
    pub(super) lookup_query: String,
    pub(super) display_query: String,
    pub(super) open_urls: std::collections::HashSet<String>,
    pub(super) base_results: Vec<SearchResult>,
}

#[derive(Default)]
pub(super) struct SearchState {
    pub(super) supplementary_pending: bool,
    pub(super) desk_pending: Option<Arc<AtomicBool>>,
    pub(super) query: String,
    pub(super) custom_url: String,
    pub(super) engine: zephium_core::search::SearchEngine,
    pub(super) shortcuts: zephium_core::search::ShortcutRegistry,
    /// Pages visited before are offered as places to go. An explicit
    /// history search still reads them.
    pub(super) include_history: bool,
    pub(super) context: Option<zephium_ipc::SearchContext>,
    /// The bound launcher is choosing a page for a mini window.
    pub(super) mini: bool,
    pub(super) results: Vec<SearchResult>,
    pub(super) pending: Option<PendingSearch>,
    pub(super) generation: u64,
}

impl Shell {
    fn publish_search(&mut self, mut results: SearchResults) {
        results.shortcut = (scoped_query(&results.query).0 == SearchScope::All)
            .then(|| {
                self.search
                    .shortcuts
                    .parse(&results.query)
                    .shortcut
                    .map(str::to_owned)
            })
            .flatten();
        let desk_scope = self.search_desk_scope();
        results.results.retain(|result| match &result.action {
            SearchAction::OpenDesk { .. } => desk_scope.is_some(),
            SearchAction::FocusDeskSearch { desk, .. } => desk_scope
                .is_some_and(|(profile, space)| self.selected_desk(profile, space) == Some(*desk)),
            _ => true,
        });
        if self.search.mini {
            results
                .results
                .retain(|result| matches!(result.action, SearchAction::OpenUrl { .. }));
        }
        let recent_tabs = results.query.trim().is_empty()
            && self.search.context.is_some()
            && !self.search_is_newtab();
        let mut identities = std::collections::HashSet::new();
        results.results.retain(|result| {
            identities.insert(match &result.action {
                SearchAction::OpenNote { id } => format!("note:{id}"),
                SearchAction::ActivateTab { id } => format!("tab:{id}"),
                SearchAction::OpenDesk { id } => format!("desk:{id}"),
                SearchAction::FocusDeskSearch { id, .. } => format!("desk_search:{id}"),
                SearchAction::OpenUrl { url } => format!("url:{url}"),
                SearchAction::RunCommand { id } => format!("command:{id}"),
            })
        });
        // Sections carry a fixed presentation order and each result is already
        // pushed in its section's own preference order, so a stable sort by
        // section alone settles the list. A late note or suggestion therefore
        // extends its own section instead of re-ranking rows the user is
        // already reading. Within Search the typed action is pushed first and
        // stays first; that is the action Enter runs.
        results
            .results
            .sort_by_key(|result| result_section(&result.kind));
        results.completion = self.promote_search_hit(&results.query, &mut results.results);
        let mut taken = std::collections::HashMap::new();
        results.results.retain(|result| {
            let group = capacity_group(&result.kind);
            let count = taken.entry(group.to_owned()).or_insert(0);
            *count += 1;
            let capacity = if recent_tabs && group == "tab" {
                EMPTY_PANEL_TAB_LIMIT
            } else {
                kind_capacity(group)
            };
            *count <= capacity
        });
        results.results.truncate(MAX_RESULTS);
        results.pending = self.search.pending.is_some()
            || self.search.supplementary_pending
            || self
                .search
                .desk_pending
                .as_ref()
                .is_some_and(|pending| pending.load(Ordering::Relaxed));
        self.search.results = results.results.clone();
        self.publish_icons();
        (self.emit)(Projection::Search(results));
    }

    fn promote_search_hit(&self, query: &str, results: &mut [SearchResult]) -> Option<String> {
        let (scope, typed) = scoped_query(query);
        if scope != SearchScope::All || self.search.shortcuts.parse(query).shortcut.is_some() {
            return None;
        }
        let (index, completion, _) = results
            .iter()
            .enumerate()
            .filter(|(_, result)| result.kind == "tab")
            .filter_map(|(index, result)| {
                let completion = match &result.action {
                    SearchAction::ActivateTab { id } => {
                        self.items.tab(ItemId::parse(id)?)?.url.as_ref()?.as_str()
                    }
                    SearchAction::OpenUrl { url } => url,
                    _ => return None,
                };
                let quality = match_quality(typed, &result.title, completion);
                Some((index, host_completion(typed, completion)?, quality))
            })
            .max_by_key(|(index, _, quality)| (*quality, std::cmp::Reverse(*index)))?;
        let target = usize::from(
            results
                .first()
                .is_some_and(|result| matches!(result.kind.as_str(), "search" | "url")),
        );
        results[target..=index].rotate_right(1);
        Some(completion)
    }

    fn search_desk_scope(&self) -> Option<(ProfileId, SpaceId)> {
        let window = self.windows.focused()?;
        let (profile, space) = (window.profile, window.space);
        (self.home_on()
            && !self.search.mini
            && self
                .profiles
                .get(profile)
                .is_some_and(|profile| profile.kind != ProfileKind::Incognito)
            && !self.profile_deletion_quarantines(profile)
            && !self.degraded_storage_profiles.contains(&profile)
            && self
                .spaces
                .get(space)
                .is_some_and(|space| space.profile == profile))
        .then_some((profile, space))
    }

    fn search_desk_names(&mut self, profile: ProfileId, space: SpaceId, query: &str) {
        let (Some(queue), Some(context)) = (self.self_queue.clone(), self.search.context.clone())
        else {
            return;
        };
        let limit = MAX_DESK_FIND_RESULTS as u16;
        if validate_desk_find(query, limit).is_err() {
            return;
        }
        let query = query.to_owned();
        let display_query = self.search.query.clone();
        let pending = Arc::new(AtomicBool::new(true));
        let settled = pending.clone();
        if self
            .store
            .work_document(
                profile,
                WorkRequest::Desk {
                    call: DeskCall::Find {
                        space,
                        query: query.clone(),
                        limit,
                    },
                    space_available: true,
                },
                Box::new(move |reply| {
                    let desks = match reply {
                        Ok(WorkReply::Desk(
                            DeskReply::Found(desks)
                            | DeskReply::FoundWithHeld { matches: desks, .. },
                        )) => desks,
                        _ => Vec::new(),
                    };
                    let mut matches: Vec<_> = desks
                        .into_iter()
                        .take(MAX_DESK_FIND_RESULTS)
                        .filter(|desk| desk.space == space)
                        .filter_map(|desk| {
                            let name = if desk.title.trim().is_empty() {
                                desk.name.or_else(|| desk.requests.into_iter().next())?
                            } else {
                                desk.title
                            };
                            let rank = match_quality(&query, &name, "");
                            (rank > 0).then_some((rank, desk.id, name))
                        })
                        .collect();
                    matches.sort_by_key(|(rank, _, _)| std::cmp::Reverse(*rank));
                    let results: Vec<_> = matches
                        .into_iter()
                        .take(kind_capacity("desk"))
                        .map(|(_, id, title)| SearchResult {
                            kind: "desk".into(),
                            title,
                            detail: String::new(),
                            icon: None,
                            action: SearchAction::OpenDesk { id },
                        })
                        .collect();
                    settled.store(false, Ordering::Relaxed);
                    let _ = queue.try_push(Command::SearchAdditional {
                        context: Box::new(context),
                        query: display_query,
                        results,
                    });
                }),
            )
            .is_ok()
        {
            self.search.desk_pending = Some(pending);
        }
    }

    fn search_desk_queries(
        &self,
        profile: ProfileId,
        space: SpaceId,
        query: &str,
    ) -> Vec<SearchResult> {
        let Some(desk) = self.selected_desk(profile, space) else {
            return Vec::new();
        };
        let normalized = home::normalized(query);
        let mut matches: Vec<_> = self
            .home
            .searches
            .in_scope(profile, space)
            .rev()
            .filter(|search| {
                search.kind != SearchKind::Address
                    && self.home_desk_for_search(search.id) == Some(desk)
            })
            .filter_map(|search| {
                let rank = match_quality(query, &search.text, "");
                (rank > 0 && home::normalized(&search.text) != normalized).then_some((rank, search))
            })
            .collect();
        matches.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        matches
            .into_iter()
            .take(kind_capacity("desk_search"))
            .map(|(_, search)| SearchResult {
                kind: "desk_search".into(),
                title: search.text.clone(),
                detail: search.at_ms.to_string(),
                icon: None,
                action: SearchAction::FocusDeskSearch {
                    desk,
                    id: search.id.to_string(),
                },
            })
            .collect()
    }

    pub(super) fn search_supplementary_finished(
        &mut self,
        context: zephium_ipc::SearchContext,
        query: String,
    ) {
        if self.search.context.as_ref() != Some(&context)
            || self.search.query != query
            || !self.search_context_current(&context)
        {
            return;
        }
        self.search.supplementary_pending = false;
        self.publish_search(SearchResults {
            shortcut: None,
            pending: false,
            completion: None,
            context: Some(context),
            query,
            results: self.search.results.clone(),
        });
    }

    pub(super) fn search_additional(
        &mut self,
        context: zephium_ipc::SearchContext,
        query: String,
        results: Vec<SearchResult>,
    ) {
        if self.search.context.as_ref() != Some(&context)
            || self.search.query != query
            || !self.search_context_current(&context)
        {
            return;
        }
        let desk_scope = self.search_desk_scope().is_some();
        let results: Vec<_> = results
            .into_iter()
            .take(6)
            .filter(|result| {
                result.title.len() <= 1024
                    && result.detail.len() <= 1024
                    && result.icon.is_none()
                    && match &result.action {
                        SearchAction::OpenNote { id } => {
                            result.kind == "note" && zephium_core::resources::valid_id(id)
                        }
                        SearchAction::OpenUrl { url } => {
                            result.kind == "suggestion" && navigation::is_allowed_str(url)
                        }
                        SearchAction::OpenDesk { .. } => result.kind == "desk" && desk_scope,
                        _ => false,
                    }
            })
            .collect();
        if let Some(pending) = &mut self.search.pending {
            pending.base_results.extend(results.clone());
        }
        let mut combined = self.search.results.clone();
        combined.extend(results);
        self.publish_search(SearchResults {
            shortcut: None,
            pending: false,
            completion: None,
            context: Some(context),
            query,
            results: combined,
        });
    }

    pub(super) fn search_scoped(
        &mut self,
        query: &str,
        context: zephium_ipc::SearchContext,
        mini: bool,
    ) {
        if !self.search_context_current(&context) {
            return;
        }
        // The launcher's page stays mounted between presentations and keeps
        // the rasters it was sent, so a new session needs none of them again.
        // Only a page that has been loaded afresh starts empty (`PanelLoaded`).
        self.search.supplementary_pending = !query.trim().is_empty();
        self.search.query = query.to_owned();
        self.search.context = Some(context);
        // A private session's tabs and history must not become a regular
        // Mini page's address.
        self.search.mini = mini && !self.private_shown();
        self.search(query);
    }

    /// Search results reach New Tab through chrome and the launcher through
    /// the panel, so their icons must be delivered to the same webview.
    fn search_surface(&self) -> zephium_ipc::IconSurface {
        if self.search_is_newtab() {
            zephium_ipc::IconSurface::Chrome
        } else {
            zephium_ipc::IconSurface::Panel
        }
    }

    /// The bound surface is New Tab rather than the floating launcher.
    fn search_is_newtab(&self) -> bool {
        self.search
            .context
            .as_ref()
            .is_some_and(|context| context.session_id.starts_with("newtab:"))
    }

    fn search_context_current(&self, context: &zephium_ipc::SearchContext) -> bool {
        self.windows.focused().is_some_and(|window| {
            if let Some(tab) = context.session_id.strip_prefix("newtab:") {
                let Some(id) = tab.split_once(':').and_then(|(id, _)| ItemId::parse(id)) else {
                    return false;
                };
                if window.active != Some(id)
                    || self.items.tab(id).is_none_or(|tab| tab.url.is_some())
                    || self.active_browser_page().is_some()
                {
                    return false;
                }
            }
            window.id.to_string() == context.window_id
                && window.profile.to_string() == context.profile_id
                && window.space.to_string() == context.space_id
        })
    }

    pub(super) fn cancel_scoped_search(&mut self, session_id: &str) {
        if self
            .search
            .context
            .as_ref()
            .is_some_and(|context| context.session_id == session_id)
        {
            self.search.pending = None;
            self.search.desk_pending = None;
            self.search.supplementary_pending = false;
            self.search.context = None;
            self.search.mini = false;
            self.search.results.clear();
        }
    }

    pub(super) fn operation_run_search_action(
        &mut self,
        context: zephium_ipc::SearchContext,
        action: SearchAction,
        background: bool,
        replace: Option<String>,
        new_mini: bool,
    ) -> OperationDisposition {
        if !self.search_context_current(&context)
            || !self
                .search
                .context
                .as_ref()
                .is_some_and(|current| current.same_search(&context))
            || !self
                .search
                .results
                .iter()
                .any(|result| result.action == action)
            || (matches!(
                action,
                SearchAction::OpenDesk { .. } | SearchAction::FocusDeskSearch { .. }
            ) && self.search_desk_scope().is_none())
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let mut asked: Option<Option<String>> = None;
        if let SearchAction::OpenUrl { url } = &action {
            if let Some(result) = self
                .search
                .results
                .iter()
                .find(|result| result.action == action)
            {
                let parsed = self.search.shortcuts.parse(&self.search.query);
                let query = if result.kind == "suggestion" {
                    Some(result.title.as_str())
                } else if result.kind == "search" {
                    Some(parsed.query.as_ref())
                } else {
                    None
                };
                asked = match (query, result.kind.as_str()) {
                    (Some(query), _) => Some(Some(query.to_owned())),
                    (None, "url" | "history" | "search_history") => Some(None),
                    _ => None,
                };
                if let Some(query) = query {
                    if let Some(profile) = ProfileId::parse(&context.profile_id) {
                        if self.profiles.get(profile).is_some_and(|profile| {
                            profile.kind != zephium_core::profiles::ProfileKind::Incognito
                        }) {
                            self.store
                                .record_search(profile, query.to_owned(), url.clone());
                        }
                    }
                }
            }
        }
        let newtab = context.session_id.starts_with("newtab:");
        if background && !newtab {
            if let SearchAction::OpenUrl { url } = action {
                // The search stays alive: the launcher remains open on these
                // results, and the next row the user sends must still admit.
                return self.operation_open_url_background(url);
            }
        }
        self.cancel_scoped_search(&context.session_id);
        match action {
            SearchAction::OpenDesk { id } => {
                use zephium_ipc::work::WorkFailureV1;
                match self.desk_intent(DeskIntentV1::Open { id }) {
                    DeskResponseV1::Selected { .. } => operation_result(
                        OperationOutcome::Applied,
                        OperationReason::MutationApplied,
                    ),
                    DeskResponseV1::Error {
                        error: WorkFailureV1::OutcomeUnknown,
                    } => operation_result(
                        OperationOutcome::Deferred,
                        OperationReason::StoreOutcomeUnknown,
                    ),
                    _ => operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::StoreAdmissionRejected,
                    ),
                }
            }
            SearchAction::FocusDeskSearch { desk, id } => {
                let search = self.search_desk_scope().and_then(|(profile, space)| {
                    let id = SearchId::parse(&id)?;
                    (self.selected_desk(profile, space) == Some(desk)
                        && self.home_desk_for_search(id) == Some(desk))
                    .then_some(id)
                });
                search.map_or_else(
                    || operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope),
                    |search| self.home_intent(crate::home::HomeCommand::FocusSearch { search }),
                )
            }
            SearchAction::OpenNote { id } => {
                (self.emit)(Projection::OpenNote {
                    profile: context.profile_id,
                    id,
                });
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            SearchAction::ActivateTab { id } => ItemId::parse(&id).map_or_else(
                || operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput),
                |id| self.operation_activate_visible(id),
            ),
            SearchAction::OpenUrl { url } => {
                if let Some(id) = context
                    .session_id
                    .strip_prefix("newtab:")
                    .and_then(|value| value.split_once(':'))
                    .and_then(|(id, _)| ItemId::parse(id))
                {
                    self.home_run(id, &context, asked, url)
                } else if let Some(id) = replace
                    .as_deref()
                    .and_then(ItemId::parse)
                    .filter(|id| self.windows.focused().and_then(|w| w.active) == Some(*id))
                {
                    // The launcher stood in for the page's own address field.
                    self.operation_navigate(id, url)
                } else if replace
                    .as_deref()
                    .and_then(ItemId::parse)
                    .and_then(|id| self.mini_window_of(id))
                    .is_some_and(|window| self.navigate_mini(window, &url))
                    || (new_mini && !self.private_shown() && self.open_mini(url.clone()))
                {
                    operation_result(OperationOutcome::Applied, OperationReason::OpenedInMini)
                } else {
                    self.operation_open_url(url, true)
                }
            }
            SearchAction::RunCommand { id } if id.starts_with("theme.") => {
                self.operation_set_app_setting("appearance".into(), id[6..].into())
            }
            SearchAction::RunCommand { id }
                if matches!(id.as_str(), "split.choose" | "sidebar.toggleCompact") =>
            {
                (self.emit)(Projection::UiCommand(id));
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            SearchAction::RunCommand { id } => self.operation_run_command(&id),
        }
    }

    /// A row run from New Tab's field: on Home, a search may stay there as a
    /// map, and what it opens is remembered with the search.
    fn home_run(
        &mut self,
        id: ItemId,
        context: &zephium_ipc::SearchContext,
        asked: Option<Option<String>>,
        url: String,
    ) -> OperationDisposition {
        if let Some(source) = context.source_moment.as_deref() {
            let valid = self.is_home_tab(id)
                && asked.as_ref().is_some_and(Option::is_some)
                && self.windows.focused().is_some_and(|window| {
                    self.selected_desk(window.profile, window.space)
                        .is_some_and(|desk| {
                            self.desk_validate_source(window.profile, desk, source)
                                .is_ok()
                        })
                });
            if !valid {
                return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
            }
        }
        if !self.is_home_tab(id) {
            return self.operation_navigate(id, url);
        }
        if let Some(Some(query)) = &asked {
            if let Some(stayed) = self.home_try_map(context, query, &url) {
                return stayed;
            }
        }
        let opened = self.operation_navigate(id, url.clone());
        if matches!(
            opened.outcome,
            OperationOutcome::Applied | OperationOutcome::Deferred
        ) {
            let saved = match &asked {
                Some(Some(query)) => self.home_ran(
                    id,
                    super::home::HomeAsk::Search(query, context.source_moment.as_deref()),
                    &url,
                ),
                Some(None) => self.home_ran(id, super::home::HomeAsk::Address, &url),
                None => Ok(()),
            };
            if let Err(disposition) = saved {
                return disposition;
            }
        }
        opened
    }

    pub(super) fn search(&mut self, query: &str) {
        let Some(window) = self.windows.focused() else {
            return;
        };
        let profile = window.profile;
        let (scope, scoped) = scoped_query(query);
        let parsed = self.search.shortcuts.parse(query);
        let shortcut = if scope == SearchScope::All {
            parsed
                .shortcut
                .and_then(|id| self.search.shortcuts.get(id))
                .cloned()
        } else {
            None
        };
        let q = if shortcut.is_some() {
            parsed.query.as_ref()
        } else {
            scoped
        };
        let blank = query.trim().is_empty();
        let newtab = self.search_is_newtab();
        let mut tabs =
            if matches!(scope, SearchScope::All | SearchScope::Tabs) && !(blank && newtab) {
                self.visible_tab_order(window)
            } else {
                Vec::new()
            };
        // A blank tab is not a site, and it must not use up a row.
        if self.search.mini {
            tabs.retain(|id| {
                self.items
                    .tab(*id)
                    .and_then(|tab| tab.url.as_ref())
                    .is_some_and(|url| navigation::is_allowed_str(url.as_str()))
            });
        }
        tabs.sort_by_key(|id| std::cmp::Reverse(self.residency.last_focus.get(id).copied()));
        let mut results = Vec::new();
        self.search.generation = self.search.generation.wrapping_add(1);
        if self.search.generation == 0 {
            self.search.generation = 1;
        }
        let generation = self.search.generation;
        self.search.pending = None;
        self.search.desk_pending = None;

        if q.is_empty() && shortcut.is_none() {
            let desk = self.selected_desk(profile, window.space);
            let recent_pages = blank
                && self.search.context.is_some()
                && tabs
                    .iter()
                    .any(|id| self.items.tab(*id).is_some_and(|tab| tab.url.is_some()));
            results.extend(
                tabs.iter()
                    .filter(|id| {
                        !blank
                            || desk.is_none()
                            || self.desk_sidebar_membership(window, **id) == desk
                    })
                    .filter_map(|id| {
                        self.items
                            .tab(*id)
                            .filter(|tab| !recent_pages || tab.url.is_some())
                            .map(|t| {
                                tab_result(
                                    *id,
                                    t,
                                    self.icon_ref(self.search_surface(), t, Some(profile)),
                                    self.search.mini,
                                )
                            })
                    })
                    .take(EMPTY_PANEL_TAB_LIMIT),
            );
        } else {
            let matched: Vec<(ItemId, &TabState)> = tabs
                .iter()
                .filter_map(|id| self.items.tab(*id).map(|t| (*id, t)))
                // A blank tab or the desk itself is no place to go.
                .filter(|(id, _)| !self.is_untouched_new_tab(*id) && !self.is_home_tab(*id))
                .filter(|(_, t)| {
                    match_quality(q, &t.title, t.url.as_ref().map_or("", |url| url.as_str())) > 0
                })
                .take(4)
                .collect();
            let open_urls: std::collections::HashSet<String> = matched
                .iter()
                .filter_map(|(_, t)| t.url.as_ref().map(ToString::to_string))
                .collect();
            results.extend(matched.iter().map(|(id, t)| {
                tab_result(
                    *id,
                    t,
                    self.icon_ref(self.search_surface(), t, Some(profile)),
                    self.search.mini,
                )
            }));

            let typed_url = (scope == SearchScope::All)
                .then(|| {
                    self.search.shortcuts.resolve(
                        query,
                        self.search.engine,
                        &self.search.custom_url,
                    )
                })
                .flatten();
            let desk_scope = (shortcut.is_none()
                && typed_url.is_some()
                && q.len() <= MAX_ASYNC_SEARCH_QUERY_BYTES
                && !q.chars().any(char::is_control))
            .then(|| self.search_desk_scope())
            .flatten();
            if let Some(url) = typed_url {
                if shortcut.is_some() || navigation::is_query(q) {
                    results.push(SearchResult {
                        kind: "search".into(),
                        title: if q.is_empty() {
                            shortcut.as_ref().map_or("", |item| item.name.as_str())
                        } else {
                            q
                        }
                        .into(),
                        detail: shortcut
                            .as_ref()
                            .map_or(self.search.engine.name(), |item| item.name.as_str())
                            .into(),
                        icon: None,
                        action: SearchAction::OpenUrl {
                            url: url.to_string(),
                        },
                    });
                } else {
                    results.push(SearchResult {
                        kind: "url".into(),
                        title: format!("Open {url}"),
                        detail: "New Tab".into(),
                        icon: self.icon_ref_for_url(self.search_surface(), profile, url.as_str()),
                        action: SearchAction::OpenUrl {
                            url: url.to_string(),
                        },
                    });
                }
            }

            if let Some((profile, space)) = desk_scope {
                results.extend(self.search_desk_queries(profile, space, q));
                self.search_desk_names(profile, space, q);
            }

            let spreadable = self.spreadable_front();
            results.extend(
                commands::REGISTRY
                    .iter()
                    .filter(|_| !newtab || self.home_on())
                    .filter(|_| matches!(scope, SearchScope::All | SearchScope::Commands))
                    .filter(|c| {
                        c.id != "launcher.toggle"
                            && !matches!(c.group, commands::Group::Work | commands::Group::Keys)
                            && commands::feature_of(c.id).is_none_or(|feature| {
                                zephium_core::preferences::feature_enabled(
                                    |key| self.store.app_setting(key),
                                    feature,
                                )
                            })
                    })
                    .filter(|c| c.id != "page.spread" || spreadable)
                    .filter(|c| command_matches(q, c.title))
                    .take(3)
                    .map(|c| SearchResult {
                        kind: "command".into(),
                        title: c.title.into(),
                        detail: c.default_accelerator().unwrap_or_default().into(),
                        icon: None,
                        action: SearchAction::RunCommand { id: c.id.into() },
                    }),
            );

            // Caps belong to `publish_search`, which alone sees the merged
            // set. Trimming here would discard a local match before a late
            // provider could be weighed against it.
            // Project local tab/URL/command matches immediately. History is
            // presentation-only and arrives asynchronously; the exact query
            // generation below prevents a slow old result replacing newer UI.
            self.publish_search(SearchResults {
                shortcut: None,
                pending: false,
                completion: None,
                context: self.search.context.clone(),
                query: query.into(),
                results: results.clone(),
            });
            // Saved pages are a choice the user made, so they are offered
            // whether or not visited pages are; `@history` looks at visits
            // alone.
            let sources = Sources {
                history: scope == SearchScope::History || self.search.include_history,
                bookmarks: scope == SearchScope::All
                    && self.profiles.get(profile).is_some_and(|profile| {
                        profile.kind != zephium_core::profiles::ProfileKind::Incognito
                    }),
            };
            if q.len() > MAX_ASYNC_SEARCH_QUERY_BYTES
                || !matches!(scope, SearchScope::All | SearchScope::History)
                || !(sources.history || sources.bookmarks)
            {
                return;
            }
            self.search.pending = Some(PendingSearch {
                generation,
                profile,
                lookup_query: q.to_owned(),
                display_query: query.to_owned(),
                open_urls,
                base_results: results,
            });
            if let Some(reads) = &self.store_reads {
                if !reads.request_history(generation, profile, q.to_owned(), sources) {
                    self.search.pending = None;
                }
            } else {
                #[cfg(test)]
                {
                    let (hits, bookmarks) =
                        crate::store_reads::read_suggestions(&*self.store, profile, q, sources);
                    self.on_store_read(StoreReadResult::History {
                        generation,
                        profile,
                        query: q.to_owned(),
                        hits,
                        bookmarks,
                    });
                }
                #[cfg(not(test))]
                {
                    // Production construction always installs the reader.
                    // Keep this defensive branch nonblocking if a future
                    // internal constructor violates that invariant.
                    self.search.pending = None;
                }
            }
            return;
        }

        self.publish_search(SearchResults {
            shortcut: None,
            pending: false,
            completion: None,
            context: self.search.context.clone(),
            query: query.into(),
            results,
        });
    }

    pub(super) fn on_history_read(
        &mut self,
        generation: u64,
        profile: ProfileId,
        query: String,
        hits: Vec<zephium_core::ports::store::HistoryHit>,
        bookmarks: Vec<BookmarkHit>,
    ) {
        if self
            .search
            .context
            .as_ref()
            .is_some_and(|context| !self.search_context_current(context))
        {
            return;
        }
        let exact = self.search.pending.as_ref().is_some_and(|pending| {
            pending.generation == generation
                && pending.profile == profile
                && pending.lookup_query == query
        });
        if !exact {
            return;
        }
        let Some(pending) = self.search.pending.take() else {
            return;
        };
        if self
            .windows
            .focused()
            .is_none_or(|window| window.profile != profile)
        {
            return;
        }

        // Treat even our own store adapter as a serialization boundary: cap
        // cardinality, revalidate URLs, sanitize titles, and deduplicate before
        // values reach privileged launcher markup.
        let mut results = pending.base_results;
        let mut seen = pending.open_urls;
        let rank = |title: &str, url: &str| match_quality(&pending.lookup_query, title, url);
        // A saved page is claimed before the visits, so the same address
        // shown as both appears once, as the bookmark.
        let mut saved = Vec::new();
        for hit in bookmarks.into_iter().take(10) {
            let quality = rank(&hit.title, &hit.url);
            if quality == 0
                || !navigation::is_allowed_str(&hit.url)
                || !seen.insert(hit.url.clone())
            {
                continue;
            }
            saved.push((
                quality,
                SearchResult {
                    kind: "bookmark".into(),
                    title: if hit.title.is_empty() {
                        hit.url.clone()
                    } else {
                        hit.title
                    },
                    detail: hit.url.clone(),
                    icon: None,
                    action: SearchAction::OpenUrl { url: hit.url },
                },
            ));
        }
        let mut visited = Vec::new();
        let mut past_search = None;
        for hit in hits.into_iter().take(10) {
            if !navigation::is_allowed_str(&hit.url) || !seen.insert(hit.url.clone()) {
                continue;
            }
            let title = zephium_core::item::sanitize_page_title(&hit.title);
            let quality = rank(&title, &hit.url);
            let is_search = zephium_core::search::is_search_url(&hit.url);
            if is_search && past_search.is_some() {
                continue;
            }
            let result = SearchResult {
                kind: if is_search {
                    "search_history"
                } else {
                    "history"
                }
                .into(),
                title: if title.is_empty() {
                    hit.url.clone()
                } else {
                    title
                },
                detail: hit.url.clone(),
                icon: self.icon_ref_for_url(self.search_surface(), profile, &hit.url),
                action: SearchAction::OpenUrl { url: hit.url },
            };
            if is_search {
                past_search = Some(result);
            } else {
                visited.push((quality, result));
            }
        }
        results.extend(interleave_bookmarks(saved, visited));
        results.extend(past_search);
        // Only stored hits are asked for icons: a typed address changes with
        // every keystroke and must never reach the network as a probe.
        self.want_icons(
            self.search_surface(),
            profile,
            results
                .iter()
                .filter(|result| result.icon.is_none() && matches!(result.kind.as_str(), "history"))
                .map(|result| result.detail.as_str()),
        );
        self.publish_search(SearchResults {
            shortcut: None,
            pending: false,
            completion: None,
            context: self.search.context.clone(),
            query: pending.display_query,
            results,
        });
    }
}

fn tab_result(
    id: ItemId,
    tab: &TabState,
    icon: Option<zephium_ipc::IconRef>,
    mini: bool,
) -> SearchResult {
    let detail = tab
        .url
        .as_ref()
        .and_then(|u| u.host_str().map(ToString::to_string))
        .unwrap_or_default();
    SearchResult {
        kind: "tab".into(),
        title: tab.title.clone(),
        detail,
        icon,
        action: match tab.url.as_ref().filter(|_| mini) {
            // The tab stays where it is; its site opens in the mini window.
            Some(url) => SearchAction::OpenUrl {
                url: url.to_string(),
            },
            None => SearchAction::ActivateTab { id: id.to_string() },
        },
    }
}
