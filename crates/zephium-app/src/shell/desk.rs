use std::collections::{HashMap, HashSet};
use std::time::Duration;
use zephium_core::work::threads::ThreadAction;

use zephium_core::home::{clipped, MapId, Origin, Page, PageRow, Search, SearchId, SearchKind};
use zephium_core::windows::Window;
use zephium_core::work::desk::{
    DeskAttachmentEdit, DeskCall, DeskContents, DeskErasure, DeskPage, DeskPageAdmission,
    DeskPictureKey, DeskPictureMime, DeskPictureName, DeskPictureNode, DeskReply, DeskSearch,
    DeskSearchBody, DeskTabPage, DeskThingKind, DeskViewChange, TabDesk, MAX_DESKS_PER_ERASURE,
    MAX_DESKS_PER_PROFILE, MAX_DESK_PAGE_HOST_BYTES, MAX_DESK_PAGE_TITLE_BYTES, MAX_DESK_TAB_PAGES,
};
use zephium_core::work::environment::{
    normalize_environment_title, WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentIntent,
    WorkEnvironmentReply,
};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_core::work::{DeskPageId, WorkCommandId, WorkEnvironmentId, WorkError};
use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

use super::*;

#[path = "desk_agents.rs"]
mod agents;
use crate::home::{DeskCanvasNotes, DeskProjection, HomeCommand, MapRestore, Reply};
use zephium_core::ids::ResourceId;
use zephium_core::notes::{DeskNoteTitles, NoteCall, NoteError, NoteResponse};

type CanvasScope = (WindowId, ProfileId, SpaceId, WorkEnvironmentId);

const DESK_STORE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_ERASURE_BATCHES: usize = MAX_DESKS_PER_PROFILE.div_ceil(MAX_DESKS_PER_ERASURE);
const PLAIN_BODY: &str = r#"{"v":1}"#;
const PENDING_MAP_BODY: &str = r#"{"v":1,"pending":true}"#;

#[derive(Default, PartialEq, Eq)]
struct VerifiedDesks {
    map_tabs: HashMap<ItemId, bool>,
    names: HashMap<WorkEnvironmentId, String>,
    tabs: HashMap<ItemId, TabDesk>,
    listed: HashSet<(SpaceId, WorkEnvironmentId)>,
}

#[derive(Default)]
struct AgentChanges {
    scope: Option<(ProfileId, SpaceId)>,
    desks: HashSet<WorkEnvironmentId>,
}

impl AgentChanges {
    fn mark(&mut self, scope: (ProfileId, SpaceId), desk: WorkEnvironmentId) -> bool {
        if self.scope != Some(scope) {
            self.scope = Some(scope);
            self.desks.clear();
        }
        self.desks.len() < MAX_DESKS_PER_PROFILE && self.desks.insert(desk)
    }

    fn observed(&mut self, scope: (ProfileId, SpaceId)) {
        if self.scope == Some(scope) {
            self.desks.clear();
        }
    }
}

#[derive(Default)]
pub(super) struct Desks {
    active: Option<(ProfileId, SpaceId, WorkEnvironmentId)>,
    closing: Option<(ItemId, TabDesk, Option<ItemId>)>,
    verified: HashMap<ProfileId, VerifiedDesks>,
    searches: HashMap<SearchId, WorkEnvironmentId>,
    failed: HashSet<SearchId>,
    unsaved: HashSet<SearchId>,
    agents: AgentChanges,
    pub(super) scroll_restore: HashMap<ItemId, (String, i32)>,
}

