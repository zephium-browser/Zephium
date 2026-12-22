//! Host-side ownership of Shell-projected extension window/tab routing.

#[cfg(target_os = "macos")]
use zephium_core::extensions::{ExtensionBrowserRequestId, ExtensionBrowserRequestSettlement};
use zephium_core::extensions::{ExtensionBrowserSurface, MAX_EXTENSION_BROWSER_WINDOWS};
#[cfg(target_os = "macos")]
use zephium_core::ids::ItemId;
use zephium_core::ids::ProfileId;

use super::EngineHost;

impl EngineHost {
    #[cfg(target_os = "macos")]
    pub(crate) fn settle_extension_browser_request(
        &mut self,
        profile: ProfileId,
        request: ExtensionBrowserRequestId,
        settlement: ExtensionBrowserRequestSettlement,
        first_url_after_reply: Option<(
            std::sync::Arc<str>,
            zephium_core::ports::engine::NavigationRequestId,
        )>,
    ) -> bool {
        if !self
            .webext
            .settle_browser_request(profile, request, settlement)
        {
            return false;
        }
        if let (
            ExtensionBrowserRequestSettlement::Applied(
                zephium_core::extensions::ExtensionBrowserRequestResult::CreatedTab(tab),
            ),
            Some((url, intent)),
        ) = (settlement, first_url_after_reply)
        {
            self.sink.emit(
                zephium_core::ports::engine::EngineEvent::ExtensionCreatedTabReplied {
                    profile,
                    request,
                    tab,
                    url,
                    intent,
                },
            );
        }
        true
    }

    pub(crate) fn set_extension_browser_surface(
        &mut self,
        surface: ExtensionBrowserSurface,
    ) -> bool {
        let profile = surface.profile();
        if self.erasure_tombstones.contains(&profile)
            || (!self.extension_browser_surfaces.contains_key(&profile)
                && self.extension_browser_surfaces.len() >= MAX_EXTENSION_BROWSER_WINDOWS)
        {
            return false;
        }
        if let Some(current) = self.extension_browser_surfaces.get(&profile) {
            if surface.generation() < current.generation() {
                // A coalesced or delayed replaceable fact cannot roll the
                // native graph backward.
                return true;
            }
            if surface.generation() == current.generation() {
                return &surface == current;
            }
        }
        if surface.tabs().any(|tab| {
            self.partitions
                .get(&tab.id())
                .is_some_and(|partition| partition.profile() != profile)
        }) {
            return false;
        }

        #[cfg(target_os = "macos")]
        {
            let views = &self.views;
            let partitions = &self.partitions;
            let stages = &self.stages;
            self.webext.publish(
                &surface,
                |id| {
                    partitions
                        .get(&id)
                        .filter(|partition| partition.profile() == profile)
                        .and_then(|_| views.get(&id))
                        .map(|view| crate::platform::imp::native_webview(&view.view))
                },
                // Each page may stand on a stage of its own; the page in
                // front then says which native window this is.
                |window| {
                    let stage = stages.get(&window).and_then(|stage| stage.window());
                    stage.or_else(|| {
                        let window = surface.windows().iter().find(|w| w.id() == window)?;
                        let view = views.get(&window.active()?)?;
                        crate::platform::imp::native_webview(&view.view).window()
                    })
                },
            );
        }
        #[cfg(target_os = "windows")]
        self.reconcile_windows_extension_popup(&surface);
        self.extension_browser_surfaces.insert(profile, surface);
        true
    }

    #[cfg(target_os = "macos")]
    pub(super) fn bind_extension_browser_surface_view(
        &mut self,
        profile: ProfileId,
        id: ItemId,
    ) -> bool {
        let webview = self
            .views
            .get(&id)
            .map(|view| crate::platform::imp::native_webview(&view.view));
        self.webext.bind_view(profile, id, webview.as_deref());
        true
    }

    #[cfg(target_os = "macos")]
    pub(super) fn unbind_extension_browser_surface_view(
        &mut self,
        profile: ProfileId,
        id: ItemId,
    ) -> bool {
        self.webext.bind_view(profile, id, None);
        true
    }

    /// The native window a page stands in: its workspace's stage, or its own.
    #[cfg(target_os = "windows")]
    pub(super) fn extension_owner_window(
        &self,
        surface: &ExtensionBrowserSurface,
        tab: zephium_core::ids::ItemId,
    ) -> Option<windows::Win32::Foundation::HWND> {
        let window = surface.windows().iter().find(|w| w.active() == Some(tab))?;
        self.stages
            .get(&window.id())
            .or_else(|| self.stages.values().find(|stage| stage.contains_item(tab)))
            .and_then(|stage| stage.parent_window())
    }

    pub(super) fn retire_extension_browser_surface(&mut self, profile: ProfileId) {
        #[cfg(target_os = "macos")]
        self.webext.cancel_profile_auth_flows(profile);
        self.extension_browser_surfaces.remove(&profile);
    }
}
