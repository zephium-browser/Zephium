use super::*;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::ports::engine::TabPreviewTiming;
use zephium_core::ports::engine::{NavigationPresentationId, PageFrameRead, TabPreviewTarget};

/// Where the page is scrolled, or -1 when a consent banner, a modal dialog or
/// a human check covers it: a frame taken then would picture the overlay.
const PAGE_FRAME_SCRIPT: &str = include_str!("page_frame.js");

/// The page script's answer: a scroll, or the overlay's -1.
pub(crate) fn page_frame_read(value: Option<i32>) -> PageFrameRead {
    match value {
        Some(-1) => PageFrameRead {
            scroll: None,
            veiled: true,
        },
        Some(scroll) if scroll >= 0 => PageFrameRead {
            scroll: Some(scroll),
            veiled: false,
        },
        _ => PageFrameRead::default(),
    }
}

impl crate::WebviewEngine {
    /// One offscreen frame, bound to the exact document that reported the tiles.
    pub fn results_frame(
        &self,
        id: ItemId,
        url: String,
        navigation: NavigationPresentationId,
        viewport: [u32; 2],
        done: impl FnOnce(Option<Vec<u8>>) + Send + 'static,
    ) {
        let _ = self.run_for_active_item_with_token(id, move |host, token| {
            let Some(view) = host
                .views
                .get(&id)
                .filter(|v| v.event_permit.matches_token(&token))
            else {
                return done(None);
            };
            let nav = view.navigation.clone();
            let Some(epoch) = nav.shareable().filter(|e| {
                e.presentation_id() == navigation && nav.matches_committed_snapshot(*e, &url)
            }) else {
                return done(None);
            };
            let done = Box::new(move |bytes: Option<Vec<u8>>| {
                done(bytes.filter(|_| {
                    token.load(std::sync::atomic::Ordering::Acquire)
                        && nav.shareable() == Some(epoch)
                        && nav.matches_committed_snapshot(epoch, &url)
                }));
            });
            crate::platform::imp::tab_preview::capture_results(&view.view, viewport, done);
        });
    }
}

impl EngineHost {
    pub(crate) fn read_page_frame(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(PageFrameRead) + Send>,
    ) {
        self.read_scroll(target, PAGE_FRAME_SCRIPT, move |read, _| {
            done(page_frame_read(read))
        })
    }

    pub(crate) fn read_position(
        &self,
        target: TabPreviewTarget,
        done: Box<dyn FnOnce(Option<zephium_core::product::PagePosition>) + Send>,
    ) {
        self.read_scroll(
            target,
            "Math.min(2147483647, Math.max(0, Math.round(window.scrollY)))",
            move |read, zoom| {
                done(
                    read.filter(|y| *y >= 0)
                        .map(|scroll| zephium_core::product::PagePosition {
                            scroll,
                            zoom_percent: zephium_core::zoom::percent(zoom),
                        }),
                )
            },
        )
    }

    fn read_scroll(
        &self,
        target: TabPreviewTarget,
        script: &str,
        done: impl FnOnce(Option<i32>, f64) + Send + 'static,
    ) {
        let Some(view) = self.views.get(&target.id) else {
            return done(None, 1.);
        };
        let zoom = view.applied_zoom.get();
        let nav = view.navigation.clone();
        let Some((epoch, url)) = nav.committed_snapshot().filter(|(epoch, url)| {
            *url == target.url && Some(epoch.presentation_id()) == target.navigation
        }) else {
            return done(None, 1.);
        };
        let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
        let reply = done.clone();
        let result = view.evaluate_script_with_callback(script, move |value| {
            if let Some(done) = reply
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
            {
                let read = value
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|_| nav.matches_committed_snapshot(epoch, &url));
                done(read, zoom);
            }
        });
        if result.is_err()
            && let Some(done) = done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
        {
            done(None, 1.);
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
            && let Ok(expected) = serde_json::to_string(url)
        {
            let _ = view.evaluate_script(&format!(
                "(() => {{
                    const restore = () => {{
                        if (location.href === {expected}) window.scrollTo({{top:{scroll}, behavior:'instant'}});
                    }};
                    if (document.readyState === 'loading') {{
                        document.addEventListener('DOMContentLoaded', restore, {{once:true}});
                    }} else restore();
                }})()"
            ));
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
                    navigation.shareable() == Some(*epoch)
                        && *committed == target.url
                        && Some(epoch.presentation_id()) == target.navigation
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
            done(bytes.filter(|_| {
                navigation.shareable() == Some(epoch)
                    && navigation.matches_committed_snapshot(epoch, &committed)
            }));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_covered_page_reads_as_veiled_and_a_scroll_as_its_place() {
        assert_eq!(
            page_frame_read(Some(-1)),
            PageFrameRead {
                scroll: None,
                veiled: true
            }
        );
        assert_eq!(
            page_frame_read(Some(320)),
            PageFrameRead {
                scroll: Some(320),
                veiled: false
            }
        );
        for unknown in [None, Some(-7)] {
            assert_eq!(page_frame_read(unknown), PageFrameRead::default());
        }
    }

    #[test]
    fn the_page_script_answers_with_a_number_only() {
        assert!(PAGE_FRAME_SCRIPT.contains("return -1"));
        assert!(PAGE_FRAME_SCRIPT.contains("onetrust"));
        assert!(!PAGE_FRAME_SCRIPT.contains("return \""));
    }
}