impl Shell {
    pub(super) fn selected_desk(
        &self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Option<WorkEnvironmentId> {
        self.home.desks.active.and_then(|(owner, current, desk)| {
            (self.home_on()
                && self.desk_profile(profile)
                && (owner, current) == (profile, space)
                && self
                    .home
                    .desks
                    .verified
                    .get(&profile)
                    .is_some_and(|roster| roster.listed.contains(&(space, desk))))
            .then_some(desk)
        })
    }

    fn desk_profile(&self, profile: ProfileId) -> bool {
        self.profiles
            .get(profile)
            .is_some_and(|profile| profile.kind != ProfileKind::Incognito)
            && !self.profile_deletion_quarantines(profile)
            && !self.degraded_storage_profiles.contains(&profile)
    }

    pub(super) fn desk_store(
        &self,
        profile: ProfileId,
        request: WorkRequest,
    ) -> Result<WorkReply, WorkError> {
        if !self.desk_profile(profile) {
            return Err(WorkError::ProfileUnavailable);
        }
        let deadline = std::time::Instant::now() + DESK_STORE_TIMEOUT;
        let notify = !matches!(
            &request,
            WorkRequest::Desk {
                call: DeskCall::ReconcileTabClaims { .. },
                ..
            }
        );
        let canvas_space = match &request {
            WorkRequest::Desk {
                call: DeskCall::CanvasView { space, .. } | DeskCall::CanvasAttachment { space, .. },
                ..
            } => Some(*space),
            _ => None,
        };
        let queue = self.self_queue.clone();
        let (done, reply) = std::sync::mpsc::sync_channel(1);
        self.store.work_document(
            profile,
            request,
            Box::new(move |outcome| {
                let reconcile = notify
                    && (std::time::Instant::now() >= deadline
                        || outcome
                            .as_ref()
                            .is_err_and(|error| *error == WorkError::OutcomeUnknown));
                let canvas_changed = canvas_space.filter(|_| {
                    reconcile
                        && matches!(
                            &outcome,
                            Ok(WorkReply::Desk(DeskReply::CanvasApplied {
                                replayed: false,
                                ..
                            }))
                        )
                });
                let _ = done.try_send(outcome);
                if reconcile {
                    if let Some(queue) = queue {
                        if let Some(space) = canvas_changed {
                            let _ = queue.try_push(Command::Home(Box::new(
                                HomeCommand::DeskCanvasChanged { profile, space },
                            )));
                        } else {
                            let _ = queue.try_push(Command::DeskStoreSettled(profile));
                        }
                    }
                }
            }),
        )?;
        reply
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .map_err(|_| WorkError::OutcomeUnknown)?
    }

    fn desk_call(&mut self, profile: ProfileId, call: DeskCall) -> Result<DeskReply, WorkError> {
        let space = match &call {
            DeskCall::Delete { space, .. }
            | DeskCall::DeleteSpace { space }
            | DeskCall::HeldMove { space, .. }
            | DeskCall::Find { space, .. }
            | DeskCall::Canvas { space, .. }
            | DeskCall::CanvasView { space, .. }
            | DeskCall::CanvasAttachment { space, .. } => self
                .spaces
                .get(*space)
                .is_some_and(|owner| owner.profile == profile),
            _ => false,
        };
        let result = self.desk_request(profile, call, space);
        self.desk_observe_store(profile, &result);
        result
    }

    fn desk_request(
        &self,
        profile: ProfileId,
        call: DeskCall,
        space_available: bool,
    ) -> Result<DeskReply, WorkError> {
        match self.desk_store(
            profile,
            WorkRequest::Desk {
                call,
                space_available,
            },
        )? {
            WorkReply::Desk(reply) => Ok(reply),
            _ => Err(WorkError::Unavailable),
        }
    }

    pub(super) fn desk_observe_store<T>(
        &mut self,
        profile: ProfileId,
        result: &Result<T, WorkError>,
    ) {
        if matches!(
            result,
            Err(WorkError::Unavailable | WorkError::ProfileUnavailable | WorkError::OutcomeUnknown)
        ) {
            self.desk_invalidate_roster(profile);
        }
    }

    fn desk_invalidate_roster(&mut self, profile: ProfileId) {
        if self.home.desks.verified.remove(&profile).is_some() {
            self.project_items();
        }
    }

    fn desk_environment(
        &mut self,
        profile: ProfileId,
        call: WorkEnvironmentCall,
    ) -> Result<WorkEnvironmentReply, WorkError> {
        let space_available = call.space().is_none_or(|space| {
            self.spaces
                .get(space)
                .is_some_and(|space| space.profile == profile)
        });
        let result = self
            .desk_store(
                profile,
                WorkRequest::Environment {
                    call,
                    space_available,
                    browser_available: false,
                    note_available: false,
                },
            )
            .and_then(|reply| match reply {
                WorkReply::Environment(reply) => Ok(reply),
                _ => Err(WorkError::Unavailable),
            });
        self.desk_observe_store(profile, &result);
        result
    }

    fn desk_read(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        id: WorkEnvironmentId,
    ) -> Result<Box<zephium_core::work::desk::DeskRecord>, WorkError> {
        match self.desk_call(profile, DeskCall::Read { id })? {
            DeskReply::Desk(record) if record.space == space => Ok(record),
            _ => Err(WorkError::NotFound),
        }
    }

    fn desk_contents(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        id: WorkEnvironmentId,
    ) -> Result<Box<DeskContents>, WorkError> {
        match self.desk_call(profile, DeskCall::Contents { id })? {
            DeskReply::Contents(record) if record.space == space => Ok(record),
            _ => Err(WorkError::NotFound),
        }
    }

    fn desk_list(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        after: Option<WorkEnvironmentId>,
        limit: u16,
    ) -> Result<WorkEnvironmentReply, WorkError> {
        let reply = self.desk_environment(
            profile,
            WorkEnvironmentCall::List {
                space,
                after,
                limit,
            },
        )?;
        if let (Some(roster), WorkEnvironmentReply::Page { works, .. }) =
            (self.home.desks.verified.get_mut(&profile), &reply)
        {
            for desk in works {
                if let Some(name) = desk.display_name() {
                    roster.names.insert(desk.id, name.to_owned());
                } else {
                    roster.names.remove(&desk.id);
                }
            }
        }
        Ok(reply)
    }

    pub(super) fn desk_select(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        id: WorkEnvironmentId,
    ) -> Result<(), WorkError> {
        self.desk_contents(profile, space, id)?;
        let previous = self.selected_desk(profile, space);
        match self.desk_environment(profile, WorkEnvironmentCall::Open { id })? {
            WorkEnvironmentReply::Snapshot { snapshot } if snapshot.space == space => {}
            _ => return Err(WorkError::Unavailable),
        }
        self.desk_reconcile(profile);
        if let Some(prior) = previous.filter(|prior| *prior != id) {
            self.desk_erase_batch(profile, DeskCall::Leave { id: prior });
        }
        Ok(())
    }

    fn desk_create(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        title: String,
    ) -> Result<WorkEnvironmentId, WorkError> {
        let call = WorkEnvironmentCall::Command {
            command: WorkCommandId::generate(),
            intent: WorkEnvironmentIntent::Create { space, title },
        };
        call.validate()?;
        self.publish_current_session();
        let WorkEnvironmentReply::Applied { snapshot, .. } =
            self.desk_environment(profile, call)?
        else {
            return Err(WorkError::Unavailable);
        };
        self.desk_select(profile, space, snapshot.id)?;
        Ok(snapshot.id)
    }

    pub(super) fn desk_hydrate(&mut self) {
        let Some((profile, space)) = self.windows.focused().map(|w| (w.profile, w.space)) else {
            return;
        };
        self.desk_leave_scope(profile, space);
        if !self.home_on() || !self.desk_profile(profile) {
            return;
        }
        if !self.home.desks.verified.contains_key(&profile) {
            // A newly shown profile may still be waiting for its first session write.
            if self
                .windows
                .focused()
                .is_some_and(|window| self.desk_home_in_front(window))
            {
                let _ = self
                    .store
                    .flush_until(std::time::Instant::now() + DESK_STORE_TIMEOUT);
            }
            self.desk_reconcile(profile);
        } else if self.home.desks.active.is_none() {
            self.desk_refresh_selection(profile);
        }
    }

    pub(super) fn desk_prepare_home(&mut self) {
        if self.windows.focused().is_some_and(|window| {
            self.desk_home_in_front(window)
                && self.selected_desk(window.profile, window.space).is_none()
        }) {
            self.desk_hydrate();
        }
    }

    fn desk_home_in_front(&self, window: &Window) -> bool {
        window.kind == WindowKind::Main
            && self.desk_profile(window.profile)
            && self.active_browser_page().is_none()
            && window.active.is_some_and(|tab| {
                self.is_home_tab(tab) && self.item_in_scope(tab, window.profile, window.space)
            })
    }

    pub(super) fn desk_home_mode_changed(&mut self) {
        if self.home_on() {
            self.desk_hydrate();
        } else {
            let _ = self.desk_set_selection(None);
        }
    }

    pub(super) fn desk_ensure(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Result<WorkEnvironmentId, WorkError> {
        self.desk_hydrate();
        match self.desk_selection(profile, space)? {
            Some(id) => Ok(id),
            None => self.desk_create(profile, space, String::new()),
        }
    }

    fn desk_selection(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Result<Option<WorkEnvironmentId>, WorkError> {
        match self.selected_desk(profile, space) {
            Some(id) => Ok(Some(id)),
            None => self.desk_read_selection(profile, space),
        }
    }

    fn desk_has_no_selection(&mut self, profile: ProfileId, space: SpaceId) -> bool {
        matches!(self.desk_read_selection(profile, space), Ok(None))
    }

    fn desk_load(&mut self, profile: ProfileId, record: DeskContents) {
        let Some(window) = self.windows.focused().map(|w| w.id) else {
            return;
        };
        let tabs: HashMap<_, _> = record
            .pages
            .iter()
            .filter_map(|page| {
                let tab = self.desk_page_tab(profile, record.id, page)?;
                Some((page.id, tab))
            })
            .collect();
        for stored in record.searches {
            let mut search = Search {
                id: stored.id,
                text: stored.text,
                kind: stored.kind,
                engine: stored.engine,
                at_ms: stored.asked_ms,
                profile,
                space: record.space,
                map: None,
                results: None,
                results_url: None,
                results_seen: false,
                pages: Vec::new(),
            };
            if stored.kind == SearchKind::Address
                || (stored.kind == SearchKind::Other && stored.body.as_str() == PLAIN_BODY)
            {
                if stored.kind == SearchKind::Other {
                    search.results_url = search
                        .engine
                        .search(&search.text)
                        .map(|url| url.to_string());
                }
                if stored.body.as_str() != PLAIN_BODY {
                    self.home.desks.failed.insert(search.id);
                }
            } else {
                let map = MapId(self.home.next());
                if self.home.maps.as_ref().is_some_and(|maps| {
                    maps.restore(MapRestore {
                        map,
                        search: search.id,
                        window,
                        profile,
                        body: &stored.body,
                        spread: stored.kind == SearchKind::Spread,
                    })
                }) {
                    search.map = Some(map);
                } else {
                    self.home.desks.failed.insert(search.id);
                }
            }
            for page in record
                .pages
                .iter()
                .filter(|page| page.search == Some(search.id))
            {
                let open = tabs.get(&page.id).copied();
                if page.row.is_none() && page.parent.is_none() {
                    if let Some(tab) = open {
                        search.results = Some(tab);
                        search.results_url = Some(page.url.clone());
                        search.results_seen = true;
                    }
                } else {
                    search.pages.push(Page {
                        tab: open
                            .unwrap_or_else(|| ItemId::from(u128::from_be_bytes(page.id.bytes()))),
                        row: page.row.clone(),
                        open: open.is_some(),
                        title: page.title.clone(),
                        host: page.host.clone(),
                    });
                }
                if let Some(tab) = open {
                    self.home.origins.insert(
                        tab,
                        Origin {
                            search: search.id,
                            opener: page.parent.and_then(|parent| tabs.get(&parent).copied()),
                        },
                    );
                }
            }
            self.home.desks.searches.insert(search.id, record.id);
            self.home.searches.record(search);
        }
    }

    fn desk_tab_eligible(&self, tab: ItemId, profile: ProfileId, space: SpaceId) -> bool {
        self.desk_profile(profile)
            && self.item_in_scope(tab, profile, space)
            && self
                .items
                .tab(tab)
                .is_some_and(|tab| tab.content == zephium_core::item::TabContent::Web)
    }

    fn desk_agrees(&self, tab: ItemId, binding: TabDesk) -> bool {
        self.desk_tab_eligible(tab, binding.profile, binding.space)
            && self.items.tab(tab).and_then(|state| state.desk.as_deref()) == Some(&binding)
    }

    pub(super) fn desk_current_binding(&self, tab: ItemId) -> Option<TabDesk> {
        let binding = *self.items.tab(tab)?.desk.as_deref()?;
        let roster = self.home.desks.verified.get(&binding.profile)?;
        (self.desk_agrees(tab, binding) && roster.tabs.get(&tab) == Some(&binding))
            .then_some(binding)
    }

    pub(super) fn switcher_desk_name(&self, tab: ItemId) -> Option<String> {
        let binding = self.desk_current_binding(tab)?;
        self.home
            .desks
            .verified
            .get(&binding.profile)?
            .names
            .get(&binding.desk)
            .cloned()
    }

    pub(super) fn desk_sidebar_membership(
        &self,
        window: &Window,
        tab: ItemId,
    ) -> Option<WorkEnvironmentId> {
        self.selected_desk(window.profile, window.space)?;
        // A kept app belongs to the space, so it stands at the foot on every desk.
        if matches!(
            self.items.get(tab).map(|item| item.placement),
            Some(Placement::Favorites { .. })
        ) {
            return None;
        }
        let binding = self.desk_current_binding(tab)?;
        let roster = self.home.desks.verified.get(&window.profile)?;
        ((binding.profile, binding.space) == (window.profile, window.space)
            && roster.listed.contains(&(binding.space, binding.desk)))
        .then_some(binding.desk)
    }

    fn desk_binding(&mut self, tab: ItemId) -> Option<DeskTabPage> {
        let agreement = *self.items.tab(tab)?.desk.as_deref()?;
        if !self.desk_agrees(tab, agreement) {
            self.desk_abandon_page(tab);
            return None;
        }
        let roster = self.desk_roster(agreement.profile, vec![tab]).ok()?;
        let binding = roster
            .pages
            .into_iter()
            .find(|binding| binding.agreement() == agreement);
        if binding.is_none() || !self.home.desks.verified.contains_key(&agreement.profile) {
            self.desk_reconcile(agreement.profile);
        }
        binding
    }

    fn desk_page_tab(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        page: &DeskPage,
    ) -> Option<ItemId> {
        let tab = page.tab?;
        self.desk_current_binding(tab)
            .filter(|binding| {
                (binding.profile, binding.desk, binding.page) == (profile, desk, page.id)
            })
            .map(|_| tab)
    }

    fn desk_roster(
        &mut self,
        profile: ProfileId,
        live: Vec<ItemId>,
    ) -> Result<zephium_core::work::desk::DeskTabPages, WorkError> {
        let DeskReply::TabPages(roster) = self.desk_call(
            profile,
            DeskCall::TabPages {
                live,
                limit: MAX_DESK_TAB_PAGES,
            },
        )?
        else {
            return Err(WorkError::Unavailable);
        };
        Ok(roster)
    }

    fn desk_tab_records(&self, profile: ProfileId) -> Vec<(ItemId, TabDesk)> {
        self.spaces
            .iter()
            .filter(|space| space.profile == profile)
            .flat_map(|space| self.space_tab_order(space.id))
            .filter_map(|tab| Some((tab, *self.items.tab(tab)?.desk.as_deref()?)))
            .collect()
    }

    pub(super) fn desk_reconcile(&mut self, profile: ProfileId) {
        if !self.desk_profile(profile) {
            return;
        }
        let records = self.desk_tab_records(profile);
        let agreements = records
            .iter()
            .copied()
            .filter(|(tab, record)| record.profile == profile && self.desk_agrees(*tab, *record))
            .collect();
        // The store writer settles earlier calls before this transaction runs.
        let result = self.desk_request(profile, DeskCall::ReconcileTabClaims { agreements }, false);
        let Ok(DeskReply::TabClaims(claims)) = result else {
            self.desk_invalidate_roster(profile);
            return;
        };
        let roster = VerifiedDesks {
            map_tabs: claims.map_tabs.into_iter().collect(),
            names: claims.names.into_iter().collect(),
            tabs: claims.agreements.into_iter().collect(),
            listed: claims.listed.into_iter().collect(),
        };
        let prior = self.home.desks.verified.remove(&profile);
        let mut repaired = false;
        for (tab, binding) in records {
            if roster.tabs.get(&tab) != Some(&binding) {
                self.desk_release_tab(tab);
                repaired = true;
            }
        }
        self.home.desks.verified.insert(profile, roster);
        self.desk_refresh_selection(profile);
        if repaired {
            self.schedule_persist();
        }
        if repaired || self.home.desks.verified.get(&profile) != prior.as_ref() {
            if let Some(window) = self.windows.focused().filter(|w| w.profile == profile) {
                let space = window.space;
                if let Some(id) = self.selected_desk(profile, space) {
                    if let Ok(contents) = self.desk_contents(profile, space, id) {
                        for page in contents.pages {
                            if let Some(tab) = self.desk_page_tab(profile, id, &page) {
                                if !self.home.origins.contains_key(&tab) {
                                    self.desk_attach_search(tab, page);
                                }
                            }
                        }
                    }
                    self.home_changed(profile, space);
                }
            }
            if self.bootstrapped {
                self.desk_keep_visible_focus();
            }
            self.project_items();
        }
    }

    pub(super) fn desk_bootstrap(&mut self) {
        if let Some(profile) = self.windows.focused().map(|w| w.profile) {
            self.desk_open_profile(profile);
        }
    }

    pub(super) fn desk_open_profile(&mut self, profile: ProfileId) {
        if let Some(space) = self
            .windows
            .focused()
            .filter(|w| w.profile == profile)
            .map(|w| w.space)
        {
            self.desk_leave_scope(profile, space);
            self.desk_reconcile(profile);
        }
    }

    pub(super) fn desk_startup_erasure(&mut self, restored_fully: bool) {
        let Some((profile, space)) = self.windows.focused().map(|w| (w.profile, w.space)) else {
            return;
        };
        if restored_fully && self.desk_profile(profile) {
            self.desk_erase_batch(profile, DeskCall::ForgetMissingSpaces);
            if let Ok(WorkEnvironmentReply::Page {
                selected, held: 0, ..
            }) = self.desk_list(profile, space, None, 1)
            {
                self.desk_erase_batch(
                    profile,
                    DeskCall::RemoveUntouched {
                        keep: selected.into_iter().collect(),
                    },
                );
            }
            self.desk_import_frames(profile);
        }
    }

    fn desk_import_frames(&mut self, profile: ProfileId) {
        match self.desk_call(profile, DeskCall::ImportFrames) {
            Ok(DeskReply::Imported {
                more: false,
                kept: 0,
                ..
            }) => {}
            _ => crate::diagnostic!("desk: frame import deferred"),
        }
    }

    pub(super) fn desk_space_removed(&mut self, profile: ProfileId, space: SpaceId) {
        if self.desk_profile(profile) {
            self.publish_current_session();
            self.desk_erase_batch(profile, DeskCall::DeleteSpace { space });
        }
    }

    fn desk_erase_batch(&mut self, profile: ProfileId, call: DeskCall) {
        for _ in 0..MAX_ERASURE_BATCHES {
            let Ok(DeskReply::Erased(erasure)) = self.desk_call(profile, call.clone()) else {
                crate::diagnostic!("desk: scoped erasure refused");
                return;
            };
            let more = erasure.more;
            self.desk_erased(profile, erasure);
            if !more {
                return;
            }
        }
    }

    fn desk_erased(&mut self, profile: ProfileId, erasure: DeskErasure) {
        if let Some(roster) = self.home.desks.verified.get_mut(&profile) {
            roster
                .listed
                .retain(|(_, desk)| !erasure.desks.contains(desk));
        }
        if !erasure.desks.is_empty() {
            self.desk_reconcile(profile);
        }
        if !erasure.desks.is_empty() || !erasure.works.is_empty() || !erasure.media.is_empty() {
            (self.emit)(Projection::DeskErased { profile, erasure });
        }
    }

    pub(super) fn desk_submit(&mut self, intent: DeskIntentV1, done: Reply<DeskResponseV1>) {
        let result = match intent {
            DeskIntentV1::Contents { desk } => self.desk_read_canvas(desk, &done),
            DeskIntentV1::Add {
                desk,
                command,
                resource_kind: DeskThingKind::Note,
                resource,
                at,
            } => self.desk_canvas_scope(desk).map(|scope| {
                self.desk_get_note_titles(
                    scope,
                    vec![resource],
                    DeskCanvasNotes::Add {
                        command,
                        resource,
                        at,
                    },
                    done.clone(),
                );
            }),
            intent => {
                done.finish(self.desk_intent(intent));
                return;
            }
        };
        if let Err(error) = result {
            done.finish(DeskResponseV1::Error {
                error: error.into(),
            });
        }
    }

    fn desk_canvas_window(&self) -> Option<&Window> {
        // Desk IPC is authorized only for the single main frame.
        self.windows
            .iter()
            .find(|window| window.kind == WindowKind::Main)
    }

    fn desk_canvas_scope(&self, desk: WorkEnvironmentId) -> Result<CanvasScope, WorkError> {
        let window = self
            .desk_canvas_window()
            .ok_or(WorkError::ProfileUnavailable)?;
        if !self.home_on() || !self.desk_profile(window.profile) {
            return Err(WorkError::ProfileUnavailable);
        }
        if self.selected_desk(window.profile, window.space) != Some(desk) {
            return Err(WorkError::NotFound);
        }
        Ok((window.id, window.profile, window.space, desk))
    }

    fn desk_read_canvas(
        &mut self,
        desk: WorkEnvironmentId,
        done: &Reply<DeskResponseV1>,
    ) -> Result<(), WorkError> {
        let scope @ (_, profile, space, id) = self.desk_canvas_scope(desk)?;
        let DeskReply::Canvas(contents) =
            self.desk_call(profile, DeskCall::Canvas { id, space })?
        else {
            return Err(WorkError::Unavailable);
        };
        let ids: Vec<_> = contents
            .things
            .iter()
            .filter(|thing| thing.kind == DeskThingKind::Note)
            .map(|thing| thing.resource)
            .collect();
        if ids.is_empty() {
            done.clone().finish(DeskResponseV1::Contents {
                contents: *contents,
            });
        } else {
            self.desk_get_note_titles(
                scope,
                ids,
                DeskCanvasNotes::Contents(contents),
                done.clone(),
            );
        }
        Ok(())
    }

    fn desk_get_note_titles(
        &mut self,
        scope @ (window, profile, space, desk): CanvasScope,
        ids: Vec<ResourceId>,
        pending: DeskCanvasNotes,
        done: Reply<DeskResponseV1>,
    ) {
        let (Some(notes), Some(queue)) = (self.notes.as_ref(), self.self_queue.clone()) else {
            done.finish(self.desk_finish_notes(scope, pending, Err(WorkError::Unavailable)));
            return;
        };
        notes.call(
            profile,
            NoteCall::DeskTitles { ids },
            Box::new(move |response| {
                let titles = match response {
                    NoteResponse::DeskTitles { titles } => Ok(titles),
                    NoteResponse::Error {
                        error: NoteError::Capacity,
                    } => Err(WorkError::Capacity),
                    _ => Err(WorkError::Unavailable),
                };
                let next = Command::Home(Box::new(HomeCommand::DeskNotes {
                    window,
                    profile,
                    space,
                    desk,
                    pending,
                    titles,
                    done: done.clone(),
                }));
                if queue.try_push(next).is_err() {
                    done.finish(DeskResponseV1::Error {
                        error: WorkError::Unavailable.into(),
                    });
                }
            }),
        );
    }

    pub(super) fn desk_finish_notes(
        &mut self,
        scope @ (_, profile, space, desk): CanvasScope,
        pending: DeskCanvasNotes,
        titles: Result<DeskNoteTitles, WorkError>,
    ) -> DeskResponseV1 {
        if self.desk_canvas_scope(desk) != Ok(scope) {
            return DeskResponseV1::Error {
                error: WorkError::NotFound.into(),
            };
        }
        match pending {
            DeskCanvasNotes::Contents(mut contents) => {
                if let Ok(titles) = titles {
                    for thing in &mut contents.things {
                        if thing.kind == DeskThingKind::Note {
                            if let Some(title) = titles.get(&thing.resource) {
                                thing.title = clipped(
                                    title,
                                    zephium_core::work::desk::MAX_DESK_THING_TITLE_BYTES,
                                );
                            }
                        }
                    }
                }
                DeskResponseV1::Contents {
                    contents: *contents,
                }
            }
            DeskCanvasNotes::Add {
                command,
                resource,
                at,
            } => self
                .desk_canvas_write(
                    profile,
                    space,
                    DeskCall::CanvasAttachment {
                        id: desk,
                        space,
                        command,
                        edit: DeskAttachmentEdit::Add {
                            resource_kind: DeskThingKind::Note,
                            resource,
                            at,
                        },
                        note: titles.map(|titles| titles.contains_key(&resource)),
                    },
                )
                .unwrap_or_else(|error| DeskResponseV1::Error {
                    error: error.into(),
                }),
        }
    }

    fn desk_canvas_write(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        call: DeskCall,
    ) -> Result<DeskResponseV1, WorkError> {
        let DeskReply::CanvasApplied {
            view_revision,
            replayed,
        } = self.desk_call(profile, call)?
        else {
            return Err(WorkError::Unavailable);
        };
        if !replayed {
            self.home_changed(profile, space);
        }
        Ok(DeskResponseV1::CanvasApplied {
            view_revision,
            replayed,
        })
    }

    pub(super) fn desk_intent(&mut self, intent: DeskIntentV1) -> DeskResponseV1 {
        use DeskIntentV1 as Intent;
        let canvas = match &intent {
            Intent::DeskThreads { desk, .. }
            | Intent::ThreadMoveMoment { desk, .. }
            | Intent::ThreadSplit { desk, .. }
            | Intent::PagePin { desk, .. }
            | Intent::PageRestore { desk, .. }
            | Intent::MomentLedger { desk, .. }
            | Intent::Place { desk, .. }
            | Intent::Tidy { desk, .. }
            | Intent::Add { desk, .. }
            | Intent::Remove { desk, .. } => Some(*desk),
            _ => None,
        };
        let window = match canvas {
            Some(_) => self.desk_canvas_window(),
            None => self.windows.focused(),
        };
        let result = if let Some(window) = window {
            let (profile, space) = (window.profile, window.space);
            let window_id = window.id;
            let result = if !self.home_on() || !self.desk_profile(profile) {
                Err(WorkError::ProfileUnavailable)
            } else if canvas.is_some_and(|desk| self.selected_desk(profile, space) != Some(desk)) {
                Err(WorkError::NotFound)
            } else {
                self.desk_apply(profile, space, intent)
            };
            if matches!(result, Ok(_) | Err(WorkError::NotFound))
                && !self.home.desks.verified.contains_key(&profile)
                && self
                    .windows
                    .focused()
                    .is_some_and(|focus| focus.id == window_id)
            {
                self.desk_reconcile(profile);
            }
            result
        } else {
            Err(WorkError::ProfileUnavailable)
        };
        result.unwrap_or_else(|error| DeskResponseV1::Error {
            error: error.into(),
        })
    }

    fn desk_apply(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        intent: DeskIntentV1,
    ) -> Result<DeskResponseV1, WorkError> {
        use DeskIntentV1 as Intent;
        use DeskResponseV1 as Response;
        match intent {
            Intent::List { after, limit } => match self.desk_list(profile, space, after, limit)? {
                WorkEnvironmentReply::Page {
                    works,
                    next,
                    selected,
                    held,
                } => {
                    if selected.is_some() || held == 0 {
                        let _ = self.desk_set_selection(selected.map(|id| (profile, space, id)));
                    } else {
                        self.desk_invalidate_roster(profile);
                    }
                    Ok(Response::Listed {
                        desks: works,
                        next,
                        selected,
                        held,
                    })
                }
                _ => Err(WorkError::Unavailable),
            },
            Intent::Create { title } => {
                let id = self.desk_create(profile, space, title)?;
                self.desk_front(profile, space);
                Ok(Response::Selected { id })
            }
            Intent::Open { id } => {
                let WorkEnvironmentReply::Snapshot { snapshot } =
                    self.desk_environment(profile, WorkEnvironmentCall::Read { id })?
                else {
                    return Err(WorkError::NotFound);
                };
                if snapshot.space != space {
                    return Err(WorkError::NotFound);
                }
                if snapshot.lifecycle == zephium_core::work::WorkLifecycle::Archived {
                    let WorkEnvironmentReply::Applied { .. } = self.desk_environment(
                        profile,
                        WorkEnvironmentCall::Command {
                            command: WorkCommandId::generate(),
                            intent: WorkEnvironmentIntent::Edit {
                                id,
                                expected: snapshot.revision,
                                edit: WorkEnvironmentEdit::SetLifecycle {
                                    lifecycle: zephium_core::work::WorkLifecycle::Active,
                                },
                            },
                        },
                    )?
                    else {
                        return Err(WorkError::Unavailable);
                    };
                }
                self.desk_select(profile, space, id)?;
                self.desk_front(profile, space);
                Ok(Response::Selected { id })
            }
            Intent::Rename {
                id,
                revision,
                title,
            } => {
                normalize_environment_title(&title)?;
                self.desk_check_space(profile, space, id)?;
                match self.desk_environment(
                    profile,
                    WorkEnvironmentCall::Command {
                        command: WorkCommandId::generate(),
                        intent: WorkEnvironmentIntent::Edit {
                            id,
                            expected: revision,
                            edit: WorkEnvironmentEdit::Rename { title },
                        },
                    },
                )? {
                    WorkEnvironmentReply::Applied {
                        applied_revision, ..
                    } => {
                        self.desk_reconcile(profile);
                        self.home_changed(profile, space);
                        Ok(Response::Renamed {
                            id,
                            revision: applied_revision,
                        })
                    }
                    _ => Err(WorkError::Unavailable),
                }
            }
            Intent::ConfirmDelete { id } => {
                let record = self.desk_read(profile, space, id)?;
                Ok(Response::Confirmation {
                    id,
                    confirmation: record.revision,
                    unreadable: record.unreadable,
                })
            }
            Intent::Delete { id, confirmation } => self.desk_confirmed_erase(
                profile,
                DeskCall::Delete {
                    space,
                    id,
                    expected: confirmation,
                },
            ),
            Intent::Find { query, limit } => match self.desk_call(
                profile,
                DeskCall::Find {
                    space,
                    query,
                    limit,
                },
            )? {
                DeskReply::Found(desks) => Ok(Response::Found { desks, held: 0 }),
                DeskReply::FoundWithHeld { matches, held } => Ok(Response::Found {
                    desks: matches,
                    held,
                }),
                _ => Err(WorkError::Unavailable),
            },
            Intent::HeldList { after, limit } => match self.desk_call(
                profile,
                DeskCall::HeldList {
                    after: after.as_deref().map(held_key).transpose()?,
                    limit,
                },
            )? {
                DeskReply::Held { desks, next } => Ok(Response::Held {
                    desks: desks.into_iter().map(Into::into).collect(),
                    next: next.map(|key| key.to_string()),
                }),
                _ => Err(WorkError::Unavailable),
            },
            Intent::HeldDelete { key, confirmation } => self.desk_confirmed_erase(
                profile,
                DeskCall::HeldDelete {
                    key: held_key(&key)?,
                    expected: confirmation,
                },
            ),
            Intent::HeldMove {
                key,
                confirmation,
                space,
            } => {
                let destination = SpaceId::parse(&space)
                    .filter(|id| id.to_string() == space)
                    .ok_or(WorkError::Invalid)?;
                match self.desk_call(
                    profile,
                    DeskCall::HeldMove {
                        key: held_key(&key)?,
                        expected: confirmation,
                        space: destination,
                    },
                )? {
                    DeskReply::Saved => {
                        self.home_changed(profile, destination);
                        Ok(Response::Applied)
                    }
                    _ => Err(WorkError::Unavailable),
                }
            }
            Intent::Contents { .. }
            | Intent::Add {
                resource_kind: DeskThingKind::Note,
                ..
            } => Err(WorkError::Invalid),
            Intent::Place {
                desk,
                expected,
                changes,
            } => self.desk_canvas_write(
                profile,
                space,
                DeskCall::CanvasView {
                    id: desk,
                    space,
                    expected,
                    edit: DeskViewChange::Place { changes },
                },
            ),
            Intent::Tidy {
                desk,
                expected,
                things,
            } => self.desk_canvas_write(
                profile,
                space,
                DeskCall::CanvasView {
                    id: desk,
                    space,
                    expected,
                    edit: DeskViewChange::Tidy { things },
                },
            ),
            Intent::Add {
                desk,
                command,
                resource_kind,
                resource,
                at,
            } => self.desk_canvas_write(
                profile,
                space,
                DeskCall::CanvasAttachment {
                    id: desk,
                    space,
                    command,
                    edit: DeskAttachmentEdit::Add {
                        resource_kind,
                        resource,
                        at,
                    },
                    note: Ok(false),
                },
            ),
            Intent::Remove {
                desk,
                command,
                element,
            } => self.desk_canvas_write(
                profile,
                space,
                DeskCall::CanvasAttachment {
                    id: desk,
                    space,
                    command,
                    edit: DeskAttachmentEdit::Remove { element },
                    note: Ok(false),
                },
            ),
            Intent::KeepDestination { search, id } => {
                let search = SearchId::parse(&search).ok_or(WorkError::Invalid)?;
                let desk = self
                    .home_desk_for_search(search)
                    .ok_or(WorkError::NotFound)?;
                self.desk_canvas_scope(desk)?;
                let (url, title, host, rank) = self
                    .home
                    .services
                    .as_ref()
                    .and_then(|s| (s.destination)(search, &id))
                    .ok_or(WorkError::NotFound)?;
                let page_id = DeskPageId::from(u128::from_be_bytes({
                    use sha2::{Digest, Sha256};
                    let mut hash = Sha256::new();
                    hash.update(desk.bytes());
                    hash.update(search.0.to_be_bytes());
                    hash.update(id.as_bytes());
                    let digest = hash.finalize();
                    let mut bytes = [0; 16];
                    bytes.copy_from_slice(&digest[..16]);
                    bytes
                }));
                let contents = self.desk_contents(profile, space, desk)?;
                if !contents.pages.iter().any(|p| p.id == page_id) {
                    let now = super::tabs::unix_millis().unwrap_or(0);
                    let page = DeskPage {
                        pinned: false,
                        scroll: 0,
                        id: page_id,
                        search: None,
                        parent: None,
                        agent: None,
                        row: None,
                        tab: None,
                        url: url.into(),
                        title,
                        host,
                        opened_ms: now,
                        closed_ms: Some(now),
                    };
                    if !matches!(
                        self.desk_call(
                            profile,
                            DeskCall::PageSave {
                                environment: desk,
                                page
                            }
                        )?,
                        DeskReply::Saved
                    ) {
                        return Err(WorkError::Unavailable);
                    }
                }
                let node = DeskPictureNode::Row {
                    search,
                    slot: 0,
                    entry: format!("destination-{rank}"),
                };
                if let Some(picture) = contents.pictures.iter().find(|p| p.node == node) {
                    let (_, bytes) = self
                        .desk_read_picture(profile, desk, picture.name.clone())
                        .ok_or(WorkError::Unavailable)?;
                    if !self.desk_put_picture(
                        profile,
                        desk,
                        DeskPictureNode::Page { page: page_id },
                        bytes,
                    ) {
                        return Err(WorkError::Unavailable);
                    }
                }
                let DeskReply::Canvas(canvas) =
                    self.desk_call(profile, DeskCall::Canvas { id: desk, space })?
                else {
                    return Err(WorkError::Unavailable);
                };
                if canvas
                    .pages
                    .iter()
                    .any(|p| p.page == page_id && p.placement.is_none())
                {
                    let origin = canvas
                        .searches
                        .iter()
                        .find(|s| s.search == search)
                        .and_then(|s| s.placement);
                    let x = origin.map_or(0, |p| p.x).saturating_add(420);
                    let y = origin
                        .map_or(0, |p| p.y)
                        .saturating_add(i32::from(rank) * 180);
                    self.desk_canvas_write(
                        profile,
                        space,
                        DeskCall::CanvasView {
                            id: desk,
                            space,
                            expected: canvas.view_revision,
                            edit: DeskViewChange::Place {
                                changes: vec![zephium_core::work::desk::DeskPlacementChange {
                                    thing: zephium_core::work::desk::DeskThingRef::Page {
                                        page: page_id,
                                    },
                                    x,
                                    y,
                                }],
                            },
                        },
                    )?;
                }
                self.home_changed(profile, space);
                Ok(Response::Applied)
            }
            Intent::DeskThreads { desk, after, limit } => {
                self.desk_thread_intent(profile, space, desk, ThreadAction::List { after, limit })
            }
            Intent::ThreadMoveMoment {
                desk,
                moment,
                thread,
            } => {
                self.desk_thread_intent(profile, space, desk, ThreadAction::Move { moment, thread })
            }
            Intent::ThreadSplit { desk, moment } => {
                self.desk_thread_intent(profile, space, desk, ThreadAction::Split { moment })
            }
            Intent::MomentLedger { desk, moment } => {
                self.desk_thread_intent(profile, space, desk, ThreadAction::Ledger { moment })
            }
            Intent::PagePin { desk, page, pinned } => {
                self.desk_thread_intent(profile, space, desk, ThreadAction::Pin { page, pinned })
            }
            Intent::PageRestore { desk, page } | Intent::OpenPage { desk, page } => {
                self.desk_open_page(profile, space, desk, page)
            }
            Intent::Move {
                command,
                from,
                to,
                items,
            } => {
                zephium_core::work::desk::validate_desk_move(from, &to, &items)?;
                self.desk_check_space(profile, space, from)?;
                if let zephium_core::work::desk::DeskDestination::Desk { id } = &to {
                    self.desk_check_space(profile, space, *id)?;
                }
                let call = DeskCall::Move {
                    command,
                    space,
                    from,
                    to,
                    items,
                };
                self.desk_moved(profile, space, from, call, false)
            }
            Intent::Merge {
                command,
                from,
                into,
            } => {
                if from == into {
                    return Err(WorkError::Invalid);
                }
                self.desk_check_space(profile, space, from)?;
                self.desk_check_space(profile, space, into)?;
                let call = DeskCall::Merge {
                    command,
                    space,
                    from,
                    into,
                };
                self.desk_moved(profile, space, from, call, true)
            }
            Intent::Archive { command, id } => {
                self.desk_check_space(profile, space, id)?;
                let front = self.selected_desk(profile, space) == Some(id);
                self.desk_call(profile, DeskCall::Archive { command, space, id })?;
                if front {
                    let _ = self.desk_set_selection(None);
                }
                self.desk_reconcile(profile);
                self.home_changed(profile, space);
                self.project_items();
                Ok(Response::Applied)
            }
            Intent::Restore { id } => {
                let WorkEnvironmentReply::Snapshot { snapshot } =
                    self.desk_environment(profile, WorkEnvironmentCall::Read { id })?
                else {
                    return Err(WorkError::NotFound);
                };
                if snapshot.space != space {
                    return Err(WorkError::NotFound);
                }
                if snapshot.lifecycle == zephium_core::work::WorkLifecycle::Archived {
                    let WorkEnvironmentReply::Applied { .. } = self.desk_environment(
                        profile,
                        WorkEnvironmentCall::Command {
                            command: WorkCommandId::generate(),
                            intent: WorkEnvironmentIntent::Edit {
                                id,
                                expected: snapshot.revision,
                                edit: WorkEnvironmentEdit::SetLifecycle {
                                    lifecycle: zephium_core::work::WorkLifecycle::Active,
                                },
                            },
                        },
                    )?
                    else {
                        return Err(WorkError::Unavailable);
                    };
                }
                self.desk_reconcile(profile);
                self.project_items();
                Ok(Response::Applied)
            }
        }
    }

    /// Native moved things between desks: live tabs follow their pages, and a
    /// desk in front is drawn again from what the store now holds.
    fn desk_moved(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        from: WorkEnvironmentId,
        call: DeskCall,
        merge: bool,
    ) -> Result<DeskResponseV1, WorkError> {
        let DeskReply::Moved(moved) = self.desk_call(profile, call)? else {
            return Err(WorkError::Unavailable);
        };
        let to = moved.to.ok_or(WorkError::Unavailable)?;
        for (tab, page) in &moved.tabs {
            let Some(mut binding) = self
                .items
                .tab(*tab)
                .and_then(|t| t.desk.as_deref().copied())
            else {
                continue;
            };
            if binding.desk == from && binding.page == *page {
                binding.desk = to;
                self.items.set_tab_desk(*tab, Some(binding));
                self.home.origins.remove(tab);
            }
        }
        let front = self.selected_desk(profile, space);
        if merge && front == Some(from) {
            self.desk_select(profile, space, to)?;
            self.desk_front(profile, space);
        } else if front.is_some_and(|desk| desk == from || desk == to) {
            let _ = self.desk_set_selection(None);
            let _ = self.desk_set_selection(front.map(|desk| (profile, space, desk)));
        }
        self.desk_reconcile(profile);
        self.schedule_persist();
        self.home_changed(profile, space);
        self.project_items();
        Ok(DeskResponseV1::Moved {
            to,
            replayed: moved.replayed,
        })
    }

    pub(super) fn record_moment_contact(
        &mut self,
        profile: ProfileId,
        moment: String,
        contact: zephium_core::work::threads::MomentContact,
    ) {
        if !self.incognito_profile(profile) && !self.profile_deletion_quarantines(profile) {
            let _ = self.desk_call(profile, DeskCall::RecordContact { moment, contact });
        }
    }

    pub(super) fn desk_contact(
        &mut self,
        search: SearchId,
        contact: zephium_core::work::threads::MomentContact,
    ) {
        if let Some(record) = self.home.searches.get(search) {
            self.record_moment_contact(record.profile, search.to_string(), contact);
        }
    }

    pub(super) fn desk_validate_source(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        moment: &str,
    ) -> Result<(), WorkError> {
        if !zephium_core::work::threads::valid_moment(moment) {
            return Err(WorkError::Invalid);
        }
        let call = DeskCall::Threads {
            desk,
            action: ThreadAction::Ledger {
                moment: moment.into(),
            },
        };
        match self.desk_request(profile, call, true)? {
            DeskReply::Ledger(_) => Ok(()),
            _ => Err(WorkError::NotFound),
        }
    }

    fn desk_thread_intent(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        desk: WorkEnvironmentId,
        action: ThreadAction,
    ) -> Result<DeskResponseV1, WorkError> {
        let pin = match &action {
            ThreadAction::Pin { page, pinned } => Some((*page, *pinned)),
            _ => None,
        };
        if let Some((page, false)) = pin {
            let at_limit = self
                .home
                .desks
                .verified
                .get(&profile)
                .is_some_and(|roster| {
                    roster.tabs.iter().any(|(tab, binding)| {
                        binding.page == page
                            && binding.desk == desk
                            && roster.map_tabs.get(tab) == Some(&true)
                            && self.items.tab(*tab).is_some_and(TabState::has_view)
                            && self.map_window_full(*tab, &Default::default())
                    })
                });
            if at_limit {
                return Err(WorkError::Capacity);
            }
        }
        match self.desk_call(profile, DeskCall::Threads { desk, action })? {
            DeskReply::Threads(view) => Ok(DeskResponseV1::Threads { view }),
            DeskReply::Ledger(contacts) => Ok(DeskResponseV1::MomentLedger { contacts }),
            DeskReply::Saved => {
                if let Some((page, pinned)) = pin {
                    if let Some(roster) = self.home.desks.verified.get_mut(&profile) {
                        for (tab, binding) in &roster.tabs {
                            if binding.desk == desk && binding.page == page {
                                roster.map_tabs.insert(*tab, pinned);
                            }
                        }
                    }
                    self.maintain_views();
                }
                self.home_changed(profile, space);
                Ok(DeskResponseV1::Applied)
            }
            _ => Err(WorkError::Unavailable),
        }
    }

    fn desk_confirmed_erase(
        &mut self,
        profile: ProfileId,
        call: DeskCall,
    ) -> Result<DeskResponseV1, WorkError> {
        match self.desk_call(profile, call)? {
            DeskReply::Erased(erasure) => {
                let response = DeskResponseV1::Erased {
                    files_pending: erasure.files_pending,
                    held: erasure.held,
                };
                self.desk_erased(profile, erasure);
                Ok(response)
            }
            _ => Err(WorkError::Unavailable),
        }
    }

    fn desk_check_space(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        id: WorkEnvironmentId,
    ) -> Result<(), WorkError> {
        match self.desk_environment(profile, WorkEnvironmentCall::Read { id })? {
            WorkEnvironmentReply::Snapshot { snapshot } if snapshot.space == space => Ok(()),
            _ => Err(WorkError::NotFound),
        }
    }

    fn desk_front(&mut self, profile: ProfileId, space: SpaceId) {
        if let Some(effects) = self.show_home() {
            self.commit(effects);
        }
        self.home_changed(profile, space);
        self.project_items();
    }

    fn desk_store_search(&mut self, id: SearchId, body: &DeskSearchBody) -> Result<(), WorkError> {
        let desk = *self
            .home
            .desks
            .searches
            .get(&id)
            .ok_or(WorkError::NotFound)?;
        self.desk_save_search_to(id, desk, body, None)
    }

    fn desk_save_search_to(
        &mut self,
        id: SearchId,
        desk: WorkEnvironmentId,
        body: &DeskSearchBody,
        source: Option<&str>,
    ) -> Result<(), WorkError> {
        let search = self.home.searches.get(id).ok_or(WorkError::NotFound)?;
        let profile = search.profile;
        let stored = DeskSearch {
            id,
            text: search.text.clone(),
            kind: search.kind,
            engine: search.engine,
            asked_ms: search.at_ms,
            body: body.clone(),
        };
        if !matches!(
            self.desk_call(
                profile,
                match source {
                    Some(source) => DeskCall::SearchFrom {
                        environment: desk,
                        search: stored,
                        source: source.into()
                    },
                    None => DeskCall::SearchSave {
                        environment: desk,
                        search: stored
                    },
                }
            )?,
            DeskReply::Saved
        ) {
            return Err(WorkError::Unavailable);
        }
        self.home.desks.searches.insert(id, desk);
        Ok(())
    }

    pub(super) fn desk_save_new_search(
        &mut self,
        id: SearchId,
        map: bool,
    ) -> Result<(), WorkError> {
        self.desk_save_search_from(id, map, None)
    }

    pub(super) fn desk_save_search_from(
        &mut self,
        id: SearchId,
        map: bool,
        source: Option<&str>,
    ) -> Result<(), WorkError> {
        let search = self.home.searches.get(id).ok_or(WorkError::NotFound)?;
        let (profile, space, tab) = (search.profile, search.space, search.results);
        if self.incognito_profile(profile) {
            return Ok(());
        }
        let body = DeskSearchBody::new(if map { PENDING_MAP_BODY } else { PLAIN_BODY }.into())?;
        let result = self
            .desk_ensure(profile, space)
            .and_then(|desk| self.desk_save_search_to(id, desk, &body, source));
        if result.is_err() {
            let on_desk = self
                .home
                .desks
                .active
                .is_some_and(|(owner, area, _)| (owner, area) == (profile, space));
            if !on_desk
                && result == Err(WorkError::Unavailable)
                && self.desk_has_no_selection(profile, space)
            {
                if let Some(tab) = tab {
                    self.items.take_desk_admission(tab);
                }
                return Ok(());
            }
            if let Some(tab) = tab {
                self.desk_abandon_page(tab);
            }
            if on_desk {
                self.home.desks.unsaved.insert(id);
            }
        }
        result
    }

    pub(super) fn desk_folded(&mut self, map: MapId, body: &DeskSearchBody) {
        let Some(id) = self.home.searches.by_map(map).map(|search| search.id) else {
            return;
        };
        if self.desk_search_is_durable(id) && self.desk_store_search(id, body).is_err() {
            crate::diagnostic!("desk: folded search write refused");
        }
    }

    pub(super) fn desk_search_unsaved(&self, id: SearchId) -> bool {
        self.home.desks.unsaved.contains(&id)
    }

    fn desk_clear_selection(&mut self, profile: ProfileId, space: SpaceId) {
        let live: Vec<_> = self
            .home
            .origins
            .iter()
            .filter(|(tab, _)| {
                self.desk_current_binding(**tab)
                    .is_some_and(|binding| (binding.profile, binding.space) == (profile, space))
            })
            .map(|(tab, origin)| (*tab, *origin))
            .collect();
        for search in self
            .home
            .searches
            .forget_where(|search| search.profile == profile && search.space == space)
        {
            self.desk_drop_search_cache(search.id);
            self.home_let_go(search, false);
        }
        self.home.origins.extend(live);
        self.home_changed(profile, space);
    }

    pub(super) fn desk_leave_scope(&mut self, profile: ProfileId, space: SpaceId) {
        if self
            .home
            .desks
            .active
            .is_some_and(|(owner, area, _)| (owner, area) != (profile, space))
        {
            let _ = self.desk_set_selection(None);
        }
    }

    pub(super) fn desk_maintenance(&mut self) {
        if let Some(profile) = self.windows.focused().map(|window| window.profile) {
            self.desk_reconcile(profile);
        }
    }

    pub(super) fn desk_search_capacity(&self) -> bool {
        self.windows.focused().is_some_and(|window| {
            self.home.desks.active.is_some_and(|(profile, space, _)| {
                (profile, space) == (window.profile, window.space)
            }) && self.home.desks.searches.len() + self.home.desks.unsaved.len()
                >= zephium_core::work::desk::MAX_DESK_SEARCHES
        })
    }

    pub(super) fn home_desk_for_search(&self, id: SearchId) -> Option<WorkEnvironmentId> {
        self.home.desks.searches.get(&id).copied()
    }

    pub(super) fn desk_search_is_durable(&self, id: SearchId) -> bool {
        self.home.desks.searches.contains_key(&id)
    }

    pub(super) fn desk_search_is_selected(&self, id: SearchId) -> bool {
        self.home.desks.searches.get(&id).is_none_or(|desk| {
            self.home.searches.get(id).is_some_and(|search| {
                self.selected_desk(search.profile, search.space) == Some(*desk)
            })
        })
    }

    pub(super) fn desk_direct_address(
        &mut self,
        tab: ItemId,
        profile: ProfileId,
        space: SpaceId,
        address: &url::Url,
    ) -> Result<bool, WorkError> {
        if self.incognito_profile(profile) {
            return Ok(false);
        }
        match self.desk_ensure(profile, space) {
            Ok(_) => {
                self.desk_record_page(tab, None, None, address)?;
                Ok(true)
            }
            Err(WorkError::Unavailable) if self.desk_has_no_selection(profile, space) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn desk_drop_search_cache(&mut self, id: SearchId) {
        self.home.desks.searches.remove(&id);
        self.home.desks.failed.remove(&id);
        self.home.desks.unsaved.remove(&id);
    }

    pub(super) fn desk_forget_profile(&mut self, profile: ProfileId) {
        if self
            .home
            .desks
            .active
            .is_some_and(|(owner, _, _)| owner == profile)
        {
            let _ = self.desk_set_selection(None);
        }
        self.home.desks.verified.remove(&profile);
        let tabs: Vec<_> = self
            .spaces
            .iter()
            .filter(|space| space.profile == profile)
            .flat_map(|space| self.space_tab_order(space.id))
            .collect();
        for tab in tabs {
            self.forget_removed_tab_state(tab);
        }
    }

    pub(super) fn desk_finish_session(&mut self) {
        let _ = self.desk_set_selection(None);
        let tabs: Vec<_> = self
            .spaces
            .iter()
            .flat_map(|space| self.space_tab_order(space.id))
            .collect();
        for tab in tabs {
            self.desk_release_tab(tab);
        }
        self.home.desks.verified.clear();
    }

    pub(super) fn desk_refresh_selection(&mut self, profile: ProfileId) {
        let Some(space) = self
            .windows
            .focused()
            .filter(|window| window.profile == profile)
            .map(|window| window.space)
        else {
            return;
        };
        if !self.home_on() {
            let _ = self.desk_set_selection(None);
            return;
        }
        if !self.home.desks.verified.contains_key(&profile) {
            self.desk_reconcile(profile);
            return;
        }
        if matches!(self.desk_read_selection(profile, space), Ok(None))
            && self.windows.focused().is_some_and(|window| {
                (window.profile, window.space) == (profile, space)
                    && self.desk_home_in_front(window)
            })
            && self.selected_desk(profile, space).is_none()
        {
            let _ = self.desk_create(profile, space, String::new());
        }
    }

    fn desk_read_selection(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Result<Option<WorkEnvironmentId>, WorkError> {
        let selected = match self.desk_list(profile, space, None, 1) {
            Ok(WorkEnvironmentReply::Page {
                selected: Some(id), ..
            }) => Some(id),
            Ok(WorkEnvironmentReply::Page {
                selected: None,
                held: 0,
                ..
            }) => None,
            result => {
                self.desk_invalidate_roster(profile);
                return Err(result.err().unwrap_or(WorkError::Unavailable));
            }
        };
        self.desk_set_selection(selected.map(|id| (profile, space, id)))?;
        Ok(selected)
    }

    fn desk_set_selection(
        &mut self,
        selection: Option<(ProfileId, SpaceId, WorkEnvironmentId)>,
    ) -> Result<(), WorkError> {
        if self.home.desks.active == selection {
            if let Some((profile, space, id)) = selection {
                if let Some(roster) = self.home.desks.verified.get_mut(&profile) {
                    roster.listed.insert((space, id));
                }
            }
            return Ok(());
        }
        if let Some((profile, space, _)) = self.home.desks.active.take() {
            self.desk_clear_selection(profile, space);
        }
        let loaded = if let Some((profile, space, id)) = selection {
            self.desk_contents(profile, space, id).map(|record| {
                if let Some(roster) = self.home.desks.verified.get_mut(&profile) {
                    roster.listed.insert((space, id));
                }
                self.home.desks.active = selection;
                self.desk_load(profile, *record);
                self.home_changed(profile, space);
            })
        } else {
            Ok(())
        };
        if self.prune_work_pane() {
            self.cancel_page_permission_if_not_foreground();
            let _ = self.relayout();
        }
        if self.bootstrapped {
            self.desk_keep_visible_focus();
            self.project_items();
        }
        loaded
    }

    fn desk_keep_visible_focus(&mut self) {
        if self.windows.focused().is_some_and(|window| {
            window
                .active
                .is_some_and(|tab| !self.tab_on_selected_desk(window, tab))
        }) {
            let successor = self
                .windows
                .focused()
                .and_then(|window| self.visible_tab_order(window).into_iter().next());
            if let Some(effects) = successor
                .map(|tab| self.focus_tab(tab))
                .or_else(|| self.show_home())
            {
                self.commit(effects);
            }
        }
    }

    pub(super) fn desk_track_home_navigation(&mut self, tab: ItemId) {
        if self.windows.focused().and_then(|w| w.active) == Some(tab) {
            self.desk_track_new_tab(tab);
        }
    }

    pub(super) fn desk_track_new_tab(&mut self, tab: ItemId) {
        let Some((profile, space, Some(front))) = self
            .windows
            .focused()
            .map(|w| (w.profile, w.space, w.active))
        else {
            return;
        };
        if !self.is_home_tab(front)
            || self.active_browser_page().is_some()
            || !self.desk_profile(profile)
        {
            return;
        }
        if let Ok(desk) = self.desk_ensure(profile, space) {
            self.items.set_desk_admission(
                tab,
                DeskPageAdmission {
                    desk,
                    parent: None,
                    search: None,
                },
            );
        }
    }

    pub(super) fn desk_link_tab(&mut self, source: ItemId, tab: ItemId) {
        if let Some(binding) = self.desk_binding(source) {
            if self.desk_current_binding(source) == Some(binding.agreement())
                && self.selected_desk(binding.profile, binding.space) == Some(binding.desk)
                && self.desk_tab_eligible(tab, binding.profile, binding.space)
            {
                self.items.set_desk_admission(
                    tab,
                    DeskPageAdmission {
                        desk: binding.desk,
                        parent: Some(binding.page.id),
                        search: binding.page.search,
                    },
                );
            }
        }
    }

    pub(super) fn desk_navigated(&mut self, tab: ItemId, url: &url::Url) {
        if let Some(binding) = self.desk_binding(tab) {
            self.desk_refresh_page(tab, binding, Some(url));
        } else if self
            .items
            .tab(tab)
            .is_some_and(|tab| tab.desk_admission.is_some())
            && self.desk_record_page(tab, None, None, url).is_err()
        {
            self.desk_abandon_page(tab);
            crate::diagnostic!("desk: page write refused");
        }
    }

    pub(super) fn desk_titled(&mut self, tab: ItemId) {
        if let Some(binding) = self.desk_binding(tab) {
            self.desk_refresh_page(tab, binding, None);
        }
    }

    fn desk_refresh_page(&mut self, tab: ItemId, mut binding: DeskTabPage, url: Option<&url::Url>) {
        let previous = binding.page.clone();
        if let Some(url) = url {
            binding.page.url = url.to_string();
            binding.page.host =
                clipped(url.host_str().unwrap_or_default(), MAX_DESK_PAGE_HOST_BYTES);
        }
        if let Some(state) = self.items.tab(tab) {
            binding.page.title = page_title(&state.title);
        }
        if previous != binding.page && self.desk_save_page(tab, binding, true).is_err() {
            crate::diagnostic!("desk: page write refused");
        }
    }

    pub(super) fn desk_record_page(
        &mut self,
        tab: ItemId,
        search: Option<SearchId>,
        row: Option<PageRow>,
        url: &url::Url,
    ) -> Result<(), WorkError> {
        let Some(space) = self.items.get(tab).and_then(|item| match item.placement {
            Placement::Space { space, .. } | Placement::Favorites { space } => Some(space),
            Placement::Mini { .. } => None,
        }) else {
            return Err(WorkError::Invalid);
        };
        let profile = self
            .spaces
            .get(space)
            .ok_or(WorkError::ProfileUnavailable)?
            .profile;
        let awaited = self.items.take_desk_admission(tab);
        let target = if let Some(id) = search {
            self.home
                .searches
                .get(id)
                .filter(|parent| (parent.profile, parent.space) == (profile, space))
                .and_then(|_| self.home_desk_for_search(id))
        } else if let Some(admission) = awaited {
            Some(admission.desk)
        } else {
            self.desk_selection(profile, space)?
        };
        let Some(desk) = target else {
            return Err(WorkError::Unavailable);
        };
        let page = DeskPage {
            pinned: false,
            scroll: 0,
            agent: None,
            id: DeskPageId::from(u128::from_be_bytes(tab.bytes())),
            search: search.or_else(|| awaited.and_then(|page| page.search)),
            parent: awaited.and_then(|page| (page.desk == desk).then_some(page.parent).flatten()),
            row,
            tab: Some(tab),
            url: url.to_string(),
            title: self
                .items
                .tab(tab)
                .map_or_else(String::new, |tab| page_title(&tab.title)),
            host: clipped(url.host_str().unwrap_or_default(), MAX_DESK_PAGE_HOST_BYTES),
            opened_ms: tabs::unix_millis().unwrap_or(0),
            closed_ms: None,
        };
        self.desk_save_page(
            tab,
            DeskTabPage {
                profile,
                desk,
                space,
                page,
            },
            false,
        )
    }

    pub(super) fn desk_abandon_page(&mut self, tab: ItemId) {
        if self.desk_release_tab(tab).is_some() {
            self.schedule_persist();
        }
        self.project_tab(tab);
    }

    pub(super) fn map_page_pin(&self, tab: ItemId) -> Option<bool> {
        if let Some((_, pin)) = self.home.opening_map_page.filter(|(id, _)| *id == tab) {
            return Some(pin);
        }
        if let Some(binding) = self.desk_current_binding(tab) {
            if let Some(pin) = self
                .home
                .desks
                .verified
                .get(&binding.profile)?
                .map_tabs
                .get(&tab)
            {
                return Some(*pin);
            }
        }
        if self
            .items
            .tab(tab)
            .and_then(|state| state.desk_admission.as_deref())
            .is_some_and(|p| p.search.is_some() && p.parent.is_some())
        {
            return Some(false);
        }
        let origin = self.home.origins.get(&tab)?;
        self.home
            .searches
            .get(origin.search)?
            .page(tab)
            .filter(|page| page.row.is_some())
            .map(|_| false)
    }
    fn desk_save_page(
        &mut self,
        tab: ItemId,
        binding: DeskTabPage,
        existing: bool,
    ) -> Result<(), WorkError> {
        if !self.desk_tab_eligible(tab, binding.profile, binding.space) {
            self.desk_abandon_page(tab);
            return Err(WorkError::Invalid);
        }
        let (profile, space) = (binding.profile, binding.space);
        let result = self.desk_call(
            profile,
            DeskCall::PageBind {
                space,
                environment: binding.desk,
                page: binding.page.clone(),
                existing,
            },
        );
        match result {
            Ok(DeskReply::Saved) => {}
            Err(WorkError::OutcomeUnknown) => {
                self.desk_abandon_page(tab);
                return Err(WorkError::OutcomeUnknown);
            }
            Err(error) => {
                if existing && matches!(error, WorkError::Conflict | WorkError::NotFound) {
                    self.desk_abandon_page(tab);
                }
                return Err(error);
            }
            _ => return Err(WorkError::Unavailable),
        }
        self.items.take_desk_admission(tab);
        let record = binding.agreement();
        let changed = self.items.set_tab_desk(tab, Some(record));
        if let Some(roster) = self.home.desks.verified.get_mut(&profile) {
            roster.listed.insert((space, binding.desk));
            roster.tabs.insert(tab, record);
            if binding.page.map_destination() {
                roster.map_tabs.insert(tab, binding.page.pinned);
            }
        } else {
            self.desk_reconcile(profile);
        }
        if changed {
            self.schedule_persist();
            self.project_tab(tab);
        }
        self.home_changed(profile, space);
        if changed {
            self.desk_keep_visible_focus();
            self.project_items();
        }
        Ok(())
    }

    fn desk_release_tab(&mut self, tab: ItemId) -> Option<TabDesk> {
        self.items.take_desk_admission(tab);
        let record = self
            .items
            .tab(tab)
            .and_then(|state| state.desk.as_deref().copied());
        self.items.set_tab_desk(tab, None);
        if let Some(record) = record {
            if let Some(roster) = self.home.desks.verified.get_mut(&record.profile) {
                roster.tabs.remove(&tab);
                roster.map_tabs.remove(&tab);
            }
            self.home_changed(record.profile, record.space);
        }
        self.home_detach_search_tab(tab, record);
        record
    }

    pub(super) fn desk_return_after_close(&mut self, tab: ItemId) -> Option<Vec<Effect>> {
        let (closed, binding, opener) = self.home.desks.closing.take()?;
        let window = self.windows.focused()?;
        if closed != tab
            || !self.home_on()
            || (binding.profile, binding.space) != (window.profile, window.space)
        {
            return None;
        }
        if let Some(opener) = opener.filter(|opener| {
            self.desk_current_binding(*opener)
                .is_some_and(|b| b.desk == binding.desk)
        }) {
            return Some(self.focus_tab(opener));
        }
        self.desk_select(binding.profile, binding.space, binding.desk)
            .ok()?;
        self.show_home()
    }
    pub(super) fn desk_leave_tab(&mut self, tab: ItemId) {
        self.home.desks.scroll_restore.remove(&tab);
        if self.home_on()
            && self
                .windows
                .focused()
                .is_some_and(|w| w.active == Some(tab))
        {
            self.home.desks.closing = self.desk_current_binding(tab).and_then(|binding| {
                let parent = self.desk_binding(tab)?.page.parent;
                let opener = parent.and_then(|page| {
                    self.home
                        .desks
                        .verified
                        .get(&binding.profile)?
                        .tabs
                        .iter()
                        .find(|(_, b)| b.desk == binding.desk && b.page == page)
                        .map(|(t, _)| *t)
                });
                Some((tab, binding, opener))
            });
        }
        if let Some((store, profile)) = self
            .tab_previews
            .store
            .as_ref()
            .zip(self.profile_of_item(tab))
            .filter(|(_, profile)| !self.incognito_profile(*profile))
        {
            store.forget_tab_preview(profile, tab);
        }
        let eligible = self
            .items
            .tab(tab)
            .and_then(|state| state.desk.as_deref().copied())
            .is_some_and(|record| self.desk_agrees(tab, record));
        let Some(binding) = self.desk_release_tab(tab).filter(|_| eligible) else {
            return;
        };
        let _ = self.desk_call(
            binding.profile,
            DeskCall::PageDetach {
                environment: binding.desk,
                page: binding.page,
                tab,
                closed_ms: tabs::unix_millis().unwrap_or(0),
            },
        );
    }

    fn desk_open_page(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        desk: WorkEnvironmentId,
        page: DeskPageId,
    ) -> Result<DeskResponseV1, WorkError> {
        if self.desk_selection(profile, space)? != Some(desk) {
            return Err(WorkError::NotFound);
        }
        let record = self.desk_contents(profile, space, desk)?;
        let mut stored = record
            .pages
            .into_iter()
            .find(|item| item.id == page)
            .ok_or(WorkError::NotFound)?;
        if let Some(tab) = stored.tab {
            let roster = self.desk_roster(profile, vec![tab])?;
            if roster.pages.into_iter().any(|binding| {
                (
                    binding.profile,
                    binding.space,
                    binding.desk,
                    binding.page.id,
                ) == (profile, space, desk, page)
                    && self.desk_agrees(tab, binding.agreement())
            }) {
                let focused = self.windows.focused().and_then(|window| window.active) == Some(tab);
                let mut effects = if focused {
                    Vec::new()
                } else {
                    self.focus_tab(tab)
                };
                if self.items.tab(tab).is_some_and(|t| !t.has_view()) {
                    effects.extend(self.items.navigate(tab, &stored.url));
                }
                return if self.commit(effects).rejected {
                    Err(WorkError::Unavailable)
                } else {
                    Ok(DeskResponseV1::Selected { id: desk })
                };
            }
            if self
                .items
                .tab(tab)
                .and_then(|state| state.desk.as_deref())
                .is_some_and(|record| {
                    (record.profile, record.space, record.desk, record.page)
                        == (profile, space, desk, page)
                })
            {
                self.desk_abandon_page(tab);
            }
        }
        let url = url::Url::parse(&stored.url).map_err(|_| WorkError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") || !navigation::is_allowed(&url) {
            return Err(WorkError::Invalid);
        }
        let (tab, mut effects) = self.open_tab_with_id().ok_or(WorkError::Capacity)?;
        if stored.map_destination() {
            self.seed_stored_page(tab, profile, desk, &stored);
        }
        effects.extend(self.items.navigate(tab, url.as_str()));
        self.home.opening_map_page = stored.map_destination().then_some((tab, stored.pinned));
        let native = self.commit(effects);
        self.home.opening_map_page = None;
        if native.rejected {
            self.close_in_any_space(tab);
            return Err(WorkError::Unavailable);
        }
        stored.closed_ms = None;
        stored.tab = Some(tab);
        let binding = DeskTabPage {
            profile,
            desk,
            space,
            page: stored,
        };
        if let Err(error) = self.desk_save_page(tab, binding.clone(), false) {
            if error == WorkError::OutcomeUnknown {
                self.desk_abandon_page(tab);
            } else {
                self.close_in_any_space(tab);
            }
            return Err(error);
        }
        self.desk_attach_search(tab, binding.page);
        self.project_tab(tab);
        self.home_changed(profile, space);
        Ok(DeskResponseV1::Applied)
    }

    pub(super) fn desk_restore_scroll(&mut self, tab: ItemId) {
        let Some(nav) = self.tab_preview_navigation(tab) else {
            return;
        };
        if self
            .items
            .tab(tab)
            .is_none_or(|t| t.loading || t.url.is_none())
        {
            return;
        }
        let Some((url, scroll)) = self.home.desks.scroll_restore.remove(&tab) else {
            return;
        };
        if self
            .items
            .tab(tab)
            .and_then(|t| t.url.as_ref())
            .is_some_and(|u| u.as_str() == url)
            && scroll != 0
        {
            self.engine.restore_map_scroll(tab, url, nav, scroll);
        }
    }

    pub(super) fn prepare_map_restore(&mut self, tab: ItemId, url: &str) {
        if self.home.desks.scroll_restore.contains_key(&tab) || self.map_page_pin(tab).is_none() {
            return;
        }
        let Some(binding) = self.desk_binding(tab).filter(|b| b.page.url == url) else {
            return;
        };
        self.seed_stored_page(tab, binding.profile, binding.desk, &binding.page);
    }

    fn seed_stored_page(
        &mut self,
        tab: ItemId,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        page: &DeskPage,
    ) {
        self.home
            .desks
            .scroll_restore
            .insert(tab, (page.url.clone(), page.scroll));
        if let Ok(name) = DeskPictureName::of(&DeskPictureNode::Page { page: page.id }) {
            if let Some((_, bytes)) = self.desk_read_picture(profile, desk, name) {
                self.seed_map_cover(tab, &page.url, bytes);
            }
        }
    }

    pub(super) fn save_map_scroll(&mut self, tab: ItemId, url: String, scroll: i32) {
        if let Some(binding) = self.desk_current_binding(tab) {
            let _ = self.desk_call(
                binding.profile,
                DeskCall::MapScroll {
                    binding,
                    tab,
                    url,
                    scroll,
                },
            );
        }
    }

    fn desk_attach_search(&mut self, tab: ItemId, page: DeskPage) {
        let Some(id) = page.search else { return };
        self.home.origins.insert(
            tab,
            Origin {
                search: id,
                opener: None,
            },
        );
        let Some(search) = self.home.searches.get_mut(id) else {
            return;
        };
        if page.row.is_none() && page.parent.is_none() {
            search.results = Some(tab);
            search.results_url = Some(page.url.clone());
            search.results_seen = true;
        } else {
            let historical = ItemId::from(u128::from_be_bytes(page.id.bytes()));
            let reopened = Page {
                tab,
                row: page.row.clone(),
                open: true,
                title: page.title.clone(),
                host: page.host.clone(),
            };
            if let Some(closed) = search.page_mut(historical) {
                *closed = reopened;
            } else {
                search.keep_page(reopened);
            }
        }
    }

    pub(super) fn desk_put_picture(
        &mut self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        node: DeskPictureNode,
        bytes: Vec<u8>,
    ) -> bool {
        let Some(mime) = DeskPictureMime::sniff(&bytes) else {
            return false;
        };
        matches!(
            self.desk_call(
                profile,
                DeskCall::PicturePut {
                    key: DeskPictureKey {
                        environment: desk,
                        node
                    },
                    mime,
                    bytes,
                }
            ),
            Ok(DeskReply::PictureStored { .. })
        )
    }

    pub(super) fn desk_search_picture(
        &mut self,
        id: SearchId,
        node: DeskPictureNode,
        bytes: Vec<u8>,
    ) -> Option<bool> {
        let desk = *self.home.desks.searches.get(&id)?;
        let profile = self.home.searches.get(id)?.profile;
        Some(self.desk_put_picture(profile, desk, node, bytes))
    }

    #[cfg(test)]
    pub(super) fn desk_page_picture(&mut self, tab: ItemId, bytes: &[u8]) -> bool {
        self.desk_page_picture_at(tab, bytes, None)
    }

    pub(super) fn desk_page_picture_at(
        &mut self,
        tab: ItemId,
        bytes: &[u8],
        scroll: Option<i32>,
    ) -> bool {
        let Some(binding) = self.desk_binding(tab) else {
            return false;
        };
        if binding.page.map_destination() || binding.page.agent.is_some() {
            return self.desk_map_frame(&binding, tab, bytes, scroll);
        }
        let node = match (binding.page.search, &binding.page.row, binding.page.parent) {
            (Some(search), None, None) => {
                if !self
                    .items
                    .tab(tab)
                    .and_then(|t| t.url.as_ref())
                    .is_some_and(|url| self.home_shows_results(search, url))
                {
                    return false;
                }
                DeskPictureNode::Results { search }
            }
            _ => DeskPictureNode::Page {
                page: binding.page.id,
            },
        };
        let Some(mime) = DeskPictureMime::sniff(bytes) else {
            return false;
        };
        let written = matches!(
            self.desk_call(
                binding.profile,
                DeskCall::TabPicturePut {
                    binding: binding.agreement(),
                    tab,
                    key: DeskPictureKey {
                        environment: binding.desk,
                        node
                    },
                    mime,
                    bytes: bytes.to_vec(),
                }
            ),
            Ok(DeskReply::PictureStored { .. })
        );
        if written {
            self.home_changed(binding.profile, binding.space);
        }
        written
    }

    pub(super) fn desk_map_frame(
        &mut self,
        binding: &DeskTabPage,
        tab: ItemId,
        bytes: &[u8],
        scroll: Option<i32>,
    ) -> bool {
        let Some(url) = self.items.tab(tab).and_then(|state| state.url.as_ref()) else {
            return false;
        };
        let url = url.to_string();
        let written = matches!(
            self.desk_call(
                binding.profile,
                DeskCall::MapFrame {
                    binding: binding.agreement(),
                    tab,
                    url,
                    bytes: bytes.to_vec(),
                    scroll
                }
            ),
            Ok(DeskReply::PictureStored { .. })
        );
        if written {
            if binding.page.agent.is_some() {
                self.desk_agent_changed(
                    crate::home::DeskAgentScope {
                        profile: binding.profile,
                        space: binding.space,
                    },
                    binding.desk,
                );
            } else {
                self.home_changed(binding.profile, binding.space);
            }
        }
        written
    }
    pub(super) fn desk_is_focused(&self, profile: ProfileId) -> bool {
        self.windows
            .focused()
            .is_some_and(|window| window.profile == profile)
            && self.desk_profile(profile)
    }

    pub(super) fn desk_live_frame_is_owned(
        &mut self,
        profile: ProfileId,
        work: zephium_core::work::WorkId,
    ) -> bool {
        let Ok(DeskReply::Owner(Some(desk))) =
            self.desk_call(profile, DeskCall::AgentOwnerOf { objective: work })
        else {
            return false;
        };
        self.desk_in_front(profile, desk)
    }

    pub(super) fn desk_in_front(&self, profile: ProfileId, desk: WorkEnvironmentId) -> bool {
        if !self.desk_is_focused(profile) {
            return false;
        }
        let Some(space) = self.windows.focused().map(|window| window.space) else {
            return false;
        };
        self.selected_desk(profile, space) == Some(desk)
    }

    pub(super) fn desk_read_picture(
        &mut self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        name: DeskPictureName,
    ) -> Option<(DeskPictureMime, Vec<u8>)> {
        if !self.desk_in_front(profile, desk) {
            return None;
        }
        match self
            .desk_call(
                profile,
                DeskCall::PictureRead {
                    environment: desk,
                    name,
                },
            )
            .ok()?
        {
            DeskReply::Picture { mime, bytes } => Some((mime, bytes.0)),
            _ => None,
        }
    }

    pub(super) fn desk_projection(&mut self) -> Option<DeskProjection> {
        if !self.home_on() {
            return None;
        }
        self.desk_hydrate();
        let window = self.windows.focused()?;
        let (profile, space) = (window.profile, window.space);
        if !self.desk_profile(profile) {
            return None;
        }
        let desk = self.desk_selection(profile, space).ok()??;
        let DeskReply::Contents(record) = self
            .desk_call(profile, DeskCall::ContentsWithSummary { id: desk })
            .ok()?
        else {
            return None;
        };
        if record.space != space {
            return None;
        }
        let pages = record
            .pages
            .into_iter()
            .map(|mut page| {
                page.tab = self.desk_page_tab(profile, desk, &page);
                if page.tab.is_none() {
                    page.closed_ms = Some(page.closed_ms.unwrap_or(page.opened_ms));
                }
                page
            })
            .collect();
        let mut failed: Vec<_> = self.home.desks.failed.iter().copied().collect();
        failed.sort_unstable();
        Some(DeskProjection {
            profile,
            id: desk,
            summary: record.summary,
            pages,
            pictures: record.pictures,
            failed,
            pictures_dropped: record.pictures_dropped,
            held_pictures: record.held_pictures,
            unreadable: record.unreadable,
        })
    }
}

fn held_key(raw: &str) -> Result<i64, WorkError> {
    if raw.len() > i64::MIN.to_string().len() {
        return Err(WorkError::Invalid);
    }
    raw.parse::<i64>()
        .ok()
        .filter(|key| key.to_string() == raw)
        .ok_or(WorkError::Invalid)
}

fn page_title(raw: &str) -> String {
    let mut title = clipped(raw, MAX_DESK_PAGE_TITLE_BYTES);
    title.retain(|character| !character.is_control());
    title
}

#[cfg(test)]
mod visibility_tests {
    use super::*;
    use crate::home::MapKind;
    use crate::shell::tests::home::home_shell;
    use zephium_core::work::DeskPageId;

    #[test]
    fn a_kept_destination_is_independent_and_back_returns_without_closing_its_tab() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(zephium_store::SqliteStore::open(dir.path()).unwrap());
        let (mut shell, _, maps, _) = home_shell(Ok(MapKind::Place));
        shell.store = store.clone();
        shell.publish_current_session();
        assert!(shell.store.flush());
        let search = SearchId(101);
        let id = "0123456789abcdef";
        let url = url::Url::parse("https://example.org/guide").unwrap();
        let target = url.clone();
        let attachment = crate::home::HomeMapsAttachment::with_cache(
            maps,
            |_, _, _| {},
            &store,
            move |s, d| {
                (s == search && d == id)
                    .then(|| (target.clone(), "Guide".into(), "example.org".into(), 1))
            },
        );
        shell.handle(Command::Home(Box::new(HomeCommand::Attach(attachment))));
        let w = shell.windows.focused().unwrap();
        let (profile, space, home) = (w.profile, w.space, w.active.unwrap());
        let desk = shell.desk_create(profile, space, "Reading".into()).unwrap();
        shell.home.searches.record(Search {
            id: search,
            text: "guide".into(),
            at_ms: 123,
            kind: SearchKind::Other,
            engine: Default::default(),
            profile,
            space,
            map: Some(MapId(1)),
            results: None,
            results_url: None,
            results_seen: false,
            pages: vec![],
        });
        shell.desk_save_new_search(search, true).unwrap();
        let intent = |id: &str| DeskIntentV1::KeepDestination {
            search: search.to_string(),
            id: id.into(),
        };
        assert!(matches!(
            shell.desk_intent(intent("ffffffffffffffff")),
            DeskResponseV1::Error { .. }
        ));
        for _ in 0..2 {
            assert!(matches!(
                shell.desk_intent(intent(id)),
                DeskResponseV1::Applied
            ));
        }
        let record = shell.desk_contents(profile, space, desk).unwrap();
        assert_eq!(record.pages.len(), 1);
        let page = &record.pages[0];
        assert!(page.search.is_none());
        assert_eq!(page.url, url.as_str());
        assert!(shell.back_to_desk_at_history_start(home).is_none());
        shell.desk_open_page(profile, space, desk, page.id).unwrap();
        let tab = shell.windows.focused().unwrap().active.unwrap();
        assert_ne!(tab, home);
        assert_eq!(shell.switcher_desk_name(tab).as_deref(), Some("Reading"));
        assert_eq!(
            shell.operation_history(tab, true).reason,
            OperationReason::HistoryUnavailable
        );
        assert_eq!(
            shell.operation_history(tab, false).reason,
            OperationReason::NativeWorkPending
        );
        assert_eq!(shell.windows.focused().unwrap().active, Some(home));
        assert!(shell.items.tab(tab).is_some());
    }

    #[test]
    fn a_tab_has_sidebar_membership_only_with_a_known_selection_and_binding() {
        for (case, listed, selection, verified, expect_visible) in [
            ("selected", true, Some(true), true, true),
            ("background", true, Some(false), true, false),
            ("unknown or deleted desk", false, Some(false), true, true),
            ("no selection", true, None, true, true),
            ("unverified tab", true, Some(false), false, true),
            ("unavailable store", true, Some(false), true, true),
            ("unloaded roster", true, Some(false), true, true),
            ("unknown selection", true, Some(false), true, true),
        ] {
            let (mut shell, _, _, _) = home_shell(Ok(MapKind::Place));
            let window = shell.windows.focused().unwrap();
            let (profile, space) = (window.profile, window.space);
            let tab = window.active.unwrap();
            let desk = WorkEnvironmentId::from(1);
            let other = WorkEnvironmentId::from(2);
            let binding = TabDesk {
                profile,
                space,
                desk,
                page: DeskPageId::from(1),
            };
            assert!(shell.items.set_tab_desk(tab, Some(binding)));
            let mut roster = VerifiedDesks::default();
            if verified {
                roster.tabs.insert(tab, binding);
            }
            if listed {
                roster.listed.insert((space, desk));
            }
            if case != "unknown selection" {
                roster.listed.insert((space, other));
            }
            shell.home.desks.active =
                selection.map(|same| (profile, space, if same { desk } else { other }));
            if case != "unloaded roster" {
                shell.home.desks.verified.insert(profile, roster);
            }
            if case == "unavailable store" {
                shell.desk_observe_store(profile, &Err::<(), _>(WorkError::Unavailable));
            }
            let window = shell.windows.focused().unwrap();
            let has_desk = matches!(case, "selected" | "background");
            let snapshot = shell.items_snapshot().unwrap();
            let selected = selection
                .filter(|_| {
                    !matches!(
                        case,
                        "unavailable store" | "unloaded roster" | "unknown selection"
                    )
                })
                .map(|same| if same { desk } else { other });
            assert_eq!(snapshot.selected_desk_id, selected, "{case}");
            let view = snapshot
                .tabs
                .iter()
                .find(|view| view.id == tab.to_string())
                .unwrap();
            assert_eq!(view.desk_id, has_desk.then_some(desk), "{case}");
            assert_eq!(
                shell.visible_tab_order(window).contains(&tab),
                expect_visible,
                "{case}"
            );
        }
    }
}
