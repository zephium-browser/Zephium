//! The transient Work browser pane: one Space tab laid out in a Rust-owned
//! content rect above the desk canvas. Geometry is session-only.

use super::*;
use crate::api::WorkPaneTarget;
use zephium_core::work::WorkEnvironmentId;

pub(super) struct WorkPane {
    pub(super) window: WindowId,
    pub(super) desk: WorkEnvironmentId,
    pub(super) tab: ItemId,
    pub(super) rect: Rect,
    pub(super) generation: u32,
    /// The pane created this tab for a page; it closes with the pane.
    pub(super) owned: bool,
}

impl Shell {
    pub(super) fn front_desk(&self) -> Option<WorkEnvironmentId> {
        let win = self.windows.focused()?;
        if win.kind != WindowKind::Main
            || self.active_browser_page().is_some()
            || self.browser_return_hidden
            || !self.is_home_tab(win.active?)
        {
            return None;
        }
        self.selected_desk(win.profile, win.space)
    }

    fn current_work_pane(&self) -> Option<&WorkPane> {
        let pane = self.work_pane.as_ref()?;
        let win = self.windows.focused()?;
        (pane.window == win.id
            && self.front_desk() == Some(pane.desk)
            && self.item_in_scope(pane.tab, win.profile, win.space)
            && self.tab_on_selected_desk(win, pane.tab))
        .then_some(pane)
    }

    pub(super) fn work_pane_tab(&self) -> Option<ItemId> {
        self.current_work_pane().map(|pane| pane.tab)
    }

    pub(super) fn foreground_tab(&self) -> Option<ItemId> {
        self.work_pane_tab().or_else(|| {
            if self.active_browser_page().is_some() {
                return None;
            }
            self.windows.focused()?.active
        })
    }

    pub(super) fn work_pane_shows(&self, id: ItemId) -> bool {
        self.work_pane_tab() == Some(id)
    }

    /// The pane's leaf when the engine can lay it out right now.
    pub(super) fn work_pane_tree(&self) -> Option<Pane> {
        let tab = self.work_pane_tab()?;
        self.items
            .tab(tab)
            .is_some_and(TabState::has_view)
            .then_some(Pane::Leaf(tab))
    }

    pub(super) fn visible_tree(&self) -> Option<Pane> {
        if self.active_browser_page().is_some() || self.browser_return_hidden {
            None
        } else if self.work_pane_tab().is_some() {
            self.work_pane_tree()
        } else {
            self.pane_tree()
        }
    }

    pub(super) fn work_pane_layout(&self, presented: bool) -> Option<zephium_ipc::WorkPaneLayout> {
        let pane = self.current_work_pane()?;
        let win = self.windows.focused()?;
        let rect = layout::clamp_work_pane_rect(win.size, pane.rect).unwrap_or(pane.rect);
        Some(zephium_ipc::WorkPaneLayout {
            tab: pane.tab.to_string(),
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
            presented,
            generation: pane.generation,
        })
    }

    fn next_work_pane_generation(&mut self) -> u32 {
        self.work_pane_generation = self.work_pane_generation.wrapping_add(1).max(1);
        self.work_pane_generation
    }

    pub(super) fn clear_work_pane(&mut self) -> bool {
        if self.work_pane.take().is_none() {
            return false;
        }
        self.next_work_pane_generation();
        true
    }

    /// Drops pane state whose window, page, scope, or tab no longer exists.
    pub(super) fn prune_work_pane(&mut self) -> bool {
        self.work_pane.is_some() && self.current_work_pane().is_none() && self.retire_work_pane()
    }

    /// Clears the pane and closes a page tab the pane opened itself.
    pub(super) fn retire_work_pane(&mut self) -> bool {
        let owned = self
            .work_pane
            .as_ref()
            .filter(|pane| pane.owned)
            .map(|pane| pane.tab);
        let cleared = self.clear_work_pane();
        if let Some(tab) = owned {
            let _ = self.close(tab);
        }
        cleared
    }

