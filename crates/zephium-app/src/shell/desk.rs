use std::collections::{HashMap, HashSet};
use std::time::Duration;

use zephium_core::home::{clipped, MapId, Origin, Page, PageRow, Search, SearchId, SearchKind};
use zephium_core::work::desk::{
    DeskCall, DeskContents, DeskErasure, DeskPage, DeskPictureKey, DeskPictureMime,
    DeskPictureName, DeskPictureNode, DeskReply, DeskSearch, DeskSearchBody, DeskTabPage,
    MAX_DESKS_PER_ERASURE, MAX_DESKS_PER_PROFILE, MAX_DESK_PAGE_HOST_BYTES,
    MAX_DESK_PAGE_TITLE_BYTES,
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

#[derive(Default)]
pub(super) struct Desks {
    active: Option<(ProfileId, SpaceId, WorkEnvironmentId)>,
    tabs: HashMap<ItemId, DeskTabPage>,
    awaiting_page: HashMap<ItemId, (ProfileId, SpaceId, WorkEnvironmentId, Option<ItemId>)>,
    searches: HashMap<SearchId, WorkEnvironmentId>,
    failed: HashSet<SearchId>,
}

impl Shell {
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
        self.publish_current_session();
        if !self
            .store
            .flush_until(std::time::Instant::now() + DESK_STORE_TIMEOUT)
        {
            return Err(WorkError::Unavailable);
        }
        let WorkEnvironmentReply::Applied { snapshot, .. } = self.desk_environment(
            profile,
            WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent: WorkEnvironmentIntent::Create { space, title },
            },
        )?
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
        if let WorkEnvironmentReply::Page {
            selected: Some(_), ..
        } = self.desk_list(profile, space, None, 1)?
        {
            return Err(WorkError::Unavailable);
        }
        self.desk_create(profile, space, DEFAULT_DESK_TITLE.into())
    }

    fn desk_load(&mut self, profile: ProfileId, record: DeskContents) {
        let Some(window) = self.windows.focused().map(|w| w.id) else {
            return;
        };
        if let Some((owner, space, prior)) = self.home.desks.active {
            if prior == record.id && owner == profile && space == record.space {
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
                self.home.desks.failed.remove(&search.id);
                self.home.desks.searches.remove(&search.id);
                self.home_let_go(search, false);
            }
            self.home.origins.extend(live);
        }
        self.home.desks.active = Some((profile, record.space, record.id));
        let tabs: HashMap<_, _> = record
            .pages
            .iter()
            .filter_map(|page| {
                let tab = page
                    .tab
                    .filter(|tab| self.desk_tab_in_space(*tab, profile, record.space))?;
                self.home.desks.tabs.insert(
                    tab,
                    DeskTabPage {
                        profile,
                        space: record.space,
                        desk: record.id,
                        page: page.clone(),
                    },
                );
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
            if stored.kind == SearchKind::Other {
                search.results_url = search
                    .engine
                    .search(&search.text)
                    .map(|url| url.to_string());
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
                let open = page
                    .tab
                    .filter(|tab| self.desk_tab_in_space(*tab, profile, record.space));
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

    fn desk_tab_in_space(&self, tab: ItemId, profile: ProfileId, space: SpaceId) -> bool {
        self.profile_of_item(tab) == Some(profile)
            && self.items.get(tab).is_some_and(|item| matches!(item.placement,
                Placement::Space { space: owner, .. } | Placement::Favorites { space: owner } if owner == space))
    }

    pub(super) fn desk_bootstrap(&mut self, restored_fully: bool) {
        let profiles: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| self.desk_profile(p.id))
            .map(|p| p.id)
            .collect();
        for profile in profiles {
            if restored_fully {
                self.desk_erase_batch(profile, DeskCall::ForgetMissingSpaces);
            }
            if let Ok(DeskReply::TabPages(pages)) = self.desk_call(profile, DeskCall::TabPages) {
                let tabs: HashMap<_, _> = pages
                    .iter()
                    .filter_map(|record| record.page.tab.map(|tab| (record.page.id, tab)))
                    .collect();
                for record in pages {
                    if let Some(tab) = record
                        .page
                        .tab
                        .filter(|tab| self.desk_tab_in_space(*tab, profile, record.space))
                    {
                        if let Some(search) = record.page.search {
                            self.home.origins.insert(
                                tab,
                                Origin {
                                    search,
                                    opener: record
                                        .page
                                        .parent
                                        .and_then(|parent| tabs.get(&parent).copied()),
                                },
                            );
                        }
                        self.home.desks.tabs.insert(tab, record);
                    }
                }
            }
            if restored_fully {
                let selected = self
                    .windows
                    .focused()
                    .filter(|window| window.profile == profile)
                    .map(|window| window.space);
                let keep = match selected {
                    Some(space) => match self.desk_list(profile, space, None, 1) {
                        Ok(WorkEnvironmentReply::Page {
                            selected, held: 0, ..
                        }) => Some(selected.into_iter().collect()),
                        _ => None,
                    },
                    None => Some(Vec::new()),
                };
                if let Some(keep) = keep {
                    self.desk_erase_batch(profile, DeskCall::RemoveUntouched { keep });
                }
                self.desk_import_frames(profile);
            }
        }
        self.desk_hydrate();
    }

    fn desk_import_frames(&self, profile: ProfileId) {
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
                    self.home.desks.searches.remove(&search.id);
                    self.home.desks.failed.remove(&search.id);
                    self.home_let_go(search, false);
                }
                self.home_changed(profile, space);
            }
        }
        self.home.desks.tabs.retain(|_, binding| {
            binding.profile != profile || !erasure.desks.contains(&binding.desk)
        });
        self.home
            .desks
            .awaiting_page
            .retain(|_, (owner, _, desk, _)| *owner != profile || !erasure.desks.contains(desk));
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

    pub(super) fn desk_store_search(
        &mut self,
        id: SearchId,
        body: &DeskSearchBody,
    ) -> Result<(), WorkError> {
        let search = self.home.searches.get(id).ok_or(WorkError::NotFound)?;
        let (profile, space) = (search.profile, search.space);
        let stored = DeskSearch {
            id,
            text: search.text.clone(),
            kind: search.kind,
            engine: search.engine,
            asked_ms: search.at_ms,
            body: body.clone(),
        };
        let desk = match self.home.desks.searches.get(&id) {
            Some(desk) => *desk,
            None => self.desk_ensure(profile, space)?,
        };
        match self.desk_call(
            profile,
            DeskCall::SearchSave {
                environment: desk,
                search: stored,
            },
        )? {
            DeskReply::Saved => {
                self.home.desks.searches.insert(id, desk);
                Ok(())
            }
            _ => Err(WorkError::Unavailable),
        }
    }

    pub(super) fn desk_save_new_search(
        &mut self,
        id: SearchId,
        map: bool,
    ) -> Result<(), WorkError> {
        if self
            .home
            .searches
            .get(id)
            .is_some_and(|search| self.incognito_profile(search.profile))
        {
            return Ok(());
        }
        self.desk_store_search(
            id,
            &DeskSearchBody::new(if map { PENDING_MAP_BODY } else { PLAIN_BODY }.into())?,
        )
    }

    pub(super) fn desk_folded(&mut self, map: MapId, body: &DeskSearchBody) {
        let Some(search) = self.home.searches.by_map(map) else {
            return;
        };
        if self.desk_profile(search.profile) && self.desk_store_search(search.id, body).is_err() {
            crate::diagnostic!("desk: folded search write refused");
        }
    }

    pub(super) fn desk_search_capacity(&self) -> bool {
        self.windows.focused().is_some_and(|window| {
            self.home.desks.active.is_some_and(|(profile, space, _)| {
                (profile, space) == (window.profile, window.space)
            }) && self.home.desks.searches.len() >= zephium_core::work::desk::MAX_DESK_SEARCHES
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
    ) -> bool {
        if !self.desk_profile(profile) || self.desk_ensure(profile, space).is_err() {
            return false;
        }
        self.desk_record_page(tab, None, None, None, address);
        true
    }

    pub(super) fn desk_drop_search_cache(&mut self, id: SearchId) {
        self.home.desks.searches.remove(&id);
        self.home.desks.failed.remove(&id);
    }

    pub(super) fn desk_has_tab(&self, tab: ItemId) -> bool {
        self.home.desks.tabs.contains_key(&tab)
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
        self.home
            .desks
            .tabs
            .retain(|_, page| page.profile != profile);
        self.home
            .desks
            .awaiting_page
            .retain(|_, (owner, _, _, _)| *owner != profile);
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
            self.home
                .desks
                .awaiting_page
                .insert(tab, (profile, space, desk, None));
        }
    }

    pub(super) fn desk_link_tab(&mut self, source: ItemId, tab: ItemId) {
        if let Some(binding) = self.home.desks.tabs.get(&source) {
            self.home.desks.awaiting_page.insert(
                tab,
                (binding.profile, binding.space, binding.desk, Some(source)),
            );
        } else {
            self.desk_track_new_tab(tab);
        }
    }

    pub(super) fn desk_navigated(&mut self, tab: ItemId, url: &url::Url) {
        if let Some(binding) = self.home.desks.tabs.get(&tab).cloned() {
            self.desk_refresh_page(tab, binding, Some(url));
        } else if let Some((_, _, _, parent)) = self.home.desks.awaiting_page.get(&tab).copied() {
            let origin = self.home.origins.get(&tab).copied();
            self.desk_record_page(tab, origin.map(|origin| origin.search), parent, None, url);
        }
    }

    pub(super) fn desk_titled(&mut self, tab: ItemId) {
        if let Some(binding) = self.home.desks.tabs.get(&tab).cloned() {
            self.desk_refresh_page(tab, binding, None);
        }
    }

    fn desk_refresh_page(&mut self, tab: ItemId, mut binding: DeskTabPage, url: Option<&url::Url>) {
        let Some(profile) = self.profile_of_item(tab) else {
            return;
        };
        let previous = binding.page.clone();
        if let Some(url) = url {
            binding.page.url = url.to_string();
            binding.page.host =
                clipped(url.host_str().unwrap_or_default(), MAX_DESK_PAGE_HOST_BYTES);
        }
        if let Some(state) = self.items.tab(tab) {
            binding.page.title = page_title(&state.title);
        }
        if previous != binding.page {
            self.desk_save_page(profile, tab, binding);
        }
    }

    pub(super) fn desk_record_page(
        &mut self,
        tab: ItemId,
        search: Option<SearchId>,
        opener: Option<ItemId>,
        row: Option<PageRow>,
        url: &url::Url,
    ) {
        let Some((profile, space)) = self.items.get(tab).and_then(|item| {
            let Placement::Space { space, .. } = item.placement else {
                return None;
            };
            self.spaces.get(space).map(|owner| (owner.profile, space))
        }) else {
            return;
        };
        if !self.desk_profile(profile) {
            return;
        }
        let parent = opener
            .and_then(|opener| self.home.desks.tabs.get(&opener))
            .filter(|parent| parent.space == space);
        let desk = search
            .and_then(|search| self.home.desks.searches.get(&search).copied())
            .or_else(|| parent.map(|record| record.desk))
            .or_else(|| {
                self.home
                    .desks
                    .awaiting_page
                    .get(&tab)
                    .filter(|(owner, area, _, _)| (*owner, *area) == (profile, space))
                    .map(|(_, _, desk, _)| *desk)
            })
            .or_else(|| {
                self.home
                    .desks
                    .active
                    .filter(|(owner, current, _)| (*owner, *current) == (profile, space))
                    .map(|(_, _, desk)| desk)
            });
        let Some(desk) = desk else { return };
        let original = self.home.desks.tabs.get(&tab).map(|record| &record.page);
        let page = DeskPage {
            id: original.map_or_else(
                || DeskPageId::from(u128::from_be_bytes(tab.bytes())),
                |page| page.id,
            ),
            search: search
                .filter(|search| self.home.desks.searches.get(search) == Some(&desk))
                .or_else(|| parent.and_then(|parent| parent.page.search)),
            parent: parent
                .filter(|parent| parent.desk == desk)
                .map(|parent| parent.page.id),
            row,
            tab: Some(tab),
            url: url.to_string(),
            title: self
                .items
                .tab(tab)
                .map_or_else(String::new, |tab| page_title(&tab.title)),
            host: clipped(url.host_str().unwrap_or_default(), MAX_DESK_PAGE_HOST_BYTES),
            opened_ms: original
                .map_or_else(|| tabs::unix_millis().unwrap_or(0), |page| page.opened_ms),
            closed_ms: None,
        };
        if original != Some(&page) {
            self.desk_save_page(
                profile,
                tab,
                DeskTabPage {
                    profile,
                    desk,
                    space,
                    page,
                },
            );
        }
    }

    fn desk_save_page(&mut self, profile: ProfileId, tab: ItemId, binding: DeskTabPage) {
        if matches!(
            self.desk_call(
                profile,
                DeskCall::PageSave {
                    environment: binding.desk,
                    page: binding.page.clone(),
                }
            ),
            Ok(DeskReply::Saved)
        ) {
            self.home.desks.awaiting_page.remove(&tab);
            self.home_changed(profile, binding.space);
            self.home.desks.tabs.insert(tab, binding);
        } else {
            crate::diagnostic!("desk: page write refused");
        }
    }

    pub(super) fn desk_tab_closed(&mut self, tab: ItemId) {
        self.home.desks.awaiting_page.remove(&tab);
        if let Some(binding) = self.home.desks.tabs.get(&tab).cloned() {
            if let Some(profile) = self.spaces.get(binding.space).map(|space| space.profile) {
                self.desk_titled(tab);
                if self
                    .desk_call(
                        profile,
                        DeskCall::PageClose {
                            environment: binding.desk,
                            page: binding.page.id,
                            closed_ms: tabs::unix_millis().unwrap_or(0).max(binding.page.opened_ms),
                        },
                    )
                    .is_err()
                {
                    crate::diagnostic!("desk: page close write refused");
                }
                self.home_changed(profile, binding.space);
            }
            self.home.desks.tabs.remove(&tab);
        }
    }

    pub(super) fn desk_tab_moved(&mut self, tab: ItemId) {
        if self
            .home
            .desks
            .awaiting_page
            .get(&tab)
            .is_some_and(|(profile, space, _, _)| !self.desk_tab_in_space(tab, *profile, *space))
        {
            self.home.desks.awaiting_page.remove(&tab);
        }
        let Some(mut binding) = self.home.desks.tabs.get(&tab).cloned() else {
            return;
        };
        let Some(profile) = self.spaces.get(binding.space).map(|space| space.profile) else {
            return;
        };
        if !self.desk_tab_in_space(tab, profile, binding.space) {
            binding.page.tab = None;
            if matches!(
                self.desk_call(
                    profile,
                    DeskCall::PageSave {
                        environment: binding.desk,
                        page: binding.page,
                    }
                ),
                Ok(DeskReply::Saved)
            ) {
                self.home.desks.tabs.remove(&tab);
                self.home.origins.remove(&tab);
                self.home_changed(profile, binding.space);
            }
        }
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
        if let Some(tab) = stored
            .tab
            .filter(|tab| self.desk_tab_in_space(*tab, profile, space))
        {
            let effects = self.focus_tab(tab);
            return if self.commit(effects).rejected {
                Err(WorkError::Unavailable)
            } else {
                Ok(DeskResponseV1::Applied)
            };
        }
        let url = url::Url::parse(&stored.url).map_err(|_| WorkError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") || !navigation::is_allowed(&url) {
            return Err(WorkError::Invalid);
        }
        let (tab, effects) = self.open_tab_with_id().ok_or(WorkError::Capacity)?;
        stored.closed_ms = None;
        stored.tab = Some(tab);
        let search = stored.search;
        self.desk_save_page(
            profile,
            tab,
            DeskTabPage {
                profile,
                desk,
                space,
                page: stored,
            },
        );
        if !self.home.desks.tabs.contains_key(&tab) {
            self.close_in_any_space(tab);
            return Err(WorkError::Unavailable);
        }
        if let Some(search) = search {
            self.home.origins.insert(
                tab,
                Origin {
                    search,
                    opener: None,
                },
            );
        }
        let mut effects = effects;
        effects.extend(self.items.navigate(tab, url.as_str()));
        if self.commit(effects).rejected {
            return Err(WorkError::Unavailable);
        }
        Ok(DeskResponseV1::Applied)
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
        &self,
        id: SearchId,
        node: DeskPictureNode,
        bytes: Vec<u8>,
    ) -> Option<bool> {
        let desk = *self.home.desks.searches.get(&id)?;
        let search = self.home.searches.get(id)?;
        Some(self.desk_put_picture(search.profile, desk, node, bytes))
    }

    pub(super) fn desk_page_picture(&self, tab: ItemId, bytes: &[u8]) -> bool {
        let Some(binding) = self.home.desks.tabs.get(&tab) else {
            return false;
        };
        let Some(profile) = self.spaces.get(binding.space).map(|space| space.profile) else {
            return false;
        };
        let node = match (binding.page.search, &binding.page.row, binding.page.parent) {
            (Some(search), None, None) => DeskPictureNode::Results { search },
            _ => DeskPictureNode::Page {
                page: binding.page.id,
            },
        };
        let written = self.desk_put_picture(profile, binding.desk, node, bytes.to_vec());
        if written {
            self.home_changed(profile, binding.space);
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
                page.tab = page
                    .tab
                    .filter(|tab| self.desk_tab_in_space(*tab, profile, space));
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
