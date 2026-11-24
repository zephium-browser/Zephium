//! Profile, space, and item authorization scope helpers.

use super::*;
use zephium_core::windows::Window;

impl Shell {
    /// Extensions may address Browse tabs throughout their profile, but never
    /// the tab currently borrowed or owned by the Work pane. Agent contexts
    /// have separate identities and are never members of `items`.
    pub(super) fn extension_tab_in_scope(&self, id: ItemId, profile: ProfileId) -> bool {
        !self.profile_deletion_quarantines(profile)
            && self.profile_of_item(id) == Some(profile)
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
        tabs.len() <= MAX_VISIBLE_PANES
            && tabs.into_iter().all(|id| {
                self.item_in_scope(id, profile, space)
                    && self
                        .items
                        .tab(id)
                        .is_some_and(|tab| tab.content == zephium_core::item::TabContent::Web)
            })
    }

    pub(super) fn partition_of(&self, id: ItemId) -> Partition {
        let profile = self
            .profile_of_item(id)
            .or_else(|| self.windows.focused().map(|w| w.profile))
            .unwrap_or_else(|| {
                self.profiles
                    .default_profile()
                    .unwrap_or(ProfileId::from(0))
            });
        self.partition_of_profile(profile)
    }

    pub(super) fn partition_of_profile(&self, profile: ProfileId) -> Partition {
        match self.profiles.get(profile).map(|p| p.kind) {
            Some(ProfileKind::Named) => Partition::Persistent(profile),
            Some(ProfileKind::Incognito) => Partition::Ephemeral(profile),
            Some(ProfileKind::Default) | None => Partition::Default(profile),
        }
    }

    pub(super) fn tab_metadata(
        &self,
        profile: ProfileId,
        ids: &[ItemId],
    ) -> Vec<crate::TabMetadata> {
        ids.iter()
            .filter(|id| self.profile_of_item(**id) == Some(profile))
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

    /// The open tabs of the focused window, when it shows `profile`.
    pub(super) fn window_tabs(&self, profile: ProfileId) -> Vec<crate::TabMetadata> {
        let Some(window) = self
            .windows
            .focused()
            .filter(|window| window.profile == profile)
        else {
            return Vec::new();
        };
        let ids = self.today_tabs(window.space);
        self.tab_metadata(profile, &ids)
    }

    pub(super) fn visible_tab_order(&self, window: &Window) -> Vec<ItemId> {
        if window.kind == WindowKind::Mini
            || self.profile_deletion_quarantines(window.profile)
            || self
                .spaces
                .get(window.space)
                .is_none_or(|space| space.profile != window.profile)
        {
            return Vec::new();
        }
        let mut ordered = self.space_tab_order(window.space);
        if self.selected_desk(window.profile, window.space).is_none() {
            return ordered;
        }
        ordered.retain(|id| self.tab_on_selected_desk(window, *id));
        self.desk_sidebar_order(window, ordered)
    }

    pub(super) fn tab_on_selected_desk(&self, window: &Window, id: ItemId) -> bool {
        self.selected_desk(window.profile, window.space)
            .is_none_or(|desk| {
                self.desk_current_binding(id)
                    .is_none_or(|binding| binding.desk == desk)
            })
    }

    pub(super) fn panes_on_selected_desk(&self, window: &Window, tree: &Pane) -> bool {
        tree.tabs()
            .into_iter()
            .all(|tab| self.tab_on_selected_desk(window, tab))
    }

    pub(super) fn restored_tab(&self, window: &Window, previous: Option<ItemId>) -> Option<ItemId> {
        let tabs = self.visible_tab_order(window);
        previous
            .filter(|id| tabs.contains(id))
            .or_else(|| tabs.into_iter().find(|id| self.is_today_root(*id)))
    }

    pub(super) fn is_today_root(&self, id: ItemId) -> bool {
        self.items.get(id).is_some_and(|item| {
            item.parent.is_none()
                && matches!(
                    item.placement,
                    Placement::Space {
                        section: SpaceSection::Today,
                        ..
                    }
                )
        })
    }

    /// Essentials, pinned, then Today, with folders traversed in place.
    pub(super) fn space_tab_order(&self, space: SpaceId) -> Vec<ItemId> {
        let mut ordered = self.placement_tabs(Placement::Favorites { space });
        ordered.extend(self.placement_tabs(Placement::Space {
            space,
            section: SpaceSection::Pinned,
        }));
        ordered.extend(self.regular_tabs(space));
        ordered
    }

    /// The full Today section, with folders traversed in place.
    pub(super) fn regular_tabs(&self, space: SpaceId) -> Vec<ItemId> {
        self.placement_tabs(Placement::Space {
            space,
            section: SpaceSection::Today,
        })
    }

    fn placement_tabs(&self, placement: Placement) -> Vec<ItemId> {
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