    pub(super) fn operation_work_pane_show(
        &mut self,
        desk: WorkEnvironmentId,
        target: WorkPaneTarget,
        rect: Rect,
    ) -> OperationDisposition {
        if self.front_desk() != Some(desk) {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        let Some((window, profile, space, size)) = self
            .windows
            .focused()
            .map(|win| (win.id, win.profile, win.space, win.size))
        else {
            return operation_result(OperationOutcome::Rejected, OperationReason::NoFocusedWindow);
        };
        let Some(rect) = layout::clamp_work_pane_rect(size, rect) else {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidInput);
        };
        let owned = matches!(target, WorkPaneTarget::Url(_));
        let (tab, effects, discard_closing) = match target {
            WorkPaneTarget::Tab(id) => {
                if !self.item_in_scope(id, profile, space)
                    || !self
                        .windows
                        .focused()
                        .is_some_and(|win| self.tab_on_selected_desk(win, id))
                    || !self.items.tab(id).is_some_and(|tab| {
                        tab.url.is_some() && tab.content == zephium_core::item::TabContent::Web
                    })
                {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::InvalidScope,
                    );
                }
                let discard_closing = matches!(
                    self.residency.discard_probes.get(&id),
                    Some(PendingDiscardProbe::Closing { .. })
                );
                self.cancel_discard_probe(id);
                (id, self.items.ensure_view(id), discard_closing)
            }
            WorkPaneTarget::Url(input) => {
                if navigation::classify(&input).is_none() {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::InvalidInput,
                    );
                }
                if self.profile_deletion_quarantines(profile) {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::InvalidScope,
                    );
                }
                let id = ItemId::generate();
                if !self.items.insert_tab(
                    id,
                    Placement::Space {
                        space,
                        section: SpaceSection::Today,
                    },
                ) {
                    return operation_result(
                        OperationOutcome::Rejected,
                        OperationReason::ItemLimitReached,
                    );
                }
                (id, self.items.navigate(id, &input), false)
            }
        };
        if self.work_pane.as_ref().is_some_and(|pane| pane.tab != tab) {
            self.retire_work_pane();
        }
        let owned = owned
            || self
                .work_pane
                .as_ref()
                .is_some_and(|pane| pane.owned && pane.tab == tab);
        let generation = self.next_work_pane_generation();
        self.work_pane = Some(WorkPane {
            window,
            desk,
            tab,
            rect,
            generation,
            owned,
        });
        self.touch(tab);
        self.cancel_page_permission_if_not_foreground();
        let native = self.commit(effects);
        if discard_closing && !native.rejected {
            operation_result(
                OperationOutcome::Deferred,
                OperationReason::DiscardCompletionPending,
            )
        } else {
            mutation_result(native)
        }
    }

    pub(super) fn operation_work_pane_open_tab(&mut self, id: ItemId) -> OperationDisposition {
        if self.work_pane_tab() != Some(id) {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        if self.work_pane.as_ref().is_some_and(|pane| pane.owned) {
            if let Some(pane) = self.work_pane.as_mut() {
                pane.owned = false;
            }
            self.desk_track_new_tab(id);
            if let Some(url) = self.items.tab(id).and_then(|tab| tab.url.clone()) {
                self.desk_navigated(id, &url);
            }
        }
        self.operation_activate(id)
    }

    pub(super) fn operation_work_pane_hide_generation(
        &mut self,
        generation: u32,
    ) -> OperationDisposition {
        if self
            .current_work_pane()
            .is_none_or(|pane| pane.generation != generation)
        {
            return operation_result(OperationOutcome::Rejected, OperationReason::InvalidScope);
        }
        self.operation_work_pane_hide()
    }

    pub(super) fn operation_work_pane_hide(&mut self) -> OperationDisposition {
        let owned = self
            .work_pane
            .as_ref()
            .filter(|pane| pane.owned)
            .map(|pane| pane.tab);
        if !self.clear_work_pane() {
            return operation_result(OperationOutcome::NoOp, OperationReason::StateUnchanged);
        }
        self.cancel_page_permission_if_not_foreground();
        // A page the pane opened itself leaves with it; nothing lands in the tab strip.
        let mut native = owned.map_or_else(NativeWork::default, |tab| self.close(tab));
        native.record(self.relayout());
        self.maintain_views();
        mutation_result(native)
    }

    pub(super) fn work_pane_set_rect(&mut self, rect: Rect, generation: u32) {
        if self.current_work_pane().is_none() {
            return;
        }
        let Some(size) = self.windows.focused().map(|win| win.size) else {
            return;
        };
        let Some(pane) = self
            .work_pane
            .as_mut()
            .filter(|pane| pane.generation == generation)
        else {
            return;
        };
        let Some(rect) = layout::clamp_work_pane_rect(size, rect) else {
            return;
        };
        if pane.rect == rect {
            return;
        }
        pane.rect = rect;
        let _ = self.relayout();
    }
}
