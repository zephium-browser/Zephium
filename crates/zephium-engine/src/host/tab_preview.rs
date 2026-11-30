use super::*;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::ports::engine::TabPreviewTiming;
use zephium_core::ports::engine::{NavigationPresentationId, TabPreviewTarget};

impl EngineHost {
    pub(crate) fn read_map_scroll(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(Option<i32>) + Send>,
    ) {
        let Some(view) = self.views.get(&target.id) else {
            return done(None);
        };
        let nav = view.navigation.clone();
        let Some((epoch, url)) = nav.committed_snapshot().filter(|(epoch, url)| {
            *url == target.url && Some(epoch.presentation_id()) == target.navigation
        }) else {
            return done(None);
        };
        let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
        let reply = done.clone();
        let result =
            view.evaluate_script_with_callback("Math.round(window.scrollY)", move |value| {
                if let Some(done) = reply
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
                {
                    done(
                        value
                            .parse::<i32>()
                            .ok()
                            .filter(|_| nav.matches_committed_snapshot(epoch, &url)),
                    );
                }
            });
        if result.is_err() {
            if let Some(done) = done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                done(None);
            }
        }
    }

    pub(crate) fn restore_map_scroll(
        &self,
        id: ItemId,
        url: &str,
        navigation: NavigationPresentationId,
        scroll: i32,
    ) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        if view
            .navigation
            .committed_snapshot()
            .is_some_and(|(e, u)| e.presentation_id() == navigation && u == url)
        {
            if let Ok(expected) = serde_json::to_string(url) {
                let _=view.evaluate_script(&format!("if(location.href==={expected})window.scrollTo({{top:{scroll},behavior:'instant'}})"));
            }
        }
    }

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
                crate::platform::imp::tab_preview::capture_background(
                    &view.view,
                    target.scroll_y.max(0),
                    done,
                );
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
