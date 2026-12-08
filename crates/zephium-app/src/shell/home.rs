//! Home: the space's untouched new tab while Home is on, the searches asked
//! from its field and the tabs opened from them. A search that reads as a map
//! stays on Home and its host reads the engine's results through a background
//! tab here; any other search loads its results page as before.

use super::*;
use crate::home::ResultsState;

use crate::home::{
    HomeCommand, HomeMaps, HomeMark, HomeMarks, HomePage, HomeRecords, MapKind, MapServices,
    MapStart, MarkRequests, PictureKey, PictureRef, Reply, ResultsDocument, ResultsRefusal,
    ResultsReply, SpreadPage,
};
use zephium_core::home::{
    clipped, HomeMode, HomeNode, MapId, Origin, Page, PageRow, Search, SearchId, SearchKind,
    HOME_PLACE_SLOTS, MAX_HOME_ALSO, MAX_PAGE_HOST_BYTES, MAX_PAGE_TITLE_BYTES,
    MAX_SEARCH_TEXT_BYTES,
};
use zephium_core::search::SearchEngine;
use zephium_core::work::{desk::TabDesk, WorkError};
use zephium_ipc::{DeskSaveRefusal, IconSurface};

use super::home_pictures::HomePictures;
use zephium_core::ports::engine::{DocumentReadId, DocumentReadRefusal, DocumentSnapshot};

use super::tabs::unix_millis;

/// Results reads waiting at once; a further one is refused.
pub(super) const MAX_PENDING_READS: usize = 8;
/// Longest row id of a map page kept with the tab opened from it.
const MAX_ENTRY_BYTES: usize = 64;
/// Nodes of one search that wear an icon: its places and listed results.
pub(super) const MAX_MARKED_NODES: usize = HOME_PLACE_SLOTS as usize
    + MAX_HOME_ALSO as usize
    + zephium_core::home::MAX_HOME_DESTINATIONS as usize;
/// An icon's origin: `https://` and a host, never a port or a path.
pub(super) const MAX_MARK_ORIGIN_BYTES: usize = "https://".len() + MAX_PAGE_HOST_BYTES;

#[derive(Default)]
pub(super) struct HomeState {
    pub(super) maps: Option<Arc<dyn HomeMaps>>,
    pub(super) services: Option<Arc<MapServices>>,
    pub(super) searches: zephium_core::home::Searches,
    pub(super) origins: std::collections::HashMap<ItemId, Origin>,
    pub(super) desks: super::desk::Desks,
    pub(super) reads: std::collections::HashMap<MapId, PendingRead>,
    /// The origin whose icon each place and result of a search wears.
    marks: std::collections::HashMap<SearchId, std::collections::BTreeMap<HomeNode, String>>,
    pub(super) pictures: HomePictures,
    /// Spaces left while their Home was in front.
    front: std::collections::HashSet<SpaceId>,
    pub(super) opening_map_page: Option<(ItemId, bool)>,
    next: u64,
}

pub(super) struct PendingRead {
    search: SearchId,
    from_map: bool,
    continuation: Option<url::Url>,
    tab: ItemId,
    /// Set once the document is asked for; until then the page loads.
    read: Option<DocumentReadId>,
    ready: Option<Reply<()>>,
    done: ResultsReply,
}

impl HomeState {
    pub(super) fn next(&mut self) -> u64 {
        self.next = self.next.wrapping_add(1).max(1);
        self.next
    }
}

/// What a run from Home's field asked for.
pub(super) enum HomeAsk<'a> {
    Search(&'a str, Option<&'a str>),
    Address,
}

impl Shell {
    pub(super) fn home_on(&self) -> bool {
        self.home.maps.is_some() && self.tab_preferences.home_mode == HomeMode::Home
    }

    fn classic_map_field(&self) -> bool {
        self.home.services.is_some() && self.tab_preferences.home_mode == HomeMode::Classic
    }

    /// The space's Home: an untouched new tab of its open tabs while Home is
    /// on and a new tab shows the built-in page.
    pub(super) fn is_home_tab(&self, id: ItemId) -> bool {
        (self.home_on() || self.classic_map_field())
            && self.is_untouched_new_tab(id)
            && self.items.get(id).is_some_and(|item| {
                matches!(
                    item.placement,
                    Placement::Space {
                        section: SpaceSection::Today,
                        ..
                    }
                ) && self
                    .profile_of_item(id)
                    .is_some_and(|profile| self.new_tab_is_home(profile))
            })
    }

    pub(super) fn new_tab_is_home(&self, profile: ProfileId) -> bool {
        self.incognito_profile(profile) || self.tab_preferences.new_page.is_none()
    }

    /// The Home already open in the focused space, to show instead of a
    /// second one.
    pub(super) fn open_home_tab(&self) -> Option<ItemId> {
        let window = self.windows.focused()?;
        if !self.home_on() || !self.new_tab_is_home(window.profile) {
            return None;
        }
        self.visible_tab_order(window)
            .into_iter()
            .find(|id| self.is_home_tab(*id))
    }

    /// Closing Home does nothing while the space has another tab to show.
    pub(super) fn home_stays(&self, id: ItemId) -> bool {
        self.windows.focused().is_some_and(|window| {
            self.home_on()
                && self.is_home_tab(id)
                && self.successor_pool(window).iter().any(|other| *other != id)
        })
    }

    pub(super) fn home_tab_search(&self, id: ItemId) -> Option<zephium_ipc::TabSearchView> {
        let origin = self.home.origins.get(&id)?;
        let search = self.home.searches.get(origin.search)?;
        if !self.home_owns_tab(search, id) {
            return None;
        }
        Some(zephium_ipc::TabSearchView {
            id: search.id.to_string(),
            text: search.text.clone(),
            // A results tab that went on to a site is that site's page, not the results.
            results: search.results == Some(id)
                && self
                    .items
                    .tab(id)
                    .and_then(|tab| tab.url.as_ref())
                    .is_none_or(|url| self.home_shows_results(search.id, url)),
            engine: Some(search.engine),
        })
    }

    pub(super) fn desk_sidebar_order(
        &self,
        window: &zephium_core::windows::Window,
        mut ordered: Vec<ItemId>,
    ) -> Vec<ItemId> {
        if let Some(home) = ordered.iter().position(|id| self.is_home_tab(*id)) {
            ordered[..=home].rotate_right(1);
        }
        let split = window.splits.as_ref().map(Pane::tabs).filter(|members| {
            if !(2..=MAX_VISIBLE_PANES).contains(&members.len()) {
                return false;
            }
            let placement = members
                .first()
                .and_then(|member| self.items.get(*member))
                .map(|item| item.placement);
            members.iter().all(|id| {
                ordered.contains(id)
                    && self
                        .items
                        .get(*id)
                        .is_some_and(|item| Some(item.placement) == placement)
            })
        });
        let mut groups = Vec::with_capacity(ordered.len());
        let mut searches = std::collections::HashMap::new();
        let mut split_added = false;
        for id in ordered {
            if let Some(members) = split.as_ref().filter(|members| members.contains(&id)) {
                if !split_added {
                    groups.push(members.clone());
                    split_added = true;
                }
                continue;
            }
            let search = self
                .home_origin(id)
                .filter(|_| self.is_today_root(id))
                .and_then(|origin| self.home.searches.get(origin.search))
                .filter(|search| self.home_owns_tab(search, id));
            if let Some(search) = search {
                let at = *searches.entry(search.id).or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
                groups[at].push(id);
            } else {
                groups.push(vec![id]);
            }
        }
        groups.into_iter().flatten().collect()
    }

    fn home_owns_tab(&self, search: &Search, tab: ItemId) -> bool {
        if self.desk_search_unsaved(search.id) {
            return false;
        }
        if let Some(desk) = self.home_desk_for_search(search.id) {
            if !self.desk_current_binding(tab).is_some_and(|binding| {
                (binding.profile, binding.space, binding.desk)
                    == (search.profile, search.space, desk)
            }) {
                return false;
            }
        }
        self.item_in_scope(tab, search.profile, search.space)
            && self
                .items
                .tab(tab)
                .is_some_and(|state| state.content == zephium_core::item::TabContent::Web)
            && self
                .home
                .origins
                .get(&tab)
                .is_some_and(|origin| origin.search == search.id)
    }

