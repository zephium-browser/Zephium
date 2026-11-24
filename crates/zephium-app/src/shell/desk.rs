use std::collections::{HashMap, HashSet};
use std::time::Duration;

use zephium_core::home::{clipped, MapId, Origin, Page, PageRow, Search, SearchId, SearchKind};
use zephium_core::work::desk::{
    DeskCall, DeskContents, DeskErasure, DeskPage, DeskPictureKey, DeskPictureMime,
    DeskPictureName, DeskPictureNode, DeskReply, DeskSearch, DeskSearchBody, DeskTabPage,
    MAX_DESKS_PER_ERASURE, MAX_DESKS_PER_PROFILE, MAX_DESK_PAGE_HOST_BYTES,
    MAX_DESK_PAGE_TITLE_BYTES, MAX_DESK_TAB_PAGES,
};
use zephium_core::work::environment::{
    WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentIntent, WorkEnvironmentReply,
};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_core::work::{DeskPageId, WorkCommandId, WorkEnvironmentId, WorkError};
use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

use super::*;
use crate::home::{DeskProjection, MapRestore};

const DESK_STORE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_ERASURE_BATCHES: usize = MAX_DESKS_PER_PROFILE.div_ceil(MAX_DESKS_PER_ERASURE);
const DEFAULT_DESK_TITLE: &str = "Desk";
const PLAIN_BODY: &str = r#"{"v":1}"#;
const PENDING_MAP_BODY: &str = r#"{"v":1,"pending":true}"#;

#[derive(Clone, Copy)]
struct PendingPage {
    profile: ProfileId,
    space: SpaceId,
    desk: WorkEnvironmentId,
    parent: Option<DeskPageId>,
    search: Option<SearchId>,
}

struct PendingSearch {
    desk: WorkEnvironmentId,
    body: DeskSearchBody,
    results: Option<DeskPage>,
}

#[derive(Default)]
pub(super) struct Desks {
    active: Option<(ProfileId, SpaceId, WorkEnvironmentId)>,
    tabs: HashMap<ItemId, DeskTabPage>,
    awaiting_page: HashMap<ItemId, PendingPage>,
    searches: HashMap<SearchId, WorkEnvironmentId>,
    failed: HashSet<SearchId>,
    unsaved: HashMap<SearchId, PendingSearch>,
}

