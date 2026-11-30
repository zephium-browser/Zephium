use super::*;
use zephium_core::ports::engine::TabPreviewTarget;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::ports::engine::TabPreviewTiming;

impl EngineHost {
    pub(crate) fn capture_tab_preview(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>,
    ) {
        if self.dormant.contains(&target.id) {
            done(None);
            return;
        }
        let Some(view) = self.views.get(&target.id).filter(|view| {
            view.presentable
                && view
                    .presentation_permit
                    .load(std::sync::atomic::Ordering::Acquire)
        }) else {
            done(None);
            return;
        };
        let navigation = view.navigation.clone();
        let Some((epoch, committed)) =
            navigation
                .committed_snapshot()
                .filter(|(epoch, committed)| {
                    *committed == target.url && Some(epoch.presentation_id()) == target.navigation
                })
        else {
            done(None);
            return;
        };
        #[cfg(target_os = "macos")]
        if target.timing == TabPreviewTiming::AfterLayout
            && !self
                .stages
                .get(&target.window)
                .is_some_and(|stage| stage.has_view(target.id) && stage.wants_visible(target.id))
        {
            done(None);
            return;
        }
        let background = target.timing == TabPreviewTiming::Background;
        #[cfg(target_os = "windows")]
        let checked_url = committed.clone();
        let done: Box<dyn FnOnce(Option<Vec<u8>>) + Send> = Box::new(move |bytes| {
            done(bytes.filter(|_| navigation.matches_committed_snapshot(epoch, &committed)));
        });
        #[cfg(target_os = "windows")]
        if background {
            if self
                .stages
                .get(&target.window)
                .is_some_and(|stage| stage.has_view(target.id))
            {
                crate::platform::imp::tab_preview::capture_background(&view.view, done);
            } else {
                done(None);
            }
            return;
        }
        #[cfg(target_os = "windows")]
        if !self.stages.get(&target.window).is_some_and(|stage| {
            stage.prepare_tab_preview(target.id, target.timing == TabPreviewTiming::BeforeLayout)
        }) || !view
            .presentation_permit
            .load(std::sync::atomic::Ordering::Acquire)
            || !view
                .navigation
                .matches_committed_snapshot(epoch, &checked_url)
        {
            done(None);
            return;
        }
        crate::platform::imp::tab_preview::capture(
            &view.view,
            #[cfg(target_os = "macos")]
            background,
            done,
        );
    }
}