    pub(super) fn home_reading_tabs(&self) -> impl Iterator<Item = ItemId> + '_ {
        self.home.reads.values().map(|read| read.tab)
    }

    pub(super) fn home_command(&mut self, command: HomeCommand) {
        match command {
            HomeCommand::Attach(attachment) => {
                self.home.services = attachment.services.filter(|s| {
                    s.store
                        .upgrade()
                        .is_some_and(|cache| Arc::ptr_eq(&self.store, &(cache as SharedStore)))
                });
                self.tab_previews.store =
                    self.home.services.as_ref().and_then(|s| s.store.upgrade());
                self.home.maps = Some(attachment.maps);
                self.home_keep_one_per_space();
                self.desk_hydrate();
                self.project_items();
            }
            HomeCommand::Records { done } => {
                let desk = self.desk_projection();
                let records = self.home_records().map(|mut records| {
                    records.desk = desk;
                    records
                });
                self.publish_icons();
                done.finish(records);
            }
            HomeCommand::Desk { intent, done } => self.desk_submit(*intent, done),
            HomeCommand::DeskNotes {
                window,
                profile,
                space,
                desk,
                pending,
                titles,
                done,
            } => {
                done.finish(self.desk_finish_notes(
                    (window, profile, space, desk),
                    pending,
                    titles,
                ));
            }
            HomeCommand::FrameReady {
                request,
                bytes,
                scroll,
                veiled,
            } => self.tab_preview_with_scroll(request, bytes, scroll, veiled),
            HomeCommand::MomentContact {
                profile,
                moment,
                contact,
            } => self.record_moment_contact(profile, moment, contact),
            HomeCommand::DeskCanvasChanged { profile, space } => self.home_changed(profile, space),
            HomeCommand::DeskAgentScope { intent, done } => {
                done.finish(self.desk_agent_check(&intent));
            }
            HomeCommand::DeskAgent {
                scope,
                intent,
                active,
                may_start,
                done,
            } => {
                done.finish(self.desk_agent(scope, *intent, &active, may_start));
            }
            HomeCommand::DeskPictureScope {
                profile,
                desk,
                done,
            } => {
                done.finish(self.desk_in_front(profile, desk));
            }
            HomeCommand::DeskPicture {
                profile,
                desk,
                name,
                done,
            } => {
                done.finish(self.desk_read_picture(profile, desk, name));
            }
            HomeCommand::DeliverFrame {
                profile,
                work,
                bytes,
                done,
            } => {
                done.finish(
                    self.desk_live_frame_is_owned(profile, work)
                        .then_some(bytes),
                );
            }
            HomeCommand::Folded {
                map,
                body,
                first_layer,
            } => {
                self.desk_folded(map, &body);
                if first_layer {
                    if let Some(search) = self.home.searches.by_map(map) {
                        self.home_changed(search.profile, search.space);
                    }
                }
            }
            HomeCommand::Marks { map, icons, done } => done.finish(self.home_marks(map, icons)),
            HomeCommand::Icon {
                map,
                origin,
                rgba,
                from_results_page,
            } => self.home_icon(map, &origin, &rgba, from_results_page),
            HomeCommand::Picture { map, node, bytes } => self.home_place_picture(map, node, bytes),
            HomeCommand::ReadPicture { key, done } => done.finish(self.home_read_picture(key)),
            HomeCommand::ReadDeskResults {
                reread,
                search,
                owner,
                map,
                url,
                ready,
                done,
            } => {
                if self.home.reads.contains_key(&map)
                    || self.home.searches.by_map(map).is_some()
                    || self.incognito_profile(owner.profile)
                    || self
                        .windows
                        .focused()
                        .is_none_or(|w| w.profile != owner.profile)
                    || self
                        .home
                        .searches
                        .get(search)
                        .is_none_or(|s| s.profile != owner.profile || s.space != owner.space)
                {
                    return done.finish(Err(ResultsRefusal::Unknown));
                }
                if reread {
                    ready.finish(());
                    self.home_read_again(search, map, done)
                } else {
                    self.home_read_results(search, map, url, ready, done)
                }
            }
            HomeCommand::ReadResults {
                map,
                url,
                ready,
                done,
            } => {
                let Some(id) = self.home.searches.by_map(map).map(|s| s.id) else {
                    return done.finish(Err(ResultsRefusal::Unknown));
                };
                self.home_read_results(id, map, url, ready, done);
            }
            HomeCommand::ReadPage { map, page, done } => self.home_read_page(map, page, done),
            HomeCommand::ReadOpenedResults { map, done } => {
                let Some(search) = self.home.searches.by_map(map).filter(|search| {
                    search.results.is_some_and(|tab| {
                        self.home_owns_tab(search, tab) && self.home_in_front(tab)
                    })
                }) else {
                    return done.finish(Err(ResultsRefusal::Unavailable));
                };
                self.home_read_again(search.id, map, done);
            }
            HomeCommand::ReadAgain { map, done } => {
                let Some(id) = self.home.searches.by_map(map).map(|s| s.id) else {
                    return done.finish(Err(ResultsRefusal::Unknown));
                };
                self.home_read_again(id, map, done)
            }
            HomeCommand::ResultsFinished { map } => {
                if let Some(record) = self.home.searches.by_map(map) {
                    if let Some(tab) = record
                        .results
                        .filter(|tab| self.home_owns_tab(record, *tab))
                    {
                        if self
                            .home
                            .maps
                            .as_ref()
                            .is_some_and(|maps| maps.results_state(map) == ResultsState::Finished)
                            && self
                                .items
                                .tab(tab)
                                .and_then(|t| t.url.as_ref())
                                .is_some_and(|url| self.home_shows_results(record.id, url))
                        {
                            self.home_capture_results(map, tab);
                        }
                        self.home_release_results(tab);
                    }
                }
            }
            HomeCommand::ReadAbandoned { map } => {
                if let Some(read) = self.home.reads.remove(&map) {
                    self.home_release_results(read.tab);
                }
            }
            intent => {
                let _ = self.home_intent(intent);
            }
        }
    }

    pub(super) fn home_intent(&mut self, command: HomeCommand) -> OperationDisposition {
        if !self.home_on() && !self.classic_map_field() {
            return operation_result(OperationOutcome::Rejected, OperationReason::HomeUnavailable);
        }
        if let HomeCommand::SpreadPage { tab } = command {
            return self.home_spread(tab);
        }
        let search = match &command {
            HomeCommand::OpenPage { search, .. }
            | HomeCommand::RetryResults { search }
            | HomeCommand::OpenResults { search }
            | HomeCommand::FocusSearch { search }
            | HomeCommand::ForgetSearch { search } => *search,
            _ => {
                return operation_result(
                    OperationOutcome::Rejected,
                    OperationReason::UnsupportedCommand,
                );
            }
        };
        if !self.home_search_in_focus(search) {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HomeSearchUnknown,
            );
        }
        match command {
            HomeCommand::OpenPage {
                background,
                search,
                slot,
                entry,
                url,
            } => self.home_open_page(search, slot, entry, url, background),
            HomeCommand::OpenResults { search } => self.home_open_results(search),
            HomeCommand::RetryResults { search } => {
                if self.home_retry_results(search, false) {
                    operation_result(OperationOutcome::Applied, OperationReason::HomeMapStarted)
                } else {
                    operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::HomeTargetUnavailable,
                    )
                }
            }
            HomeCommand::FocusSearch { search } => self.home_focus_search(search),
            HomeCommand::ForgetSearch { search } => {
                if self.desk_search_is_durable(search) {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::UnsupportedCommand,
                    );
                }
                self.home_forget(search);
                operation_result(OperationOutcome::Applied, OperationReason::MutationApplied)
            }
            _ => operation_result(
                OperationOutcome::Rejected,
                OperationReason::UnsupportedCommand,
            ),
        }
    }

    fn home_search_in_focus(&self, id: SearchId) -> bool {
        self.windows.focused().is_some_and(|window| {
            self.home.searches.get(id).is_some_and(|search| {
                search.profile == window.profile
                    && search.space == window.space
                    && self.desk_search_is_selected(id)
            })
        })
    }

    pub(super) fn home_changed(&self, profile: ProfileId, space: SpaceId) {
        (self.emit)(Projection::HomeChanged {
            profile: profile.to_string(),
            space: space.to_string(),
        });
    }

    fn home_show(&self, search: SearchId, row: Option<PageRow>) {
        let (slot, entry) = row.map_or((None, None), |row| (Some(row.slot), Some(row.entry)));
        (self.emit)(Projection::HomeShow {
            search: search.to_string(),
            slot,
            entry,
        });
    }

    pub(super) fn home_records(&self) -> Option<HomeRecords> {
        let window = self.windows.focused()?;
        if !self.home_on() && !self.classic_map_field() {
            return None;
        }
        let searches: Vec<Search> = self
            .home
            .searches
            .in_scope(window.profile, window.space)
            .filter(|s| self.desk_search_is_selected(s.id))
            .rev()
            .map(|search| {
                let mut projected = search.clone();
                projected.results = search
                    .results
                    .filter(|tab| self.home_owns_tab(search, *tab));
                projected
            })
            .collect();
        let unsaved = searches
            .iter()
            .filter(|search| {
                self.home_on()
                    && !self.incognito_profile(search.profile)
                    && !self.desk_search_is_durable(search.id)
            })
            .map(|search| search.id)
            .collect();
        let pages = searches
            .iter()
            .map(|search| {
                search
                    .pages
                    .iter()
                    .map(|page| self.home_page(search, page))
                    .collect()
            })
            .collect();
        let marks = searches
            .iter()
            .map(|search| self.home_search_marks(search))
            .collect();
        Some(HomeRecords {
            profile: window.profile,
            space: window.space,
            searches,
            pages,
            marks,
            unsaved,
            desk: None,
        })
    }

    fn home_search_marks(&self, search: &Search) -> HomeMarks {
        let held = self.home.marks.get(&search.id);
        let mark = |node: HomeNode| HomeMark {
            icon: held
                .and_then(|marks| marks.get(&node))
                .and_then(|origin| self.icon_ref_for(IconSurface::Chrome, search.profile, origin)),
            picture: self.home_picture(search.id, node),
        };
        let also = held
            .and_then(|marks| {
                marks.keys().rev().find_map(|node| match node {
                    HomeNode::Also(index) => Some(*index),
                    _ => None,
                })
            })
            .map_or(0, |last| last + 1);
        HomeMarks {
            results: self.home_picture(search.id, HomeNode::Results),
            places: (0..HOME_PLACE_SLOTS)
                .map(|slot| mark(HomeNode::Place(slot)))
                .collect(),
            also: (0..also).map(|index| mark(HomeNode::Also(index))).collect(),
        }
    }

    fn home_picture(&self, search: SearchId, node: HomeNode) -> Option<PictureRef> {
        let revision = self.home.pictures.revision(search, node)?;
        Some(PictureRef { node, revision })
    }

    /// Binds each node of the map's search to the origin of its icon and
    /// reports cached icons and origins that may be fetched. A private profile
    /// only uses icons already held in that profile.
    fn home_marks(&mut self, map: MapId, icons: Vec<(HomeNode, String)>) -> MarkRequests {
        let Some((search, profile)) = self
            .home
            .searches
            .by_map(map)
            .map(|search| (search.id, search.profile))
        else {
            return MarkRequests::default();
        };
        if icons.len() > MAX_MARKED_NODES
            || icons
                .iter()
                .enumerate()
                .any(|(i, (node, _))| icons[..i].iter().any(|(prior, _)| prior == node))
        {
            return MarkRequests::default();
        }
        let private = self.incognito_profile(profile);
        let mut requests = MarkRequests::default();
        for (node, origin) in icons {
            let node_ok = match node {
                HomeNode::Place(slot) => slot < HOME_PLACE_SLOTS,
                HomeNode::Also(index) => index < MAX_HOME_ALSO,
                HomeNode::Destination(i) => i < zephium_core::home::MAX_HOME_DESTINATIONS,
                _ => false,
            };
            if !node_ok || !mark_origin(&origin) {
                continue;
            }
            if let Some(icon) = self.favicons.icon_values.get(&(profile, origin.clone())) {
                if !requests.held.contains(&origin) {
                    if let Some(services) = &self.home.services {
                        if let Some(rgba) = zephium_core::icon::decode_rgba32(&icon.encoded) {
                            (services.held_icon)(map, &origin, &rgba);
                        }
                    }
                    requests.held.push(origin.clone());
                }
            } else if !private && !requests.wanted.contains(&origin) {
                requests.wanted.push(origin.clone());
            }
            self.home
                .marks
                .entry(search)
                .or_default()
                .insert(node, origin);
        }
        requests
    }

    /// An icon fetched for an origin a node of the map's search wears.
    fn home_icon(&mut self, map: MapId, origin: &str, rgba: &[u8], from_results_page: bool) {
        let Some(search) = self.home.searches.by_map(map) else {
            return;
        };
        let (id, profile, space) = (search.id, search.profile, search.space);
        if self.incognito_profile(profile) && !from_results_page {
            return;
        }
        let wanted = self
            .home
            .marks
            .get(&id)
            .is_some_and(|marks| marks.values().any(|held| held == origin));
        if wanted && from_results_page {
            if let Some(contact) = search
                .engine
                .configured_search(&search.text, &self.search.custom_url)
                .and_then(|url| {
                    zephium_core::work::threads::MomentContact::from_url(
                        &url,
                        zephium_core::work::threads::ContactKind::EngineIcon,
                    )
                })
            {
                self.desk_contact(id, contact);
            }
        }
        if wanted && self.admit_origin_icon(profile, origin, rgba) {
            self.publish_icons();
            self.home_changed(profile, space);
        }
    }

    /// The picture a place of the map names for itself.
    fn home_place_picture(&mut self, map: MapId, node: HomeNode, bytes: Vec<u8>) {
        let (slot, entry, card) = match node {
            HomeNode::Place(i) | HomeNode::PlaceCard(i) if i < HOME_PLACE_SLOTS => {
                (i, "site".to_owned(), matches!(node, HomeNode::PlaceCard(_)))
            }
            HomeNode::Destination(i) | HomeNode::DestinationCard(i)
                if i < zephium_core::home::MAX_HOME_DESTINATIONS =>
            {
                (
                    0,
                    format!("destination-{i}"),
                    matches!(node, HomeNode::DestinationCard(_)),
                )
            }
            _ => return,
        };
        let limit = match node {
            HomeNode::Place(_) => zephium_core::home::MAX_HOME_PICTURE_BYTES,
            _ if card => 72 * 1024,
            _ => 28 * 1024,
        };
        if bytes.is_empty() || bytes.len() > limit {
            return;
        }
        let Some(search) = self.home.searches.by_map(map) else {
            return;
        };
        let (id, profile, space) = (search.id, search.profile, search.space);
        if self.incognito_profile(profile) {
            return;
        }
        let kept = if !card && self.desk_search_is_durable(id) {
            self.desk_search_picture(
                id,
                zephium_core::work::desk::DeskPictureNode::Row {
                    search: id,
                    slot,
                    entry,
                },
                bytes,
            )
            .unwrap_or(false)
        } else {
            self.home.pictures.keep(profile, id, node, bytes).is_some()
        };
        if kept {
            self.home_changed(profile, space);
        }
    }

    /// A tab was captured: a search's results tab or a page opened from it
    /// keeps the picture, past the tab's close, for as long as the search.
    #[cfg(test)]
    pub(super) fn home_preview_taken(&mut self, tab: ItemId, bytes: &[u8]) {
        self.home_frame_taken(tab, bytes, None);
    }

    pub(super) fn home_frame_taken(&mut self, tab: ItemId, bytes: &[u8], scroll: Option<i32>) {
        self.desk_page_picture_at(tab, bytes, scroll);
        let nodes: Vec<_> = self
            .home
            .origins
            .get(&tab)
            .and_then(|origin| self.home.searches.get(origin.search))
            .filter(|search| self.home_owns_tab(search, tab))
            .into_iter()
            .filter_map(|search| {
                let node = if search.results == Some(tab) {
                    if !self
                        .items
                        .tab(tab)?
                        .url
                        .as_ref()
                        .is_some_and(|url| self.home_shows_results(search.id, url))
                    {
                        return None;
                    }
                    HomeNode::Results
                } else if search.page(tab).is_some_and(|page| page.open) {
                    HomeNode::Page(tab)
                } else {
                    return None;
                };
                Some((search.id, search.profile, search.space, node))
            })
            .collect();
        for (search, profile, space, node) in nodes {
            if self.desk_search_is_durable(search) {
                continue;
            }
            if self
                .home
                .pictures
                .keep(profile, search, node, bytes.to_vec())
                .is_some()
            {
                self.home_changed(profile, space);
            }
        }
    }

    fn home_read_picture(&self, key: PictureKey) -> Option<Vec<u8>> {
        let window = self.windows.focused()?;
        if window.profile != key.profile || !self.home_search_in_focus(key.search) {
            return None;
        }
        self.home
            .pictures
            .read(key.profile, key.search, key.node, key.revision)
    }

    pub(super) fn home_release_results(&mut self, tab: ItemId) {
        let Some(search) = self
            .home
            .origins
            .get(&tab)
            .and_then(|o| self.home.searches.get(o.search))
        else {
            return;
        };
        if search.results == Some(tab)
            && self.home_owns_tab(search, tab)
            && !self.home_results_seen(search)
            && (self.self_queue.is_none() || !self.tab_previews.capturing(tab))
            && !self.home.reads.values().any(|r| r.tab == tab)
            && search
                .map
                .zip(self.home.maps.as_ref())
                .is_some_and(|(map, maps)| {
                    matches!(
                        maps.results_state(map),
                        ResultsState::Finished | ResultsState::Failed | ResultsState::NeedsPerson
                    )
                })
        {
            self.home_close_quietly(tab);
        }
    }

    fn home_retry_results(&mut self, search: SearchId, after_load: bool) -> bool {
        let Some(maps) = self.home.maps.clone() else {
            return false;
        };
        let Some(record) = self
            .home
            .searches
            .get(search)
            .filter(|record| record.kind != SearchKind::Spread)
        else {
            return false;
        };
        let Some(old) = record.map.filter(|map| match maps.results_state(*map) {
            ResultsState::NeedsPerson => true,
            ResultsState::Failed => !after_load || self.home_results_seen(record),
            _ => false,
        }) else {
            return false;
        };
        if !self.home_search_in_focus(search) {
            return false;
        }
        if maps.results_state(old) == ResultsState::NeedsPerson
            && record
                .results
                .filter(|tab| self.home_owns_tab(record, *tab))
                .and_then(|tab| self.items.tab(tab)?.url.as_ref())
                .is_some_and(|url| !self.home_shows_results(search, url))
        {
            return false;
        }
        let Some(window) = self
            .windows
            .focused()
            .filter(|w| w.profile == record.profile && w.space == record.space)
        else {
            return false;
        };
        let (profile, space, engine, query) = (
            record.profile,
            record.space,
            record.engine,
            record.text.clone(),
        );
        let map = MapId(self.home.next());
        let start = MapStart {
            map,
            search,
            window: window.id,
            profile,
            private: self.incognito_profile(profile),
            engine,
            query,
            custom_template: self.search.custom_url.clone(),
            page: None,
        };
        if maps.start(start).is_err() {
            return false;
        }
        if let Some(record) = self.home.searches.get_mut(search) {
            record.map = Some(map);
        }
        maps.forget(old);
        self.home_changed(profile, space);
        true
    }

    /// The results were read: their tab is captured as the search's picture.
    fn home_capture_results(&mut self, map: MapId, tab: ItemId) {
        let Some(space) = self.home.searches.by_map(map).map(|search| search.space) else {
            return;
        };
        let Some(window) = self
            .windows
            .iter()
            .find(|window| window.space == space)
            .map(|window| window.id)
        else {
            return;
        };
        if self.home_in_front(tab) {
            self.queue_tab_preview(window, tab, false);
        } else {
            self.queue_background_tab_preview(window, tab);
        }
        self.capture_tab_preview();
    }

    fn home_page(&self, search: &Search, page: &Page) -> HomePage {
        let tab = self
            .items
            .tab(page.tab)
            .filter(|_| page.open && self.home_owns_tab(search, page.tab));
        let (title, host) = tab.map_or_else(
            || (page.title.clone(), page.host.clone()),
            |tab| {
                (
                    clipped(&tab.title, MAX_PAGE_TITLE_BYTES),
                    tab.url.as_ref().and_then(|url| url.host_str()).map_or_else(
                        || page.host.clone(),
                        |host| clipped(host, MAX_PAGE_HOST_BYTES),
                    ),
                )
            },
        );
        HomePage {
            tab: tab.is_some().then_some(page.tab),
            row: page.row.clone(),
            open: tab.is_some(),
            title,
            host,
            picture: self.home_picture(search.id, HomeNode::Page(page.tab)),
        }
    }

    /// A run from Home's field that may stay on Home as a map. `None` lets
    /// the run load its page as before; `home_ran` then records it.
    pub(super) fn home_try_map(
        &mut self,
        context: &zephium_ipc::SearchContext,
        query: &str,
        url: &str,
    ) -> Option<OperationDisposition> {
        let maps = self
            .home
            .maps
            .clone()
            .filter(|_| self.home_on() || self.classic_map_field())?;
        // A search opens its results page like any browser; the map is drawn only where it is turned on.
        if context.plain() || self.store.app_setting("search.map").as_deref() != Some("on") {
            return None;
        }
        if self.home_on() {
            self.desk_hydrate();
        }
        let window = self.windows.focused()?;
        let (window_id, profile, space) = (window.id, window.profile, window.space);
        let engine = self.search.engine;
        let query = query.trim();
        if query.is_empty()
            || query.len() > MAX_SEARCH_TEXT_BYTES
            || engine
                .configured_search(query, &self.search.custom_url)
                .is_none_or(|plain| plain.as_str() != url)
        {
            return None;
        }
        if let Some(same) = self
            .home
            .searches
            .same(profile, space, self.search.engine, query)
            .filter(|id| {
                self.home
                    .searches
                    .get(*id)
                    .filter(|search| {
                        context.source_moment.is_none() && search.kind != SearchKind::Spread
                    })
                    .and_then(|search| search.map)
                    .is_some_and(|map| {
                        maps.holds(map)
                            && (!self.desk_search_is_durable(*id)
                                || matches!(
                                    maps.results_state(map),
                                    ResultsState::NeedsPerson | ResultsState::Failed
                                ))
                    })
            })
        {
            if self.home_retry_results(same, false) {
                self.home_show(same, None);
                return Some(operation_result(
                    OperationOutcome::Applied,
                    OperationReason::HomeMapStarted,
                ));
            }
            let saved = self.desk_search_is_durable(same);
            if !saved {
                self.home.searches.touch(same, unix_millis().unwrap_or(0));
                self.home_changed(profile, space);
            }
            self.home_show(same, None);
            return Some(if self.desk_search_unsaved(same) {
                operation_result(
                    OperationOutcome::Deferred,
                    OperationReason::StoreWorkPending,
                )
            } else if saved {
                operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged)
            } else {
                let outcome = if !self.home_on() || self.incognito_profile(profile) {
                    OperationOutcome::Applied
                } else {
                    OperationOutcome::Deferred
                };
                operation_result(outcome, OperationReason::HomeMapStarted)
            });
        }

        if self.desk_search_capacity() {
            return Some(operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            ));
        }
        let search = self.home_record(profile, space, query, SearchKind::Other);
        let map = MapId(self.home.next());
        let request = MapStart {
            custom_template: self.search.custom_url.clone(),
            map,
            search,
            window: window_id,
            profile,
            private: self.incognito_profile(profile),
            engine,
            query: query.to_owned(),
            page: None,
        };
        let kind = match maps.start(request).ok()? {
            MapKind::Place => SearchKind::Place,
            MapKind::Compare => SearchKind::Compare,
            MapKind::Destinations => SearchKind::Other,
        };
        let gone = self.home.searches.get_mut(search).and_then(|record| {
            record.kind = kind;
            record.map.replace(map)
        });
        let durability = if self.home_on() {
            self.desk_save_search_from(search, true, context.source_moment.as_deref())
        } else {
            Ok(())
        };
        if let Err(error) = durability {
            if !self.desk_search_unsaved(search) {
                self.home_forget(search);
                return Some(operation_result(
                    OperationOutcome::Rejected,
                    desk_refusal(error),
                ));
            }
        }
        if let Some(old) = gone {
            if let Some(read) = self.home.reads.remove(&old) {
                read.done.finish(Err(ResultsRefusal::Unknown));
            }
            maps.forget(old);
        }
        self.home_changed(profile, space);
        self.home_show(search, None);
        Some(match durability {
            Ok(()) => {
                let outcome = if !self.home_on()
                    || self.incognito_profile(profile)
                    || self.desk_search_is_durable(search)
                {
                    OperationOutcome::Applied
                } else {
                    OperationOutcome::Deferred
                };
                operation_result(outcome, OperationReason::HomeMapStarted)
            }
            Err(error) => operation_result(OperationOutcome::Deferred, desk_refusal(error)),
        })
    }

    /// Records what a run from Home's field opened in `tab`, the Home it
    /// was run from.
    pub(super) fn home_ran(
        &mut self,
        tab: ItemId,
        ask: HomeAsk<'_>,
        url: &str,
    ) -> Result<(), OperationDisposition> {
        if !self.home_on() {
            return Ok(());
        }
        let (profile, space) = self
            .windows
            .focused()
            .map(|w| (w.profile, w.space))
            .ok_or_else(|| home_store_failure(WorkError::ProfileUnavailable))?;
        let parsed = url::Url::parse(url).map_err(|_| home_store_failure(WorkError::Invalid))?;
        self.desk_hydrate();
        let mut durability = Ok(());
        let search = match ask {
            HomeAsk::Search(query, source) => {
                let query = query.trim();
                if query.is_empty() {
                    return Err(home_store_failure(WorkError::Invalid));
                }
                if self.desk_search_capacity() {
                    return Err(home_store_failure(WorkError::Capacity));
                }
                let id = self.home_record(profile, space, query, SearchKind::Other);
                let seen = self.home_in_front(tab);
                if let Some(record) = self.home.searches.get_mut(id) {
                    record.results = Some(tab);
                    record.results_url = Some(parsed.to_string());
                    record.results_seen |= seen;
                }
                durability = self.desk_save_search_from(id, false, source);
                if let Err(error) = durability {
                    if !self.desk_search_unsaved(id) {
                        self.home_forget(id);
                        return Err(
                            if matches!(error, WorkError::Unavailable | WorkError::OutcomeUnknown) {
                                self.home_page_not_kept(tab, error)
                            } else {
                                home_store_failure(error)
                            },
                        );
                    }
                }
                if self.desk_search_is_durable(id) {
                    if let Some(contact) = zephium_core::work::threads::MomentContact::from_url(
                        &parsed,
                        zephium_core::work::threads::ContactKind::Engine,
                    ) {
                        self.desk_contact(id, contact);
                    }
                    if let Err(error) = self.desk_record_page(tab, Some(id), None, &parsed) {
                        return Err(self.home_page_not_kept(tab, error));
                    }
                }
                id
            }
            HomeAsk::Address => {
                if self
                    .desk_direct_address(tab, profile, space, &parsed)
                    .map_err(|error| self.home_page_not_kept(tab, error))?
                {
                    return Ok(());
                }
                let Some(host) = parsed
                    .host_str()
                    .map(|host| clipped(host, MAX_PAGE_HOST_BYTES))
                else {
                    return Ok(());
                };
                let id = self.home_record(profile, space, &host, SearchKind::Address);
                if let Some(record) = self.home.searches.get_mut(id) {
                    record.keep_page(Page {
                        tab,
                        row: None,
                        open: true,
                        title: String::new(),
                        host,
                    });
                }
                id
            }
        };
        if !self.desk_search_unsaved(search) {
            self.home.origins.insert(
                tab,
                Origin {
                    search,
                    opener: None,
                },
            );
        }
        self.project_tab(tab);
        self.home_changed(profile, space);
        durability.map_err(home_store_failure)?;
        if !self.incognito_profile(profile) && !self.desk_search_is_durable(search) {
            return Err(operation_result(
                OperationOutcome::Deferred,
                OperationReason::StoreWorkPending,
            ));
        }
        Ok(())
    }

    /// The search asked with `text` in this space: the one already there,
    /// made the newest, or a new one.
    pub(super) fn control_search(
        &mut self,
        owner: crate::ImportDestination,
        query: &str,
    ) -> Result<(SearchId, MapId), zephium_control::wire::Error> {
        use zephium_control::wire::Error;
        if !self.home_on() {
            return Err(Error::Unavailable);
        }
        let search = if let Some(id) =
            self.home
                .searches
                .same(owner.profile, owner.space, self.search.engine, query)
        {
            id
        } else {
            if self.desk_search_capacity() {
                return Err(Error::Busy);
            }
            self.home_record(owner.profile, owner.space, query, SearchKind::Other)
        };
        if !self.desk_search_is_durable(search) {
            self.desk_save_new_search(search, false)
                .map_err(|_| Error::Unavailable)?;
        }
        self.home_changed(owner.profile, owner.space);
        Ok((search, MapId(self.home.next())))
    }
    fn home_record(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        text: &str,
        kind: SearchKind,
    ) -> SearchId {
        let at_ms = unix_millis().unwrap_or(0);
        if let Some(same) = self
            .home
            .searches
            .same(profile, space, self.search.engine, text)
            .filter(|id| {
                self.home.searches.get(*id).is_some_and(|s| {
                    s.engine == self.search.engine
                        && (s.kind == SearchKind::Spread) == (kind == SearchKind::Spread)
                }) && !self.desk_search_is_durable(*id)
                    && !self.desk_search_unsaved(*id)
            })
        {
            self.home.searches.touch(same, at_ms);
            return same;
        }
        let idle: Vec<SearchId> = self
            .home
            .searches
            .in_scope(profile, space)
            .filter(|search| search.pages.is_empty() && !self.home_results_seen(search))
            .map(|search| search.id)
            .collect();
        for gone in idle {
            if self.desk_search_is_durable(gone) || self.desk_search_unsaved(gone) {
                continue;
            }
            if let Some(search) = self.home.searches.forget(gone) {
                self.home_let_go(search, true);
            }
        }
        let id = SearchId::generate();
        let evicted = self.home.searches.record(Search {
            id,
            text: clipped(text, MAX_SEARCH_TEXT_BYTES),
            at_ms,
            kind,
            engine: self.search.engine,
            profile,
            space,
            map: None,
            results: None,
            results_url: None,
            results_seen: false,
            pages: Vec::new(),
        });
        for gone in evicted {
            self.desk_drop_search_cache(gone.id);
            self.home_let_go(gone, true);
        }
        id
    }

    pub(super) fn home_forget(&mut self, id: SearchId) {
        if let Some(search) = self.home.searches.forget(id) {
            self.desk_drop_search_cache(id);
            let (profile, space) = (search.profile, search.space);
            self.home_let_go(search, true);
            self.home_changed(profile, space);
        }
    }

    /// The tab is shown in a window: in front, in a split or in the pane.
    fn home_in_front(&self, tab: ItemId) -> bool {
        self.windows.iter().any(|window| {
            window.active == Some(tab) || window.splits.as_ref().is_some_and(|t| t.contains(tab))
        }) || self.work_pane.as_ref().is_some_and(|pane| pane.tab == tab)
    }

    fn home_results_seen(&self, search: &Search) -> bool {
        search.results_seen
            || search
                .results
                .is_some_and(|tab| self.home_owns_tab(search, tab) && self.home_in_front(tab))
    }

    /// A tab came to the front: a search's results tab has now been seen.
    pub(super) fn home_fronted(&mut self, tab: ItemId) {
        let id = self.home.origins.get(&tab).map(|origin| origin.search);
        if let Some(id) = id.filter(|id| {
            self.home.searches.get(*id).is_some_and(|search| {
                search.results == Some(tab) && self.home_owns_tab(search, tab)
            })
        }) {
            if let Some(search) = self.home.searches.get_mut(id) {
                search.results_seen = true;
            }
        }
    }

    /// Closes a tab of Home's own without choosing a successor or leaving it
    /// in Recently Closed.
    fn home_close_quietly(&mut self, tab: ItemId) {
        self.forget_content_fullscreen(tab);
        self.forget_tab_media(tab);
        if self.work_pane.as_ref().is_some_and(|pane| pane.tab == tab) {
            self.clear_work_pane();
        }
        self.remove_tab_quietly(tab);
    }

    /// Lets go of a search no longer kept: its map ends and the tabs opened
    /// from it stay open, no longer naming it. With `close_unseen`, a results
    /// tab that was never in front closes with it.
    pub(super) fn home_let_go(&mut self, search: Search, close_unseen: bool) {
        if let Some(tab) = search.results.filter(|tab| {
            close_unseen && self.home_owns_tab(&search, *tab) && !self.home_results_seen(&search)
        }) {
            self.home_close_quietly(tab);
        }
        if let Some(map) = search.map {
            if let Some(read) = self.home.reads.remove(&map) {
                read.done.finish(Err(ResultsRefusal::Unknown));
            }
            if let Some(maps) = &self.home.maps {
                maps.forget(map);
            }
        }
        self.home.marks.remove(&search.id);
        self.home.pictures.forget_search(search.id);
        let tabs: Vec<ItemId> = self
            .home
            .origins
            .iter()
            .filter(|(_, origin)| origin.search == search.id)
            .map(|(tab, _)| *tab)
            .collect();
        for tab in tabs {
            self.home.origins.remove(&tab);
            self.project_tab(tab);
        }
    }

    pub(super) fn home_forget_profile(&mut self, profile: ProfileId) {
        self.desk_forget_profile(profile);
        for search in self
            .home
            .searches
            .forget_where(|search| search.profile == profile)
        {
            self.desk_drop_search_cache(search.id);
            self.home_let_go(search, false);
        }
        self.home.pictures.forget_profile(profile);
        if let Some(maps) = &self.home.maps {
            maps.forget_profile(profile);
        }
    }

    pub(super) fn home_detach_search_tab(&mut self, id: ItemId, binding: Option<TabDesk>) {
        let reading: Vec<_> = self
            .home
            .reads
            .iter()
            .filter_map(|(map, read)| (read.tab == id).then_some(*map))
            .collect();
        for map in reading {
            if let Some(read) = self.home.reads.remove(&map) {
                read.done.finish(Err(ResultsRefusal::Unavailable));
            }
        }
        let origin = self.home.origins.remove(&id);
        for origin in self.home.origins.values_mut() {
            if origin.opener == Some(id) {
                origin.opener = None;
            }
        }
        let (title, host) = origin
            .and_then(|origin| self.home.searches.get(origin.search))
            .filter(|search| self.item_in_scope(id, search.profile, search.space))
            .and_then(|_| self.items.tab(id))
            .map_or_else(Default::default, |tab| {
                (
                    clipped(&tab.title, MAX_PAGE_TITLE_BYTES),
                    tab.url
                        .as_ref()
                        .and_then(|url| url.host_str())
                        .map(|host| clipped(host, MAX_PAGE_HOST_BYTES))
                        .unwrap_or_default(),
                )
            });
        for search in self.home.searches.iter_mut() {
            let mut changed = false;
            if search.results == Some(id) {
                search.results = None;
                changed = true;
            }
            if let Some(page) = search.page_mut(id).filter(|page| page.open) {
                page.open = false;
                if let Some(binding) = binding {
                    page.tab = ItemId::from(u128::from_be_bytes(binding.page.bytes()));
                }
                if !title.is_empty() {
                    page.title.clone_from(&title);
                }
                if !host.is_empty() {
                    page.host.clone_from(&host);
                }
                changed = true;
            }
            if changed {
                (self.emit)(Projection::HomeChanged {
                    profile: search.profile.to_string(),
                    space: search.space.to_string(),
                });
            }
        }
    }

    /// Who takes over from a closed tab opened from Home: its opener while
    /// open, else Home, shown at its search.
    pub(super) fn home_take_over(
        &mut self,
        tab: ItemId,
        closed: Option<Origin>,
    ) -> Option<Vec<Effect>> {
        let Some(origin) = closed.filter(|_| self.home_on()) else {
            return self.desk_return_after_close(tab);
        };
        let visible = self.visible_tab_order(self.windows.focused()?);
        if let Some(opener) = origin
            .opener
            .filter(|opener| visible.contains(opener))
            .filter(|opener| !self.is_home_tab(*opener))
        {
            return Some(self.focus_tab(opener));
        }
        let effects = self.show_home()?;
        self.home_show_return_row(tab, origin);
        Some(effects)
    }

    pub(super) fn home_show_return_row(&self, tab: ItemId, origin: Origin) {
        if let Some(search) = self.home.searches.get(origin.search) {
            let row = search.page(tab).and_then(|page| page.row.clone());
            self.home_show(origin.search, row);
        }
    }

    pub(super) fn home_origin(&self, id: ItemId) -> Option<Origin> {
        self.home.origins.get(&id).copied()
    }

    pub(super) fn show_home(&mut self) -> Option<Vec<Effect>> {
        match self.open_home_tab() {
            Some(home) => Some(self.focus_tab(home)),
            None => self.open_new_tab_with_id().map(|(_, effects)| effects),
        }
    }

    /// Each space keeps one untouched tab while Home is on: the one in front
    /// if it is among them, else the first.
    pub(super) fn home_keep_one_per_space(&mut self) {
        if !self.home_on() {
            return;
        }
        let spaces: Vec<SpaceId> = self.spaces.iter().map(|space| space.id).collect();
        for space in spaces {
            let homes: Vec<ItemId> = self
                .regular_tabs(space)
                .into_iter()
                .filter(|id| self.is_home_tab(*id))
                .collect();
            if homes.len() < 2 {
                continue;
            }
            let shown = self
                .windows
                .iter()
                .find(|window| window.space == space)
                .and_then(|window| window.active);
            let keep = shown.filter(|id| homes.contains(id)).unwrap_or(homes[0]);
            for id in homes.into_iter().filter(|id| *id != keep) {
                self.home_close_quietly(id);
            }
        }
    }

    pub(super) fn home_left_space(&mut self, space: SpaceId, home_in_front: bool) {
        if home_in_front && self.home_on() {
            self.home.front.insert(space);
        } else {
            self.home.front.remove(&space);
        }
    }

    pub(super) fn home_returns_to(&mut self, profile: ProfileId, space: SpaceId) -> bool {
        self.home.front.remove(&space) && self.home_on() && self.new_tab_is_home(profile)
    }

    /// A page opened from a tab opened from Home came from the same search.
    pub(super) fn home_link_opened(&mut self, source: ItemId, tab: ItemId) {
        self.desk_link_tab(source, tab);
        let Some(origin) = self.home.origins.get(&source).copied() else {
            return;
        };
        if !self
            .profile_of_item(source)
            .is_some_and(|profile| self.incognito_profile(profile))
            && self
                .items
                .tab(tab)
                .is_none_or(|tab| tab.desk_admission.is_none())
        {
            return;
        }
        self.home.origins.insert(
            tab,
            Origin {
                search: origin.search,
                opener: Some(source),
            },
        );
        self.home_place_after_run(tab, origin.search);
        self.project_tab(tab);
    }

    /// The tab rows opened from one search stay together: one dragged away
    /// from them no longer names it; one dropped among them moves past them.
    pub(super) fn home_tab_moved(&mut self, id: ItemId) {
        if self.desk_current_binding(id).is_some() {
            return;
        }
        if self
            .home
            .origins
            .get(&id)
            .and_then(|origin| self.home.searches.get(origin.search))
            .is_some_and(|search| !self.item_in_scope(id, search.profile, search.space))
        {
            self.home_detach_search_tab(id, None);
            self.project_tab(id);
            return;
        }
        let Some(item) = self.items.get(id) else {
            return;
        };
        let placement = item.placement;
        let Placement::Space {
            section: SpaceSection::Today,
            ..
        } = placement
        else {
            if self.home.origins.remove(&id).is_some() {
                self.project_tab(id);
            }
            return;
        };
        let roots = self.items.roots(placement);
        let Some(at) = roots.iter().position(|root| *root == id) else {
            return;
        };
        let search_of = |tab: Option<&ItemId>| {
            tab.and_then(|tab| self.home.origins.get(tab))
                .map(|origin| origin.search)
        };
        let before = search_of(at.checked_sub(1).and_then(|at| roots.get(at)));
        let after = search_of(roots.get(at + 1));
        match self.home.origins.get(&id).map(|origin| origin.search) {
            Some(own) => {
                if before != Some(own) && after != Some(own) && self.home_run_len(own) > 1 {
                    self.home.origins.remove(&id);
                    self.project_tab(id);
                }
            }
            None => {
                if let Some(run) = before.filter(|before| Some(*before) == after) {
                    self.home_place_after_run(id, run);
                }
            }
        }
    }

    fn home_run_len(&self, search: SearchId) -> usize {
        self.home
            .origins
            .values()
            .filter(|origin| origin.search == search)
            .count()
    }

    /// Puts `tab` right after the last Today row opened from `search`.
    fn home_place_after_run(&mut self, tab: ItemId, search: SearchId) {
        let Some(placement) = self.items.get(tab).map(|item| item.placement) else {
            return;
        };
        let roots = self.items.roots(placement);
        let Some(last) = roots.iter().rposition(|root| {
            *root != tab
                && self
                    .home
                    .origins
                    .get(root)
                    .is_some_and(|origin| origin.search == search)
        }) else {
            return;
        };
        let before = roots[last + 1..].iter().copied().find(|next| *next != tab);
        self.items.move_tab_to_root(tab, placement, before);
    }

    /// A tab of the search's space for a page of the search; private
    /// sessions too, as Home is theirs as well.
    fn home_open_tab(
        &mut self,
        search: SearchId,
        url: &url::Url,
        focus: bool,
        destination: bool,
    ) -> Option<ItemId> {
        let (profile, space) = self
            .home
            .searches
            .get(search)
            .map(|search| (search.profile, search.space))?;
        if url.scheme() != "https"
            || !navigation::is_allowed(url)
            || self.profile_deletion_quarantines(profile)
            || self
                .spaces
                .get(space)
                .is_none_or(|owner| owner.profile != profile)
        {
            return None;
        }
        let opener = self
            .windows
            .focused()
            .filter(|window| window.profile == profile && window.space == space)
            .and_then(|window| window.active);
        let today = Placement::Space {
            space,
            section: SpaceSection::Today,
        };
        let id = ItemId::generate();
        if !self.items.insert_tab(id, today) {
            return None;
        }
        if !self.home_on() || self.incognito_profile(profile) || self.desk_search_is_durable(search)
        {
            self.home.origins.insert(id, Origin { search, opener });
            self.home_place_after_run(id, search);
        }
        self.home.opening_map_page = destination.then_some((id, false));
        let mut effects = if focus {
            self.focus_tab(id)
        } else {
            Vec::new()
        };
        effects.extend(self.items.navigate(id, url.as_str()));
        let native = self.commit(effects);
        self.home.opening_map_page = None;
        if native.rejected
            && self.items.tab(id).is_some_and(|tab| !tab.has_view())
            && self.capacity_presentation(id).is_none()
        {
            self.close_in_any_space(id);
            return None;
        }
        Some(id)
    }

    fn home_open_page(
        &mut self,
        search: SearchId,
        slot: u8,
        entry: String,
        url: Option<url::Url>,
        background: bool,
    ) -> OperationDisposition {
        if entry.is_empty() || entry.len() > MAX_ENTRY_BYTES {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        }
        let Some((url, tab)) = url.and_then(|url| {
            let tab = self.home_open_tab(search, &url, !background, true)?;
            Some((url, tab))
        }) else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HomeTargetUnavailable,
            );
        };
        let host = url
            .host_str()
            .map(|host| clipped(host, MAX_PAGE_HOST_BYTES))
            .unwrap_or_default();
        let disposition = match self.home_record_opened_page(
            tab,
            search,
            Some(PageRow {
                slot,
                entry: entry.clone(),
            }),
            &url,
        ) {
            Ok(disposition) => disposition,
            Err(error) => return self.home_page_not_kept(tab, error),
        };
        if let Some(record) = self.home.searches.get_mut(search) {
            record.keep_page(Page {
                tab,
                row: Some(PageRow { slot, entry }),
                open: true,
                title: String::new(),
                host,
            });
            let (profile, space) = (record.profile, record.space);
            self.home_changed(profile, space);
        }
        disposition
    }

    fn home_open_results(&mut self, search: SearchId) -> OperationDisposition {
        let Some(record) = self.home.searches.get(search) else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HomeSearchUnknown,
            );
        };
        let saved = self.desk_search_is_durable(search);
        if let Some(tab) = record
            .results
            .filter(|tab| self.home_owns_tab(record, *tab))
        {
            let normal = self
                .items
                .tab(tab)
                .and_then(|state| state.url.as_ref())
                .is_some_and(|url| self.home_shows_results(search, url));
            if normal && self.home_results_seen(record) {
                let activated = self.operation_activate(tab);
                return if !saved && activated.outcome == OperationOutcome::Applied {
                    home_opened_not_kept(WorkError::Unavailable)
                } else {
                    activated
                };
            }
        }
        let url = record
            .results_url
            .as_deref()
            .and_then(|url| url::Url::parse(url).ok())
            .filter(|url| self.home_shows_results(search, url))
            .or_else(|| {
                record
                    .engine
                    .configured_search(&record.text, &self.search.custom_url)
            });
        let Some(url) = url else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::HomeTargetUnavailable,
            );
        };
        let Some(tab) = self.home_open_tab(search, &url, true, false) else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        let disposition = match self.home_record_opened_page(tab, search, None, &url) {
            Ok(disposition) => disposition,
            Err(error) => return self.home_page_not_kept(tab, error),
        };
        if let Some(record) = self.home.searches.get_mut(search) {
            record.results = Some(tab);
            record.results_url = Some(url.to_string());
            record.results_seen = true;
            let (profile, space) = (record.profile, record.space);
            self.home_changed(profile, space);
        }
        disposition
    }

    fn home_page_not_kept(&mut self, tab: ItemId, error: WorkError) -> OperationDisposition {
        self.desk_abandon_page(tab);
        home_opened_not_kept(error)
    }

    fn home_record_opened_page(
        &mut self,
        tab: ItemId,
        search: SearchId,
        row: Option<PageRow>,
        url: &url::Url,
    ) -> Result<OperationDisposition, WorkError> {
        if self
            .profile_of_item(tab)
            .is_some_and(|profile| self.incognito_profile(profile))
        {
            return Ok(home_opened_not_kept(WorkError::Unavailable));
        }
        self.desk_record_page(tab, Some(search), row, url)?;
        Ok(operation_result(
            OperationOutcome::Applied,
            OperationReason::MutationApplied,
        ))
    }

    fn home_focus_search(&mut self, search: SearchId) -> OperationDisposition {
        let Some(effects) = self.show_home() else {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        };
        let native = self.commit(effects);
        if let Some((profile, space)) = self.windows.focused().map(|w| (w.profile, w.space)) {
            self.home_changed(profile, space);
        }
        self.home_show(search, None);
        mutation_result(native)
    }

    /// The page `tab` shows is the results page of the search `map` belongs
    /// to: its engine's results address, asking that search's words.
    pub(super) fn home_shows_results(&self, id: SearchId, url: &url::Url) -> bool {
        self.home.searches.get(id).is_some_and(|search| {
            search.engine.shows_results_for(url, &search.text)
                || (search.engine == SearchEngine::Custom
                    && search
                        .engine
                        .configured_search(&search.text, &self.search.custom_url)
                        .as_ref()
                        == Some(url))
        })
    }

    fn home_matches_read(&self, pending: &PendingRead, url: &url::Url) -> bool {
        match &pending.continuation {
            Some(expected) => expected == url,
            None => self.home_shows_results(pending.search, url),
        }
    }

    fn home_read_results(
        &mut self,
        id: SearchId,
        map: MapId,
        url: url::Url,
        ready: Reply<()>,
        done: ResultsReply,
    ) {
        let Some(search) = self.home.searches.get(id) else {
            return done.finish(Err(ResultsRefusal::Unknown));
        };
        if search
            .engine
            .configured_search(&search.text, &self.search.custom_url)
            .as_ref()
            != Some(&url)
        {
            return done.finish(Err(ResultsRefusal::Unknown));
        }
        let results = self.home.searches.get(id).and_then(|search| {
            search
                .results
                .filter(|tab| self.home_owns_tab(search, *tab))
        });
        if let Some(old) = self.home.reads.remove(&map) {
            old.done.finish(Err(ResultsRefusal::Unavailable));
        }
        if self.home.reads.len() >= MAX_PENDING_READS {
            return done.finish(Err(ResultsRefusal::Unavailable));
        }
        let open = results.filter(|tab| self.items.tab(*tab).is_some());
        let tab = match open {
            Some(tab) => {
                let showing = self.items.tab(tab).is_some_and(|state| {
                    state.has_view()
                        && state
                            .url
                            .as_ref()
                            .is_some_and(|shown| self.home_shows_results(id, shown))
                });
                if !showing {
                    let effects = self.items.navigate(tab, url.as_str());
                    if self.commit(effects).rejected {
                        return done.finish(Err(ResultsRefusal::Unavailable));
                    }
                }
                tab
            }
            None => {
                let Some(tab) = self.home_open_tab(id, &url, false, false) else {
                    return done.finish(Err(ResultsRefusal::Unavailable));
                };
                if self.home_record_opened_page(tab, id, None, &url).is_ok()
                    || self
                        .home
                        .searches
                        .get(id)
                        .is_some_and(|s| self.home_owns_tab(s, tab))
                {
                    if let Some(record) = self.home.searches.get_mut(id) {
                        record.results = Some(tab);
                        record.results_url = Some(url.to_string());
                    }
                } else {
                    self.desk_abandon_page(tab);
                }
                tab
            }
        };
        if self.capacity_presentation(tab).is_some() {
            return done.finish(Err(ResultsRefusal::Unavailable));
        }
        if let Some(contact) = zephium_core::work::threads::MomentContact::from_url(
            &url,
            zephium_core::work::threads::ContactKind::Engine,
        ) {
            self.desk_contact(id, contact);
        }
        self.home.reads.insert(
            map,
            PendingRead {
                search: id,
                from_map: self.home.searches.by_map(map).is_some(),
                continuation: None,
                tab,
                read: None,
                ready: Some(ready),
                done,
            },
        );
        let ready = self.items.tab(tab).is_some_and(|state| {
            !state.loading && self.items.pending_navigation_request(tab).is_none()
        });
        if ready {
            self.home_read_document(map);
        }
    }

    /// Whether the page in front could be spread now, so the launcher offers it.
    pub(super) fn spreadable_front(&self) -> bool {
        if !self.home_on() || self.home.maps.is_none() || self.active_browser_page().is_some() {
            return false;
        }
        let Some(window) = self.windows.focused() else {
            return false;
        };
        window.active.is_some_and(|tab| {
            self.item_in_scope(tab, window.profile, window.space)
                && !self.is_home_tab(tab)
                && self.items.tab(tab).is_some_and(|state| {
                    state
                        .url
                        .as_ref()
                        .is_some_and(|url| url.scheme() == "https" && url.host_str().is_some())
                        && state.has_view()
                        && !state.loading
                })
        })
    }

    /// Spreads the page a tab of the focused space shows into a map of its
    /// links, on that space's desk. The page is read from the tab as it is.
    pub(super) fn home_spread(&mut self, tab: ItemId) -> OperationDisposition {
        let unavailable = || {
            operation_result(
                OperationOutcome::Rejected,
                OperationReason::HomeTargetUnavailable,
            )
        };
        let Some(maps) = self.home.maps.clone().filter(|_| self.home_on()) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::HomeUnavailable);
        };
        let Some(window) = self.windows.focused() else {
            return unavailable();
        };
        let (window_id, profile, space) = (window.id, window.profile, window.space);
        if !self.item_in_scope(tab, profile, space) || self.is_home_tab(tab) {
            return unavailable();
        }
        let Some((url, title)) = self.items.tab(tab).and_then(|state| {
            let url = state
                .url
                .clone()
                .filter(|url| url.scheme() == "https" && url.host_str().is_some())?;
            (state.has_view() && !state.loading).then(|| (url, state.title.clone()))
        }) else {
            return unavailable();
        };
        if self.desk_search_capacity() {
            return operation_result(
                OperationOutcome::Rejected,
                OperationReason::ItemLimitReached,
            );
        }
        self.desk_hydrate();
        let text = Some(title.trim())
            .filter(|title| !title.is_empty())
            .or(url.host_str())
            .unwrap_or_default()
            .to_owned();
        let search = self.home_record(profile, space, &text, SearchKind::Spread);
        let map = MapId(self.home.next());
        let request = MapStart {
            custom_template: self.search.custom_url.clone(),
            map,
            search,
            window: window_id,
            profile,
            private: self.incognito_profile(profile),
            engine: self.search.engine,
            query: text,
            page: Some(SpreadPage { tab, url }),
        };
        if maps.start(request).is_err() {
            self.home_forget(search);
            return unavailable();
        }
        let gone = self
            .home
            .searches
            .get_mut(search)
            .and_then(|record| record.map.replace(map));
        if let Some(old) = gone {
            if let Some(read) = self.home.reads.remove(&old) {
                read.done.finish(Err(ResultsRefusal::Unknown));
            }
            maps.forget(old);
        }
        let durability = self.desk_save_search_from(search, true, None);
        if let Err(error) = durability {
            if !self.desk_search_unsaved(search) {
                self.home_forget(search);
                return operation_result(OperationOutcome::Rejected, desk_refusal(error));
            }
        }
        self.home_changed(profile, space);
        self.home_show(search, None);
        match durability {
            Ok(()) if self.incognito_profile(profile) || self.desk_search_is_durable(search) => {
                operation_result(OperationOutcome::Applied, OperationReason::HomeMapStarted)
            }
            Ok(()) => operation_result(OperationOutcome::Deferred, OperationReason::HomeMapStarted),
            Err(error) => operation_result(OperationOutcome::Deferred, desk_refusal(error)),
        }
    }

    /// Reads the page a spread names from the person's own tab, only while
    /// that tab still shows exactly that page.
    fn home_read_page(&mut self, map: MapId, page: SpreadPage, done: ResultsReply) {
        let Some(search) = self
            .home
            .searches
            .by_map(map)
            .filter(|search| search.kind == SearchKind::Spread)
            .map(|search| search.id)
        else {
            return done.finish(Err(ResultsRefusal::Unknown));
        };
        let shown = self
            .items
            .tab(page.tab)
            .filter(|state| state.has_view() && !state.loading)
            .and_then(|state| state.url.as_ref());
        if shown != Some(&page.url) {
            return done.finish(Err(ResultsRefusal::Redirected));
        }
        if let Some(old) = self.home.reads.remove(&map) {
            old.done.finish(Err(ResultsRefusal::Unavailable));
        }
        if self.home.reads.len() >= MAX_PENDING_READS {
            return done.finish(Err(ResultsRefusal::Unavailable));
        }
        self.home.reads.insert(
            map,
            PendingRead {
                search,
                from_map: true,
                continuation: Some(page.url),
                tab: page.tab,
                read: None,
                ready: None,
                done,
            },
        );
        self.home_read_document(map);
    }

    fn home_read_again(&mut self, id: SearchId, map: MapId, done: ResultsReply) {
        let Some(search) = self.home.searches.get(id) else {
            return done.finish(Err(ResultsRefusal::Unknown));
        };
        let Some(tab) = search.results.filter(|tab| {
            self.home_owns_tab(search, *tab)
                && self
                    .items
                    .tab(*tab)
                    .is_some_and(|t| t.has_view() && !t.loading)
        }) else {
            return done.finish(Err(ResultsRefusal::Unavailable));
        };
        if let Some(old) = self.home.reads.remove(&map) {
            old.done.finish(Err(ResultsRefusal::Unavailable));
        }
        self.home.reads.insert(
            map,
            PendingRead {
                search: id,
                from_map: self.home.searches.by_map(map).is_some(),
                continuation: None,
                tab,
                read: None,
                ready: None,
                done,
            },
        );
        self.home_read_document(map);
    }

    /// Asks the engine for the document only while the tab shows this
    /// search's results; a consent, sign-in or other page is never read.
    fn home_read_document(&mut self, map: MapId) {
        let Some(pending) = self.home.reads.get(&map) else {
            return;
        };
        let tab = pending.tab;
        let shown = self.items.tab(tab).and_then(|state| state.url.as_ref());
        if !shown.is_some_and(|url| self.home_matches_read(pending, url)) {
            if let Some(pending) = self.home.reads.remove(&map) {
                let challenge = self
                    .home
                    .searches
                    .get(pending.search)
                    .is_some_and(|s| s.engine == SearchEngine::Brave)
                    && shown.is_some_and(|url| {
                        url.scheme() == "https"
                            && url.host_str() == Some("search.brave.com")
                            && matches!(url.path().trim_end_matches('/'), "/captcha" | "/challenge")
                    });
                pending.done.finish(Err(if challenge {
                    ResultsRefusal::Challenge
                } else {
                    ResultsRefusal::Redirected
                }));
            }
            return;
        }
        let read = DocumentReadId(self.home.next());
        if let Some(pending) = self.home.reads.get_mut(&map) {
            pending.read = Some(read);
            if let Some(ready) = pending.ready.take() {
                ready.finish(());
            }
        }
        if self.engine.read_document(tab, read) != NativeDispatch::Scheduled {
            if let Some(pending) = self.home.reads.remove(&map) {
                pending.done.finish(Err(ResultsRefusal::Dispatch));
            }
        }
    }

    pub(super) fn home_results_loaded(&mut self, id: ItemId) {
        let waiting: Vec<MapId> = self
            .home
            .reads
            .iter()
            .filter(|(_, read)| read.tab == id && read.read.is_none())
            .map(|(map, _)| *map)
            .collect();
        if waiting.is_empty() {
            if let Some(search) = self
                .home
                .origins
                .get(&id)
                .and_then(|origin| self.home.searches.get(origin.search))
                .filter(|s| {
                    s.results == Some(id)
                        && self.home_owns_tab(s, id)
                        && self.home_results_seen(s)
                        && self
                            .items
                            .tab(id)
                            .and_then(|t| t.url.as_ref())
                            .is_some_and(|url| s.engine.shows_results_for(url, &s.text))
                })
                .map(|s| s.id)
            {
                self.home_retry_results(search, true);
            }
            return;
        }
        if self.items.tab(id).is_none_or(|tab| tab.url.is_none()) {
            return;
        }
        for map in waiting {
            self.home_read_document(map);
        }
    }

    pub(super) fn home_results_failed(&mut self, id: ItemId) {
        let failed: Vec<MapId> = self
            .home
            .reads
            .iter()
            .filter(|(_, read)| read.tab == id)
            .map(|(map, _)| *map)
            .collect();
        for map in failed {
            if let Some(read) = self.home.reads.remove(&map) {
                read.done.finish(Err(ResultsRefusal::Unavailable));
            }
        }
    }

    pub(super) fn on_document_read(
        &mut self,
        id: ItemId,
        read: DocumentReadId,
        result: Result<DocumentSnapshot, DocumentReadRefusal>,
    ) {
        let Some(map) = self
            .home
            .reads
            .iter()
            .find(|(_, pending)| pending.tab == id && pending.read == Some(read))
            .map(|(map, _)| *map)
        else {
            return;
        };
        let Some(pending) = self.home.reads.remove(&map) else {
            return;
        };
        if self
            .home
            .searches
            .get(pending.search)
            .is_none_or(|s| pending.from_map && s.map != Some(map))
        {
            return pending.done.finish(Err(ResultsRefusal::Unknown));
        }
        let answer = result
            .map_err(ResultsRefusal::Document)
            .and_then(|document| {
                let url = url::Url::parse(&document.url).map_err(|_| ResultsRefusal::Redirected)?;
                if !self.home_matches_read(&pending, &url) {
                    return Err(ResultsRefusal::Redirected);
                }
                Ok(ResultsDocument {
                    url,
                    html: document.html,
                    truncated: document.truncated,
                })
            });
        pending.done.finish(answer);
    }
}

