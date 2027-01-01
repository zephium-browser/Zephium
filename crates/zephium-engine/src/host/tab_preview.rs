use super::*;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::ports::engine::TabPreviewTiming;
use zephium_core::ports::engine::{
    DocumentReadId, NativeDispatch, NavigationPresentationId, PageFrameRead, TabPreviewTarget,
};

/// Where the page is scrolled, or -1 when a consent banner, a modal dialog or
/// a human check covers it: a frame taken then would picture the overlay.
const PAGE_FRAME_SCRIPT: &str = include_str!("page_frame.js");
const PAGE_PICTURE_SCRIPT: &str = include_str!("page_picture.js");

#[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
thread_local! {
    static OMIT_PREVIEWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a page says of one of its own pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePicture {
    /// It has none at that address, or cannot show it.
    Missing,
    Coming,
    /// It lies before everything else. How wide and high the view is, and the
    /// left, top, right and bottom of the picture in it.
    Before([u32; 6]),
}

/// The page's answer is its own, and nothing of it is taken but numbers.
fn page_picture_read(value: &str) -> PagePicture {
    if let Ok(place) = serde_json::from_str(value) {
        return PagePicture::Before(place);
    }
    match serde_json::from_str::<i32>(value) {
        Ok(0) => PagePicture::Coming,
        _ => PagePicture::Missing,
    }
}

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

/// CSS pixels relative to the unscrolled results viewport.
#[derive(Clone, Copy)]
pub struct ResultsRegion {
    pub viewport: [u32; 2],
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl ResultsRegion {
    pub const MAX_PIXELS: u32 = 1_600_000;

    fn valid(self) -> bool {
        let [w, h] = self.viewport;
        (1..=4096).contains(&w)
            && (1..=4096).contains(&h)
            && self.width > 0
            && self.height > 0
            && self.x.saturating_add(self.width) <= w
            && self.y.saturating_add(self.height) <= h
    }

    #[cfg(any(test, target_os = "macos", feature = "agentic-browser"))]
    pub(crate) fn scale(self) -> f64 {
        // Leave room for rounding on both backing axes.
        let area = f64::from(self.width * self.height);
        (f64::from(Self::MAX_PIXELS - 5000) / area)
            .sqrt()
            .min(2398. / f64::from(self.width.max(self.height)))
            .min(2.)
    }
}

pub enum ResultsFrame {
    Rgba {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
    Jpeg(Vec<u8>),
}

impl crate::WebviewEngine {
    #[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
    pub fn measure_without_previews(&self, omit: bool) {
        OMIT_PREVIEWS.set(omit);
    }

    /// Only the throwaway results view may hide decorations for capture.
    pub fn read_hidden_results(
        &self,
        id: ItemId,
        read: DocumentReadId,
        tile_limit: usize,
    ) -> NativeDispatch {
        self.run_for_active_item_with_token(id, move |h, token| {
            h.read_document(id, read, token, tile_limit)
        })
    }

    /// Brings one of `pictures`, the page's own, before everything else on it.
    /// Only a page that nobody looks at and that is thrown away after this
    /// may be rearranged so.
    pub fn page_picture(
        &self,
        id: ItemId,
        (url, navigation): (String, NavigationPresentationId),
        pictures: std::sync::Arc<[String]>,
        at: usize,
        side: u32,
        done: impl FnOnce(PagePicture) + Send + 'static,
    ) {
        const MOST: usize = 64;
        const LONGEST: usize = 4096;
        if pictures.len() > MOST || pictures.iter().any(|url| url.len() > LONGEST) {
            return done(PagePicture::Missing);
        }
        let _ = self.run_for_active_item_with_token(id, move |host, token| {
            let is_looked_at = host.stages.values().any(|stage| stage.has_view(id));
            let view = host.views.get(&id).filter(|view| {
                !is_looked_at
                    && view.event_permit.matches_token(&token)
                    && view
                        .navigation
                        .committed_snapshot()
                        .is_some_and(|(e, u)| e.presentation_id() == navigation && u == url)
            });
            let list = serde_json::to_string(&*pictures);
            let (Some(view), Ok(list)) = (view, list) else {
                return done(PagePicture::Missing);
            };
            let script = format!("{}({list},{at},{side})", PAGE_PICTURE_SCRIPT.trim_end());
            // One that is never answered drops `done`, which says so too.
            let done = std::sync::Mutex::new(Some(done));
            let _ = view.evaluate_script_with_callback(&script, move |value| {
                let done = done.lock().ok().and_then(|mut done| done.take());
                if let Some(done) = done {
                    done(page_picture_read(&value));
                }
            });
        });
    }

    /// One offscreen frame, bound to the exact document that reported the tiles.
    pub fn results_frame(
        &self,
        id: ItemId,
        url: String,
        navigation: NavigationPresentationId,
        region: ResultsRegion,
        done: impl FnOnce(Option<ResultsFrame>) + Send + 'static,
    ) {
        if !region.valid() {
            return done(None);
        }
        let _ = self.run_for_active_item_with_token(id, move |host, token| {
            #[cfg(windows)]
            if host.stages.values().any(|stage| stage.has_view(id)) {
                return done(None);
            }
            let Some(view) = host
                .views
                .get_mut(&id)
                .filter(|v| v.event_permit.matches_token(&token))
            else {
                return done(None);
            };
            #[cfg(windows)]
            if view.results_capture.as_ref().is_some_and(|c| c.is_open()) {
                return done(None);
            }
            let nav = view.navigation.clone();
            let Some(epoch) = nav.shareable().filter(|e| {
                e.presentation_id() == navigation && nav.matches_committed_snapshot(*e, &url)
            }) else {
                return done(None);
            };
            let done = Box::new(move |bytes: Option<ResultsFrame>| {
                done(bytes.filter(|_| {
                    token.load(std::sync::atomic::Ordering::Acquire)
                        && nav.shareable() == Some(epoch)
                        && nav.matches_committed_snapshot(epoch, &url)
                }));
            });
            #[cfg(windows)]
            {
                view.results_capture =
                    crate::platform::imp::tab_preview::capture_results(&view.view, region, done);
                #[cfg(all(debug_assertions, feature = "measure"))]
                if view.results_capture.is_some() {
                    view.last_show.set(Some("results-picture"));
                }
            }
            #[cfg(not(windows))]
            crate::platform::imp::tab_preview::capture_results(&view.view, region, done);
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
        if let Some(view) = self
            .views
            .get(&target.id)
            .filter(|v| v.event_permit.document.is_some())
        {
            return done(
                view.navigation
                    .committed_snapshot()
                    .filter(|(epoch, url)| {
                        *url == target.url && Some(epoch.presentation_id()) == target.navigation
                    })
                    .map(|_| zephium_core::product::PagePosition {
                        scroll: 0,
                        zoom_percent: zephium_core::zoom::percent(view.applied_zoom.get()),
                    }),
            );
        }
        // A leave read can land partway through a gesture. Let its next
        // movement invalidate that sample even before the gesture ends.
        if let Some(view) = self.views.get(&target.id) {
            view.position_read.set(true);
        }
        self.read_scroll(
            target,
            "window.__zephiumScroll?.(true) ?? Math.min(2147483647, Math.max(0, Math.round(window.scrollY)))",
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
        #[cfg(windows)]
        if view.preview.sleeping() {
            // A late sample would describe a different visit to the page.
            return done(None, 1.);
        }
        let zoom = view.applied_zoom.get();
        let nav = view.navigation.clone();
        let Some((epoch, url)) = nav.committed_snapshot().filter(|(epoch, url)| {
            *url == target.url && Some(epoch.presentation_id()) == target.navigation
        }) else {
            return done(None, 1.);
        };
        let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
        let reply = done.clone();
        #[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
        view.preview.trace.write("Script.Scroll");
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
        self.page_picture(target, false, done);
    }

    pub(crate) fn page_picture(
        &self,
        target: TabPreviewTarget,
        screen: bool,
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
        #[cfg(all(windows, feature = "agentic-browser"))]
        if target.timing != TabPreviewTiming::Background && view.preview.picture_in_flight() {
            use std::rc::Rc;
            // A thumbnail cannot supply screen pixels. Wait once, then check
            // the same view and document again before preparing the stage.
            // Dropping the request also answers a refused host dispatch.
            let id = target.id;
            let owner = Rc::downgrade(&view.preview);
            let request = crate::TabPreviewRequest(std::sync::Mutex::new(Some((target, done))));
            view.preview.after_picture(screen, move || {
                super::dispatch::best_effort_with(move |host| {
                    if let Some(view) = host.views.get(&id)
                        && owner.ptr_eq(&Rc::downgrade(&view.preview))
                        && !view.preview.picture_in_flight()
                        && let Some((target, done)) = request.take()
                    {
                        host.page_picture(target, screen, done);
                    }
                });
            });
            return;
        }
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
        #[cfg(target_os = "windows")]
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
                .is_some_and(|stage| stage.prepare_tab_preview(target.id, false))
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
        #[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
        if !screen && OMIT_PREVIEWS.get() {
            done(None);
            return;
        }
        crate::platform::imp::tab_preview::capture(
            &view.view,
            #[cfg(target_os = "macos")]
            target.timing,
            screen,
            done,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_are_taken_from_what_a_page_says_of_its_picture() {
        let place = PagePicture::Before([1200, 900, 0, 0, 600, 450]);
        for (value, want) in [
            ("[1200,900,0,0,600,450]", place),
            ("0", PagePicture::Coming),
            ("-1", PagePicture::Missing),
            ("[1200,900,-4,0,600,450]", PagePicture::Missing),
            ("[1200,900,0,0,600]", PagePicture::Missing),
            ("\"0\"", PagePicture::Missing),
            ("", PagePicture::Missing),
        ] {
            assert_eq!(page_picture_read(value), want, "{value}");
        }
    }

    #[test]
    fn tile_frames_fit_the_backing_pixel_budget_even_after_rounding() {
        let mut region = ResultsRegion {
            viewport: [1200, 900],
            x: 0,
            y: 0,
            width: 800,
            height: 360,
        };
        assert_eq!(region.scale(), 2.);
        for (w, h) in [(1200, 900), (1200, 200), (1199, 333)] {
            region.width = w;
            region.height = h;
            let pixels = |n| (f64::from(n) * region.scale()).ceil() as u32;
            assert!(pixels(w) * pixels(h) <= ResultsRegion::MAX_PIXELS);
        }
        region.x = u32::MAX;
        assert!(!region.valid());
    }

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
