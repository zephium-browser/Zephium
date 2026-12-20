//! Profile, space, and item authorization scope helpers.

use super::*;

impl Shell {
    /// Extensions may address Browse tabs throughout their profile, but never
    /// the tab currently borrowed or owned by the Work pane. Agent contexts
    /// have separate identities and are never members of `items`.
    pub(super) fn extension_tab_in_scope(&self, id: ItemId, profile: ProfileId) -> bool {
        let owner = self.owner_profile_of_storage(profile);
        owner.is_none_or(|owner| !self.profile_deletion_quarantines(owner))
            && self.storage_profile_of_item(id) == Some(profile)
            && self.items.tab(id).is_some()
            && self.work_pane.as_ref().is_none_or(|pane| pane.tab != id)
    }

    pub(super) fn profile_of_item(&self, id: ItemId) -> Option<ProfileId> {
        match self.items.get(id)?.placement {
            Placement::Favorites { space } | Placement::Space { space, .. } => {
                self.spaces.get(space).map(|s| s.profile)
            }
            Placement::Mini { profile } => Some(profile),
        }
    }

    /// The isolated storage identity that owns an item's native partition.
    pub(super) fn storage_profile_of_item(&self, id: ItemId) -> Option<ProfileId> {
        match self.items.get(id)?.placement {
            Placement::Favorites { space } | Placement::Space { space, .. } => {
                self.spaces.get(space).map(|s| s.storage_profile)
            }
            Placement::Mini { profile } => Some(
                self.windows
                    .iter()
                    .find(|window| window.active == Some(id) && window.profile == profile)
                    .and_then(|window| self.storage_profile_of_space(window.space))
                    .unwrap_or(profile),
            ),
        }
    }

    pub(super) fn storage_profile_of_space(&self, space: SpaceId) -> Option<ProfileId> {
        self.spaces.get(space).map(|s| s.storage_profile)
    }

    pub(super) fn space_storage_info(
        &self,
        requested: Option<SpaceId>,
    ) -> Option<crate::SpaceStorageInfo> {
        let window = self.windows.focused()?;
        let space_id = requested.unwrap_or(window.space);
        let space = self.spaces.get(space_id)?;
        if space.profile != window.profile {
            return None;
        }
        let is_private = self.storage_profile_incognito(space.storage_profile);
        Some(crate::SpaceStorageInfo {
            space_id: space.id,
            space_name: space.name.clone(),
            storage_profile: space.storage_profile,
            is_private,
        })
    }

    /// Authorizes a frontend call naming the user-facing focused profile and
    /// resolves the focused Space's isolated storage identity for its data.
    pub(super) fn focused_storage_for_profile(&self, expected: ProfileId) -> Option<ProfileId> {
        let window = self.windows.focused()?;
        if window.profile != expected || self.profile_deletion_quarantines(expected) {
            return None;
        }
        match self.spaces.get(window.space) {
            Some(space) if space.profile == expected => Some(space.storage_profile),
            Some(_) => None,
            None => Some(window.profile),
        }
    }

    pub(super) fn focused_storage_profile(&self) -> Option<ProfileId> {
        let window = self.windows.focused()?;
        Some(
            self.spaces
                .get(window.space)
                .map(|space| space.storage_profile)
                .unwrap_or(window.profile),
        )
    }

    /// The user-facing profile that owns an isolation identity (or the
    /// profile itself when passed a user profile id).
    pub(super) fn owner_profile_of_storage(&self, storage: ProfileId) -> Option<ProfileId> {
        if self.profiles.get(storage).is_some() {
            return Some(storage);
        }
        self.spaces
            .iter()
            .find(|space| space.storage_profile == storage)
            .map(|space| space.profile)
    }

    pub(super) fn storage_profile_kind(&self, storage: ProfileId) -> Option<ProfileKind> {
        let owner = self.owner_profile_of_storage(storage)?;
        self.profiles.get(owner).map(|profile| profile.kind)
    }

    pub(super) fn storage_profile_incognito(&self, storage: ProfileId) -> bool {
        self.storage_profile_kind(storage) == Some(ProfileKind::Incognito)
    }

    /// A space is an authorization boundary for UI-directed item IDs: its
    /// Essentials and its tabs both require an exact match.
    pub(super) fn item_in_scope(&self, id: ItemId, profile: ProfileId, space: SpaceId) -> bool {
        if self.profile_deletion_quarantines(profile) {
            return false;
        }
        if self
            .spaces
            .get(space)
            .is_none_or(|candidate| candidate.profile != profile)
        {
            return false;
        }
        let Some(item) = self.items.get(id).filter(|item| item.tab().is_some()) else {
            return false;
        };
        match item.placement {
            Placement::Favorites { space: item_space }
            | Placement::Space {
                space: item_space, ..
            } => item_space == space,
            // A mini window's page answers only to that window.
            Placement::Mini { .. } => false,
        }
    }