impl Shell {
    pub(super) fn selected_desk(
        &self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Option<WorkEnvironmentId> {
        self.home.desks.active.and_then(|(owner, current, desk)| {
            (self.home_on() && (owner, current) == (profile, space)).then_some(desk)
        })
    }

    fn desk_profile(&self, profile: ProfileId) -> bool {
        self.profiles
            .get(profile)
            .is_some_and(|profile| profile.kind != ProfileKind::Incognito)
            && !self.profile_deletion_quarantines(profile)
            && !self.degraded_storage_profiles.contains(&profile)
    }

    fn desk_store(&self, profile: ProfileId, request: WorkRequest) -> Result<WorkReply, WorkError> {
        if !self.desk_profile(profile) {
            return Err(WorkError::ProfileUnavailable);
        }
        let (done, reply) = std::sync::mpsc::sync_channel(1);
        self.store.work_document(
            profile,
            request,
            Box::new(move |outcome| {
                let _ = done.try_send(outcome);
            }),
        )?;
        reply
            .recv_timeout(DESK_STORE_TIMEOUT)
            .map_err(|_| WorkError::OutcomeUnknown)?
    }

    fn desk_call(&self, profile: ProfileId, call: DeskCall) -> Result<DeskReply, WorkError> {
        let space = match &call {
            DeskCall::Delete { space, .. }
            | DeskCall::DeleteSpace { space }
            | DeskCall::HeldMove { space, .. }
            | DeskCall::Find { space, .. } => self
                .spaces
                .get(*space)
                .is_some_and(|owner| owner.profile == profile),
            _ => false,
        };
        match self.desk_store(
            profile,
            WorkRequest::Desk {
                call,
                space_available: space,
            },
        )? {
            WorkReply::Desk(reply) => Ok(reply),
            _ => Err(WorkError::Unavailable),
        }
    }

    fn desk_environment(
        &self,
        profile: ProfileId,
        call: WorkEnvironmentCall,
    ) -> Result<WorkEnvironmentReply, WorkError> {
        let space_available = call.space().is_none_or(|space| {
            self.spaces
                .get(space)
                .is_some_and(|space| space.profile == profile)
        });
        match self.desk_store(
            profile,
            WorkRequest::Environment {
                call,
                space_available,
                browser_available: false,
                note_available: false,
            },
        )? {
            WorkReply::Environment(reply) => Ok(reply),
            _ => Err(WorkError::Unavailable),
        }
    }

    fn desk_read(
        &self,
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
        &self,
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
        &self,
        profile: ProfileId,
        space: SpaceId,
        after: Option<WorkEnvironmentId>,
        limit: u16,
    ) -> Result<WorkEnvironmentReply, WorkError> {
        self.desk_environment(
            profile,
            WorkEnvironmentCall::List {
                space,
                after,
                limit,
            },
        )
    }

    fn desk_select(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        id: WorkEnvironmentId,
    ) -> Result<(), WorkError> {
        self.desk_before_write(profile, id);
        let record = self.desk_contents(profile, space, id)?;
        match self.desk_environment(profile, WorkEnvironmentCall::Open { id })? {
            WorkEnvironmentReply::Snapshot { snapshot } if snapshot.space == space => {}
            _ => return Err(WorkError::Unavailable),
        }
        let previous = self.home.desks.active;
        self.desk_load(profile, *record);
        if let Some((owner, prior_space, prior)) = previous {
            if owner == profile && prior_space == space && prior != id {
                self.desk_erase_batch(owner, DeskCall::Leave { id: prior });
            }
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
        if !self
            .store
            .flush_until(std::time::Instant::now() + DESK_STORE_TIMEOUT)
        {
            return Err(WorkError::Unavailable);
        }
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
        self.desk_discard_unsaved_outside(profile, space);
        if !self.home_on()
            || !self.desk_profile(profile)
            || self
                .home
                .desks
                .active
                .is_some_and(|(owner, current, _)| (owner, current) == (profile, space))
        {
            return;
        }
        if let Ok(WorkEnvironmentReply::Page {
            selected: Some(id), ..
        }) = self.desk_list(profile, space, None, 1)
        {
            if let Ok(record) = self.desk_contents(profile, space, id) {
                self.desk_load(profile, *record);
            }
        }
    }

    fn desk_ensure(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
    ) -> Result<WorkEnvironmentId, WorkError> {
        self.desk_hydrate();
        if let Some((owner, current, id)) = self.home.desks.active {
            if (owner, current) == (profile, space) {
                return Ok(id);
            }
        }
        match self.desk_list(profile, space, None, 1)? {
            WorkEnvironmentReply::Page {
                selected: None,
                held: 0,
                ..
            } => self.desk_create(profile, space, DEFAULT_DESK_TITLE.into()),
            WorkEnvironmentReply::Page {
                selected: Some(id), ..
            } => {
                let record = self.desk_contents(profile, space, id)?;
                self.desk_load(profile, *record);
                Ok(id)
            }
            _ => Err(WorkError::Unavailable),
        }
    }

    fn desk_has_no_selection(&self, profile: ProfileId, space: SpaceId) -> bool {
        matches!(
            self.desk_list(profile, space, None, 1),
            Ok(WorkEnvironmentReply::Page {
                selected: None,
                held: 0,
                ..
            })
        )
    }

    fn desk_load(&mut self, profile: ProfileId, record: DeskContents) {
        let Some(window) = self.windows.focused().map(|w| w.id) else {
            return;
        };
        if let Some((owner, space, prior)) = self.home.desks.active {
            if prior == record.id && owner == profile && space == record.space {
                self.desk_restore_selection(profile, &record);
                return;
            }
            let live: Vec<_> = self
                .home
                .desks
                .tabs
                .iter()
                .filter_map(|(tab, binding)| {
                    (binding.desk == prior && binding.profile == owner)
                        .then(|| self.home.origins.get(tab).map(|origin| (*tab, *origin)))
                        .flatten()
                })
                .collect();
            let old = self
                .home
                .searches
                .forget_where(|search| search.profile == owner && search.space == space);
            for search in old {
                self.desk_drop_search_cache(search.id);
                self.home_let_go(search, false);
            }
            self.home.origins.extend(live);
        }
        self.home.desks.active = Some((profile, record.space, record.id));
        self.desk_restore_selection(profile, &record);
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
            if matches!(stored.kind, SearchKind::Other | SearchKind::Address) {
                if stored.kind == SearchKind::Other {
                    search.results_url = search
                        .engine
                        .search(&search.text)
                        .map(|url| url.to_string());
                }
                if stored.body.as_str() != PLAIN_BODY {
                    self.home.desks.failed.insert(search.id);
                }
            } else if matches!(stored.kind, SearchKind::Place | SearchKind::Compare) {
                let map = MapId(self.home.next());
                if self.home.maps.as_ref().is_some_and(|maps| {
                    maps.restore(MapRestore {
                        map,
                        search: search.id,
                        window,
                        profile,
                        body: &stored.body,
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

    fn desk_restore_selection(&mut self, profile: ProfileId, record: &DeskContents) {
        self.desk_restore_tabs(
            profile,
            record
                .pages
                .iter()
                .filter_map(|page| page.tab)
                .filter(|tab| self.desk_tab_eligible(*tab, profile, record.space))
                .collect(),
            Some(record.id),
            false,
        );
    }

    fn desk_tab_eligible(&self, tab: ItemId, profile: ProfileId, space: SpaceId) -> bool {
        self.desk_profile(profile)
            && self.item_in_scope(tab, profile, space)
            && self
                .items
                .tab(tab)
                .is_some_and(|tab| tab.content == zephium_core::item::TabContent::Web)
    }

    fn desk_agrees(&self, tab: ItemId, binding: &DeskTabPage) -> bool {
        binding.page.tab == Some(tab)
            && self.desk_tab_eligible(tab, binding.profile, binding.space)
            && self
                .items
                .tab(tab)
                .and_then(|state| state.desk.as_deref().copied())
                == Some(binding.agreement())
    }

    pub(super) fn desk_current_binding(&self, tab: ItemId) -> Option<&DeskTabPage> {
        self.home
            .desks
            .tabs
            .get(&tab)
            .filter(|binding| self.desk_agrees(tab, binding))
    }

    fn desk_binding(&mut self, tab: ItemId) -> Option<DeskTabPage> {
        let agreement = self
            .items
            .tab(tab)
            .and_then(|state| state.desk.as_deref().copied());
        let Some(agreement) =
            agreement.filter(|record| self.desk_tab_eligible(tab, record.profile, record.space))
        else {
            self.desk_revoke_tab(tab);
            return None;
        };
        let roster = self.desk_roster(agreement.profile, vec![tab]).ok()?;
        let binding = roster
            .pages
            .into_iter()
            .find(|binding| self.desk_agrees(tab, binding));
        if let Some(binding) = &binding {
            self.home.desks.tabs.insert(tab, binding.clone());
        } else {
            self.desk_revoke_tab(tab);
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
                (binding.profile, binding.desk, binding.page.id) == (profile, desk, page.id)
            })
            .map(|_| tab)
    }

    fn desk_roster(
        &self,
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

    fn desk_restore_tabs(
        &mut self,
        profile: ProfileId,
        live: Vec<ItemId>,
        only: Option<WorkEnvironmentId>,
        sweep: bool,
    ) -> bool {
        let checked: HashSet<_> = live.iter().copied().collect();
        let Ok(roster) = self.desk_roster(profile, live) else {
            return false;
        };
        if roster.truncated || roster.unreadable != 0 {
            crate::diagnostic!(
                "desk: tab roster truncated={}, unreadable={}",
                roster.truncated,
                roster.unreadable
            );
        }
        let admitted: HashMap<_, _> = roster
            .pages
            .into_iter()
            .filter_map(|record| {
                let tab = record.page.tab?;
                self.desk_agrees(tab, &record).then_some((tab, record))
            })
            .collect();
        let stale: Vec<_> = self
            .desk_tab_records(profile)
            .into_iter()
            .filter(|(tab, binding)| {
                (only.is_none_or(|desk| desk == binding.desk)
                    || (!roster.truncated && checked.contains(tab)))
                    && !admitted.contains_key(tab)
            })
            .map(|(tab, _)| tab)
            .collect();
        if !roster.truncated {
            for tab in stale {
                self.desk_revoke_tab(tab);
            }
        }
        if sweep && !self.desk_sweep_claims(profile) {
            return false;
        }
        let parents: HashMap<_, _> = admitted
            .iter()
            .map(|(tab, record)| ((record.desk, record.page.id), *tab))
            .collect();
        for (tab, record) in admitted {
            if only.is_some_and(|desk| desk != record.desk) {
                continue;
            }
            if let Some(search) = record.page.search {
                self.home.origins.insert(
                    tab,
                    Origin {
                        search,
                        opener: record
                            .page
                            .parent
                            .and_then(|parent| parents.get(&(record.desk, parent)).copied()),
                    },
                );
            }
            self.home.desks.tabs.insert(tab, record);
        }
        true
    }

    fn desk_tab_records(
        &self,
        profile: ProfileId,
    ) -> Vec<(ItemId, zephium_core::work::desk::TabDesk)> {
        self.spaces
            .iter()
            .filter(|space| space.profile == profile)
            .flat_map(|space| self.space_tab_order(space.id))
            .filter_map(|tab| {
                let record = *self.items.tab(tab)?.desk.as_deref()?;
                self.desk_tab_eligible(tab, record.profile, record.space)
                    .then_some((tab, record))
            })
            .collect()
    }

    fn desk_sweep_claims(&self, profile: ProfileId) -> bool {
        // Desk calls share the store's ordered writer. A sweep runs after
        // any previously dispatched write, including one whose reply timed out.
        matches!(
            self.desk_call(
                profile,
                DeskCall::SweepTabClaims {
                    agreements: self.desk_tab_records(profile),
                }
            ),
            Ok(DeskReply::Saved)
        )
    }

    pub(super) fn desk_bootstrap(&mut self) -> (bool, bool) {
        let Some(profile) = self.windows.focused().map(|w| w.profile) else {
            return (false, false);
        };
        let before = self.desk_tab_records(profile);
        let checked = self.desk_open_profile(profile);
        (checked, before != self.desk_tab_records(profile))
    }

    pub(super) fn desk_open_profile(&mut self, profile: ProfileId) -> bool {
        if !self.desk_profile(profile) {
            return false;
        }
        let live = self
            .desk_tab_records(profile)
            .into_iter()
            .map(|(tab, _)| tab)
            .collect();
        if !self.desk_restore_tabs(profile, live, None, true) {
            return false;
        }
        self.desk_hydrate();
        true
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
        if self
            .home
            .desks
            .active
            .is_some_and(|(owner, _, id)| owner == profile && erasure.desks.contains(&id))
        {
            if let Some((_, space, _)) = self.home.desks.active.take() {
                for search in self
                    .home
                    .searches
                    .forget_where(|search| search.profile == profile && search.space == space)
                {
                    self.desk_drop_search_cache(search.id);
                    self.home_let_go(search, false);
                }
                self.home_changed(profile, space);
            }
        }
        for (tab, binding) in self.desk_tab_records(profile) {
            if erasure.desks.contains(&binding.desk) {
                self.desk_revoke_tab(tab);
            }
        }
        self.home.desks.awaiting_page.retain(|_, pending| {
            pending.profile != profile || !erasure.desks.contains(&pending.desk)
        });
        if !erasure.desks.is_empty() || !erasure.works.is_empty() || !erasure.media.is_empty() {
            (self.emit)(Projection::DeskErased { profile, erasure });
        }
    }

    pub(super) fn desk_intent(&mut self, intent: DeskIntentV1) -> DeskResponseV1 {
        self.desk_apply(intent)
            .unwrap_or_else(|error| DeskResponseV1::Error {
                error: error.into(),
            })
    }

    fn desk_apply(&mut self, intent: DeskIntentV1) -> Result<DeskResponseV1, WorkError> {
        use DeskIntentV1 as Intent;
        use DeskResponseV1 as Response;
        let (profile, space) = self
            .windows
            .focused()
            .map(|w| (w.profile, w.space))
            .ok_or(WorkError::ProfileUnavailable)?;
        if !self.home_on() || !self.desk_profile(profile) {
            return Err(WorkError::ProfileUnavailable);
        }
        match intent {
            Intent::List { after, limit } => match self.desk_list(profile, space, after, limit)? {
                WorkEnvironmentReply::Page {
                    works,
                    next,
                    selected,
                    held,
                } => Ok(Response::Listed {
                    desks: works,
                    next,
                    selected,
                    held,
                }),
                _ => Err(WorkError::Unavailable),
            },
            Intent::Create { title } => {
                let id = self.desk_create(profile, space, title)?;
                self.desk_front(profile, space);
                Ok(Response::Selected { id })
            }
            Intent::Open { id } => {
                self.desk_select(profile, space, id)?;
                self.desk_front(profile, space);
                Ok(Response::Selected { id })
            }
            Intent::Rename {
                id,
                revision,
                title,
            } => {
                self.desk_before_write(profile, id);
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
            Intent::OpenPage { desk, page } => self.desk_open_page(profile, space, desk, page),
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
        &self,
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
        let search = self.home.searches.get(id).ok_or(WorkError::NotFound)?;
        let (profile, space) = (search.profile, search.space);
        let desk = match self.home.desks.searches.get(&id).copied() {
            Some(desk) => desk,
            None => self.desk_ensure(profile, space)?,
        };
        self.desk_before_write(profile, desk);
        self.desk_save_search_to(id, desk, body)
    }

    fn desk_save_search_to(
        &mut self,
        id: SearchId,
        desk: WorkEnvironmentId,
        body: &DeskSearchBody,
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
                DeskCall::SearchSave {
                    environment: desk,
                    search: stored
                }
            )?,
            DeskReply::Saved
        ) {
            return Err(WorkError::Unavailable);
        }
        self.home.desks.searches.insert(id, desk);
        self.home.desks.unsaved.remove(&id);
        Ok(())
    }

    pub(super) fn desk_save_new_search(
        &mut self,
        id: SearchId,
        map: bool,
    ) -> Result<(), WorkError> {
        let search = self.home.searches.get(id).ok_or(WorkError::NotFound)?;
        let (profile, space) = (search.profile, search.space);
        if self.incognito_profile(profile) {
            return Ok(());
        }
        let body = DeskSearchBody::new(if map { PENDING_MAP_BODY } else { PLAIN_BODY }.into())?;
        let result = self.desk_store_search(id, &body);
        if matches!(
            result,
            Err(WorkError::Unavailable | WorkError::OutcomeUnknown)
        ) {
            if let Some((owner, area, desk)) = self.home.desks.active {
                if (owner, area) == (profile, space) {
                    let results = self.home.searches.get(id).and_then(|search| {
                        self.desk_historic_results(
                            id,
                            search.results?,
                            search.results_url.as_deref()?,
                        )
                    });
                    self.home.desks.unsaved.insert(
                        id,
                        PendingSearch {
                            desk,
                            body,
                            results,
                        },
                    );
                }
            }
        }
        if result == Err(WorkError::Unavailable)
            && !self.desk_search_unsaved(id)
            && self.desk_has_no_selection(profile, space)
        {
            return Ok(());
        }
        result
    }

    fn desk_historic_results(&self, id: SearchId, tab: ItemId, url: &str) -> Option<DeskPage> {
        let host = url::Url::parse(url).ok()?;
        let opened_ms = self.home.searches.get(id)?.at_ms;
        let page = DeskPage {
            id: DeskPageId::from(u128::from_be_bytes(tab.bytes())),
            search: Some(id),
            parent: None,
            row: None,
            tab: None,
            url: url.to_owned(),
            title: String::new(),
            host: clipped(
                host.host_str().unwrap_or_default(),
                MAX_DESK_PAGE_HOST_BYTES,
            ),
            opened_ms,
            closed_ms: Some(opened_ms),
        };
        page.validate().ok().map(|()| page)
    }

    fn desk_keep_pending_results(&mut self, id: SearchId, tab: ItemId, url: &url::Url) {
        let results = self.desk_historic_results(id, tab, url.as_str());
        if let Some(pending) = self.home.desks.unsaved.get_mut(&id) {
            if pending.results.is_none() {
                pending.results = results;
            }
        }
    }

    pub(super) fn desk_folded(&mut self, map: MapId, body: &DeskSearchBody) {
        let Some(search) = self.home.searches.by_map(map) else {
            return;
        };
        let (id, profile) = (search.id, search.profile);
        if let Some(pending) = self.home.desks.unsaved.get_mut(&id) {
            pending.body = body.clone();
            let desk = pending.desk;
            self.desk_before_write(profile, desk);
        } else if self.desk_search_is_durable(id) && self.desk_store_search(id, body).is_err() {
            crate::diagnostic!("desk: folded search write refused");
        }
    }

    pub(super) fn desk_search_unsaved(&self, id: SearchId) -> bool {
        self.home.desks.unsaved.contains_key(&id)
    }

    pub(super) fn desk_discard_unsaved_outside(&mut self, profile: ProfileId, space: SpaceId) {
        if self
            .home
            .desks
            .active
            .is_some_and(|(owner, area, _)| (owner, area) == (profile, space))
        {
            return;
        }
        let ids: Vec<_> = self.home.desks.unsaved.keys().copied().collect();
        for id in ids {
            self.desk_discard_search(id);
        }
    }

    fn desk_discard_search(&mut self, id: SearchId) {
        if let Some(search) = self.home.searches.forget(id) {
            let (profile, space) = (search.profile, search.space);
            self.desk_drop_search_cache(id);
            self.home_let_go(search, false);
            self.home_changed(profile, space);
        }
    }

    fn desk_before_write(&mut self, profile: ProfileId, desk: WorkEnvironmentId) {
        let Some((owner, space, active)) = self.home.desks.active else {
            return;
        };
        if (owner, active) != (profile, desk)
            || self
                .windows
                .focused()
                .is_none_or(|w| (w.profile, w.space) != (profile, space))
        {
            return;
        }
        let pending: Vec<_> = self
            .home
            .desks
            .unsaved
            .iter()
            .filter_map(|(id, pending)| (pending.desk == desk).then_some(*id))
            .collect();
        for id in pending {
            let Some((record, pending)) = self
                .home
                .searches
                .get(id)
                .zip(self.home.desks.unsaved.get(&id))
            else {
                continue;
            };
            let call = DeskCall::RetrySearch {
                environment: desk,
                space,
                search: DeskSearch {
                    id,
                    text: record.text.clone(),
                    kind: record.kind,
                    engine: record.engine,
                    asked_ms: record.at_ms,
                    body: pending.body.clone(),
                },
                results: pending.results.clone(),
            };
            match self.desk_call(profile, call) {
                Ok(DeskReply::Saved) => {
                    if let Some(tab) = record.results {
                        self.home_detach_search_tab(tab, None);
                        self.project_tab(tab);
                    }
                    self.home.desks.unsaved.remove(&id);
                    self.home.desks.searches.insert(id, desk);
                    self.home_changed(profile, space);
                }
                Err(WorkError::NotFound) => self.desk_discard_search(id),
                _ => break,
            }
        }
    }

    pub(super) fn desk_maintenance(&mut self) {
        let Some((profile, space)) = self.windows.focused().map(|w| (w.profile, w.space)) else {
            return;
        };
        if self.desk_profile(profile) {
            self.desk_sweep_claims(profile);
            if let Some((owner, area, desk)) = self.home.desks.active {
                if (owner, area) == (profile, space) {
                    self.desk_before_write(profile, desk);
                }
            }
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

    pub(super) fn desk_search_is_durable(&self, id: SearchId) -> bool {
        self.home.desks.searches.contains_key(&id)
    }

    pub(super) fn desk_search_is_selected(&self, id: SearchId) -> bool {
        self.home.desks.searches.get(&id).is_none_or(|desk| {
            self.home
                .desks
                .active
                .is_some_and(|(_, _, current)| *desk == current)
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
            self.home.desks.active = None;
        }
        for (tab, _) in self.desk_tab_records(profile) {
            self.items.set_tab_desk(tab, None);
        }
        self.home
            .desks
            .tabs
            .retain(|_, page| page.profile != profile);
        self.home
            .desks
            .awaiting_page
            .retain(|_, pending| pending.profile != profile);
    }

    pub(super) fn desk_restore_legacy_selection(&mut self, profile: ProfileId) {
        let Some(space) = self
            .windows
            .focused()
            .filter(|window| window.profile == profile)
            .map(|window| window.space)
        else {
            return;
        };
        if let Ok(WorkEnvironmentReply::Page {
            selected: Some(id), ..
        }) = self.desk_list(profile, space, None, 1)
        {
            if self.home.desks.active != Some((profile, space, id)) {
                if let Ok(record) = self.desk_contents(profile, space, id) {
                    self.desk_load(profile, *record);
                    if self.windows.focused().is_some_and(|window| {
                        window
                            .active
                            .is_some_and(|active| !self.tab_on_selected_desk(window, active))
                    }) {
                        if let Some(effects) = self.show_home() {
                            self.commit(effects);
                        }
                    }
                }
            }
            self.home_changed(profile, space);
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
            self.desk_await_page(
                tab,
                PendingPage {
                    profile,
                    space,
                    desk,
                    parent: None,
                    search: None,
                },
            );
        }
    }

    fn desk_await_page(&mut self, tab: ItemId, pending: PendingPage) {
        if self.home.desks.awaiting_page.len() < MAX_DESK_TAB_PAGES
            && self.desk_tab_eligible(tab, pending.profile, pending.space)
        {
            self.home.desks.awaiting_page.insert(tab, pending);
        }
    }

    pub(super) fn desk_link_tab(&mut self, source: ItemId, tab: ItemId) {
        let child_profile = self.profile_of_item(tab);
        let binding = (child_profile.is_some() && child_profile == self.profile_of_item(source))
            .then(|| self.desk_binding(source))
            .flatten();
        if let Some(binding) = binding {
            self.desk_await_page(
                tab,
                PendingPage {
                    profile: binding.profile,
                    space: binding.space,
                    desk: binding.desk,
                    parent: Some(binding.page.id),
                    search: binding.page.search,
                },
            );
        } else {
            self.desk_track_new_tab(tab);
        }
    }

    pub(super) fn desk_navigated(&mut self, tab: ItemId, url: &url::Url) {
        if let Some(binding) = self.desk_binding(tab) {
            self.desk_refresh_page(tab, binding, Some(url));
        } else if self.home.desks.awaiting_page.contains_key(&tab)
            && self.desk_record_page(tab, None, None, url).is_err()
        {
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
        let awaited = self.home.desks.awaiting_page.remove(&tab);
        if awaited.is_some_and(|page| (page.profile, page.space) != (profile, space)) {
            return Err(WorkError::Invalid);
        }
        if let Some(search) = search.filter(|id| self.desk_search_unsaved(*id)) {
            if row.is_none() {
                self.desk_keep_pending_results(search, tab, url);
            }
            return Err(WorkError::Unavailable);
        }
        let search_desk = search.and_then(|id| self.home.desks.searches.get(&id).copied());
        let selected = self
            .home
            .desks
            .active
            .filter(|(owner, area, _)| (*owner, *area) == (profile, space))
            .map(|(_, _, desk)| desk);
        let target = if search.is_some() {
            search_desk
        } else {
            awaited.map(|page| page.desk).or(selected)
        };
        let Some(desk) = target else {
            return if self.incognito_profile(profile)
                || search.is_some_and(|id| {
                    self.home
                        .searches
                        .get(id)
                        .is_some_and(|search| (search.profile, search.space) == (profile, space))
                }) {
                Ok(())
            } else {
                Err(WorkError::Unavailable)
            };
        };
        let page = DeskPage {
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
        self.home.desks.awaiting_page.remove(&tab);
        self.desk_revoke_tab(tab);
        self.home_detach_search_tab(tab, None);
        self.project_tab(tab);
    }

    fn desk_save_page(
        &mut self,
        tab: ItemId,
        binding: DeskTabPage,
        existing: bool,
    ) -> Result<(), WorkError> {
        if !self.desk_tab_eligible(tab, binding.profile, binding.space) {
            self.desk_revoke_tab(tab);
            return Err(WorkError::Invalid);
        }
        let (profile, space) = (binding.profile, binding.space);
        self.desk_before_write(profile, binding.desk);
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
                self.desk_revoke_tab(tab);
                return Err(WorkError::OutcomeUnknown);
            }
            Err(error) => {
                if existing && matches!(error, WorkError::Conflict | WorkError::NotFound) {
                    self.desk_revoke_tab(tab);
                }
                return Err(error);
            }
            _ => return Err(WorkError::Unavailable),
        }
        self.home.desks.awaiting_page.remove(&tab);
        let changed = self.items.set_tab_desk(tab, Some(binding.agreement()));
        self.home.desks.tabs.insert(tab, binding);
        if changed {
            self.schedule_persist();
            self.project_tab(tab);
        }
        self.home_changed(profile, space);
        Ok(())
    }

    fn desk_unlink_search(&mut self, tab: ItemId, binding: &DeskTabPage) {
        self.home_detach_search_tab(tab, Some(binding));
        self.project_tab(tab);
        self.home_changed(binding.profile, binding.space);
    }

    fn desk_revoke_tab(&mut self, tab: ItemId) {
        if self.items.set_tab_desk(tab, None) {
            self.schedule_persist();
        }
        if let Some(binding) = self.home.desks.tabs.remove(&tab) {
            self.desk_unlink_search(tab, &binding);
        }
    }

    pub(super) fn desk_tab_closed(&mut self, tab: ItemId) {
        self.home.desks.awaiting_page.remove(&tab);
        let binding = self.desk_current_binding(tab).cloned();
        self.desk_revoke_tab(tab);
        if let Some(binding) = binding {
            self.desk_before_write(binding.profile, binding.desk);
            let _ = self.desk_call(
                binding.profile,
                DeskCall::PageDetach {
                    environment: binding.desk,
                    page: binding.page.id,
                    tab,
                    closed_ms: tabs::unix_millis().unwrap_or(0),
                },
            );
        }
    }

    pub(super) fn desk_tab_moved(&mut self, tab: ItemId) -> bool {
        if self
            .home
            .desks
            .awaiting_page
            .get(&tab)
            .is_some_and(|page| !self.desk_tab_eligible(tab, page.profile, page.space))
        {
            self.home.desks.awaiting_page.remove(&tab);
        }
        let record = self
            .items
            .tab(tab)
            .and_then(|state| state.desk.as_deref().copied());
        if let Some(record) = record {
            if self.desk_tab_eligible(tab, record.profile, record.space) {
                return self.desk_current_binding(tab).is_some();
            }
            self.desk_revoke_tab(tab);
        }
        false
    }

    fn desk_open_page(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        desk: WorkEnvironmentId,
        page: DeskPageId,
    ) -> Result<DeskResponseV1, WorkError> {
        if self.home.desks.active != Some((profile, space, desk)) {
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
            if let Some(binding) = roster.pages.into_iter().find(|binding| {
                (
                    binding.profile,
                    binding.space,
                    binding.desk,
                    binding.page.id,
                ) == (profile, space, desk, page)
                    && self.desk_agrees(tab, binding)
            }) {
                self.home.desks.tabs.insert(tab, binding);
                if self.windows.focused().and_then(|window| window.active) == Some(tab) {
                    return Ok(DeskResponseV1::Selected { id: desk });
                }
                let effects = self.focus_tab(tab);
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
                self.desk_revoke_tab(tab);
            }
        }
        let url = url::Url::parse(&stored.url).map_err(|_| WorkError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") || !navigation::is_allowed(&url) {
            return Err(WorkError::Invalid);
        }
        let (tab, mut effects) = self.open_tab_with_id().ok_or(WorkError::Capacity)?;
        effects.extend(self.items.navigate(tab, url.as_str()));
        if self.commit(effects).rejected {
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
        self.desk_attach_search(tab, &binding);
        self.project_tab(tab);
        self.home_changed(profile, space);
        Ok(DeskResponseV1::Applied)
    }

    fn desk_attach_search(&mut self, tab: ItemId, binding: &DeskTabPage) {
        let page = &binding.page;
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
        &self,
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
        self.desk_before_write(profile, desk);
        Some(self.desk_put_picture(profile, desk, node, bytes))
    }

    pub(super) fn desk_page_picture(&mut self, tab: ItemId, bytes: &[u8]) -> bool {
        let Some(binding) = self.desk_binding(tab) else {
            return false;
        };
        let node = match (binding.page.search, &binding.page.row, binding.page.parent) {
            (Some(search), None, None) => DeskPictureNode::Results { search },
            _ => DeskPictureNode::Page {
                page: binding.page.id,
            },
        };
        self.desk_before_write(binding.profile, binding.desk);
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

    pub(super) fn desk_is_focused(&self, profile: ProfileId) -> bool {
        self.windows
            .focused()
            .is_some_and(|window| window.profile == profile)
            && self.desk_profile(profile)
    }

    pub(super) fn desk_live_frame_is_owned(
        &self,
        profile: ProfileId,
        work: zephium_core::work::WorkId,
    ) -> bool {
        self.desk_is_focused(profile)
            && matches!(
                self.desk_call(profile, DeskCall::OwnerOf { objective: work }),
                Ok(DeskReply::Owner(Some(_)))
            )
    }

    pub(super) fn desk_read_picture(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        name: DeskPictureName,
    ) -> Option<(DeskPictureMime, Vec<u8>)> {
        if !self.desk_is_focused(profile) {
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
        self.desk_hydrate();
        let window = self.windows.focused()?;
        let (profile, space, desk) = self.home.desks.active?;
        if (profile, space) != (window.profile, window.space) {
            return None;
        }
        let record = self.desk_contents(profile, space, desk).ok()?;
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