/// An origin a node may wear an icon of: exactly a public HTTPS origin with
/// no port, as the map's reader may fetch it.
fn mark_origin(origin: &str) -> bool {
    origin.len() <= MAX_MARK_ORIGIN_BYTES
        && url::Url::parse(origin).is_ok_and(|url| {
            url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && origin_of(&url).as_deref() == Some(origin)
        })
}

fn desk_refusal(error: WorkError) -> OperationReason {
    match error {
        WorkError::Capacity => OperationReason::ItemLimitReached,
        WorkError::Conflict => OperationReason::StoreConflict,
        WorkError::OutcomeUnknown => OperationReason::StoreOutcomeUnknown,
        WorkError::CorruptRun => OperationReason::StoreReconciliationFailed,
        WorkError::Invalid => OperationReason::InvalidInput,
        _ => OperationReason::StoreAdmissionRejected,
    }
}

fn home_opened_not_kept(error: WorkError) -> OperationDisposition {
    let refusal = match error {
        WorkError::Capacity => DeskSaveRefusal::Capacity,
        WorkError::Conflict => DeskSaveRefusal::Conflict,
        WorkError::CorruptRun => DeskSaveRefusal::Corrupt,
        WorkError::OutcomeUnknown => {
            // A timed-out write may still commit.
            return operation_result(OperationOutcome::Rejected, desk_refusal(error));
        }
        _ => DeskSaveRefusal::Unavailable,
    };
    operation_result(
        OperationOutcome::OpenedNotKept { refusal },
        desk_refusal(error),
    )
}

fn home_store_failure(error: WorkError) -> OperationDisposition {
    let outcome = match error {
        WorkError::Unavailable | WorkError::OutcomeUnknown => OperationOutcome::Deferred,
        _ => OperationOutcome::Rejected,
    };
    operation_result(outcome, desk_refusal(error))
}