    pub(super) fn item_in_focused_scope(&self, id: ItemId) -> bool {
        self.windows
            .focused()
            .is_some_and(|win| self.item_in_scope(id, win.profile, win.space))
    }

    pub(super) fn pane_in_scope(&self, tree: &Pane, profile: ProfileId, space: SpaceId) -> bool {
        let tabs = tree.tabs();
        tabs.len() <= zephium_core::split::MAX_SPLIT_PANES
            && tabs.into_iter().all(|id| {
                self.item_in_scope(id, profile, space)
                    && self
                        .items
                        .tab(id)
                        .is_some_and(|tab| tab.content == zephium_core::item::TabContent::Web)
            })
    }

    pub(super) fn partition_of(&self, id: ItemId) -> Partition {
        let storage = self
            .storage_profile_of_item(id)
            .or_else(|| self.focused_storage_profile())
            .unwrap_or_else(|| {
                let profile = self
                    .profiles
                    .default_profile()
                    .unwrap_or(ProfileId::from(0));
                self.spaces
                    .first_for(profile)
                    .and_then(|space| self.spaces.get(space))
                    .map(|space| space.storage_profile)
                    .unwrap_or(profile)
            });
        self.partition_of_storage(storage)
    }

    pub(super) fn partition_of_storage(&self, storage: ProfileId) -> Partition {
        match self.storage_profile_kind(storage) {
            Some(ProfileKind::Named) => Partition::Persistent(storage),
            Some(ProfileKind::Incognito) => Partition::Ephemeral(storage),
            Some(ProfileKind::Default) | None => Partition::Default(storage),
        }
    }

    pub(super) fn partition_of_profile(&self, profile: ProfileId) -> Partition {
        if self.profiles.get(profile).is_some() {
            let storage = self
                .spaces
                .first_for(profile)
                .and_then(|space| self.spaces.get(space))
                .map(|space| space.storage_profile)
                .unwrap_or(profile);
            self.partition_of_storage(storage)
        } else {
            self.partition_of_storage(profile)
        }
    }

    pub(super) fn tab_metadata(
        &self,
        profile: ProfileId,
        ids: &[ItemId],
    ) -> Vec<crate::TabMetadata> {
        ids.iter()
            .filter(|id| self.storage_profile_of_item(**id) == Some(profile))
            .filter_map(|id| {
                let tab = self.items.tab(*id)?;
                Some(crate::TabMetadata {
                    id: *id,
                    title: tab.title.clone(),
                    url: tab.url.as_ref().map(|url| url.to_string()),
                })
            })
            .collect()
    }

    /// The open tabs of the focused window, when it shows the storage
    /// identity `profile` (a profile id or a Space isolation id).
    pub(super) fn window_tabs(&self, profile: ProfileId) -> Vec<crate::TabMetadata> {
        let Some(window) = self
            .windows
            .focused()
            .filter(|window| self.storage_profile_of_space(window.space) == Some(profile))
        else {
            return Vec::new();
        };
        let ids = self.today_tabs(window.space);
        self.tab_metadata(profile, &ids)
    }

    /// Tabs in the order the sidebar reads top to bottom: Essentials, pinned
    /// (folders opened in place), then today. Keyboard selection and cycling
    /// walk this one list so a pinned tab is never a dead end.
    pub(super) fn keyboard_tabs(&self, space: SpaceId) -> Vec<ItemId> {
        let mut ordered = self.placement_tabs(Placement::Favorites { space });
        ordered.extend(self.placement_tabs(Placement::Space {
            space,
            section: SpaceSection::Pinned,
        }));
        ordered.extend(self.regular_tabs(space));
        ordered
    }

    /// The tabs of a space's Today section in sidebar order, folders opened
    /// in place: the ones a closing tab may hand the window to.
    pub(super) fn regular_tabs(&self, space: SpaceId) -> Vec<ItemId> {
        self.placement_tabs(Placement::Space {
            space,
            section: SpaceSection::Today,
        })
    }

    pub(super) fn placement_tabs(&self, placement: Placement) -> Vec<ItemId> {
        let mut ordered = Vec::new();
        let mut pending: Vec<ItemId> = self.items.roots(placement).iter().rev().copied().collect();
        while let Some(id) = pending.pop() {
            if self.items.tab(id).is_some() {
                ordered.push(id);
            } else {
                pending.extend(self.items.children(id).iter().rev().copied());
            }
        }
        ordered
    }

    pub(super) fn today_tabs(&self, space: SpaceId) -> Vec<ItemId> {
        self.items
            .roots(Placement::Space {
                space,
                section: SpaceSection::Today,
            })
            .iter()
            .copied()
            .filter(|id| self.items.tab(*id).is_some())
            .collect()
    }
}
