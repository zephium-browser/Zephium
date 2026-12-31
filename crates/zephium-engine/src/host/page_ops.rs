use std::sync::{atomic::AtomicBool, Arc, Mutex};

use zephium_core::geometry::Rect;
use zephium_core::ids::ItemId;
#[cfg(windows)]
use zephium_core::ports::engine::Partition;
use zephium_core::ports::engine::{
    DocumentReadId, DocumentReadRefusal, DocumentSnapshot, EngineEvent, FindRequest,
    HistoryEntries, HistoryRequestId, PageHtml, ZoomRequestId,
};

use super::scripts::{EXTRACT_HTML_JS, MAX_HTML_CHARS, MAX_HTML_RESULT_BYTES};
use super::{EngineHost, ObservedView};
use crate::navigation_epoch::{NavigationEpoch, NavigationEpochTracker};

type HtmlRead = Result<(String, bool), DocumentReadRefusal>;

#[cfg(windows)]
fn holds_search_store(
    partition: Partition,
    source: Option<(&Partition, &super::EventPermit)>,
    token: &Arc<AtomicBool>,
) -> bool {
    source.is_some_and(|(owner, permit)| *owner == partition && permit.matches_token(token))
}

#[cfg(windows)]
impl crate::WebviewEngine {
    /// Keep a temporary search's store alive before its last page closes.
    pub fn hold_search_store(
        &self,
        from: ItemId,
        id: ItemId,
        partition: Partition,
        ready: impl FnOnce() + Send + 'static,
    ) -> bool {
        if !matches!(partition, Partition::Ephemeral(_))
            || crate::store_allows_extensions(partition)
        {
            return false;
        }
        let Some(token) = crate::lock_retirement_gate(&self.retirement).active_item(from) else {
            return false;
        };
        self.queue_view(id, partition, move |host, active| {
            let current = |host: &EngineHost| {
                let permit = host.views.get(&from).map(|view| &view.event_permit);
                holds_search_store(partition, host.partitions.get(&from).zip(permit), &token)
            };
            if current(host) {
                host.create_view(id, partition, "about:blank", Rect::default(), active);
                if current(host) && host.views.contains_key(&id) {
                    ready();
                }
            }
        })
    }
}

#[cfg(all(windows, feature = "wall-check"))]
fn wall_counts(html: &mut String) -> Option<[u16; 6]> {
    let end = html.as_bytes().iter().take(32).position(|&b| b == b';')?;
    let mut fields = html[..end].strip_prefix("wall/")?.split('/');
    let mut counts = [0; 6];
    for (count, limit) in counts.iter_mut().zip([599, 7, 3, 100, 100, 100]) {
        *count = fields.next()?.parse::<u16>().ok().filter(|n| *n <= limit)?;
    }
    let [status, _, _, images, pending, lazy] = counts;
    if fields.next().is_some()
        || end + 1 == html.len()
        || (1..100).contains(&status)
        || lazy > pending
        || pending > images
    {
        return None;
    }
    html.drain(..=end);
    Some(counts)
}

struct HtmlReply<F: FnOnce(HtmlRead)>(Mutex<Option<F>>);

impl<F: FnOnce(HtmlRead)> HtmlReply<F> {
    fn finish(&self, result: HtmlRead) {
        let done = self
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(done) = done {
            done(result);
        }
    }
}

impl<F: FnOnce(HtmlRead)> Drop for HtmlReply<F> {
    fn drop(&mut self) {
        self.finish(Err(DocumentReadRefusal::CallbackDropped));
    }
}

fn decode_html(result: &str) -> HtmlRead {
    if result.len() > MAX_HTML_RESULT_BYTES {
        return Err(DocumentReadRefusal::Limit);
    }
    if result.is_empty() || result == "null" {
        return Err(DocumentReadRefusal::Empty);
    }
    let value = serde_json::from_str::<String>(result).map_err(|_| DocumentReadRefusal::Invalid)?;
    let (truncated, html) = if let Some(html) = value.strip_prefix('0') {
        (false, html)
    } else if let Some(html) = value.strip_prefix('1') {
        (true, html)
    } else {
        return Err(DocumentReadRefusal::Invalid);
    };
    if html.is_empty() {
        return Err(DocumentReadRefusal::Empty);
    }
    if html.encode_utf16().count() > MAX_HTML_CHARS {
        return Err(DocumentReadRefusal::Limit);
    }
    Ok((html.to_owned(), truncated))
}

fn document_url(
    navigation: &NavigationEpochTracker,
    epoch: NavigationEpoch,
) -> Result<String, DocumentReadRefusal> {
    if navigation.document_replaced(epoch) {
        return Err(DocumentReadRefusal::DocumentChanged);
    }
    navigation
        .committed_snapshot()
        .filter(|(current, _)| *current == epoch)
        .map(|(_, url)| url)
        .ok_or(DocumentReadRefusal::DocumentChanged)
}

fn settled_zoom_scale(previous: f64, requested: f64, succeeded: bool) -> f64 {
    if succeeded {
        requested
    } else {
        previous
    }
}

fn report_find_refusal(
    accepted: bool,
    request: Option<FindRequest>,
    report: impl FnOnce(String, u32, Option<u32>, Option<Rect>),
) {
    if !accepted && let Some(request) = request {
        report(request.query, 0, None, None);
    }
}

#[cfg(target_os = "macos")]
fn saveable_source(read: Option<(String, bool)>) -> Option<String> {
    read.and_then(|(html, truncated)| (!truncated).then_some(html))
}

impl EngineHost {
    #[cfg(target_os = "macos")]
    pub(crate) fn surface_scale(&mut self, id: ItemId, scale: f64) {
        use wry::WebViewExtMacOS;
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        // Who scales a page also draws the edge around it. The page's own
        // would grow and shrink with it.
        crate::platform::macos::bare_page(&view.view.webview());
        if view.surface_scale != scale && view.zoom(scale * view.applied_zoom.get()).is_ok() {
            view.surface_scale = scale;
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn still(&self, id: ItemId, done: Box<dyn FnOnce(Option<crate::Still>) + Send>) {
        use wry::WebViewExtMacOS;
        match self.views.get(&id) {
            Some(view) => crate::platform::macos::still::take(&view.view.webview(), done),
            None => done(None),
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn after_presented(&self, id: ItemId, done: Box<dyn FnOnce() + Send>) {
        use wry::WebViewExtMacOS;
        match self.views.get(&id) {
            Some(view) => {
                crate::platform::macos::still::after_presented(&view.view.webview(), done);
            }
            None => done(),
        }
    }
    pub(crate) fn zoom(&mut self, id: ItemId, scale: f64, request: ZoomRequestId) {
        let Some((permit, applied_scale, succeeded)) = self.views.get_mut(&id).map(|view| {
            #[cfg(target_os = "macos")]
            let native = scale * view.surface_scale;
            #[cfg(not(target_os = "macos"))]
            let native = scale;
            let succeeded = view.zoom(native).is_ok();
            let applied = settled_zoom_scale(view.applied_zoom.get(), scale, succeeded);
            view.applied_zoom.set(applied);
            (view.event_permit.clone(), applied, succeeded)
        }) else {
            return;
        };
        if !succeeded {
            eprintln!("engine: native zoom invocation failed");
        }
        permit.emit(
            &self.sink,
            EngineEvent::ZoomSettled {
                id,
                request,
                applied_scale,
                succeeded,
            },
        );
    }

    /// Reads the view's back/forward list and reports it as
    /// `EngineEvent::HistoryEntries`. A list that cannot be read is reported
    /// empty, so the caller's request never hangs.
    pub(crate) fn history_entries(&self, id: ItemId, request: HistoryRequestId) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let (sink, permit) = (self.sink.clone(), view.event_permit.clone());
        let report = move |session: Option<(Vec<(String, String)>, usize)>| {
            let entries = session
                .map(|(session, current)| HistoryEntries::from_session(&session, current))
                .unwrap_or_default();
            permit.emit(
                &sink,
                EngineEvent::HistoryEntries {
                    id,
                    request,
                    entries,
                },
            );
        };
        let (sink, permit) = (self.sink.clone(), view.event_permit.clone());
        let refused = move || {
            permit.emit(
                &sink,
                EngineEvent::HistoryEntries {
                    id,
                    request,
                    entries: HistoryEntries::default(),
                },
            );
        };
        if !crate::platform::imp::history_session(view, report) {
            refused();
        }
    }

    pub(crate) fn go_to_history_entry(&self, id: ItemId, offset: i32, url: &str) {
        if let Some(view) = self.views.get(&id) {
            view.navigation.release_auth_cleanup();
            if !crate::platform::imp::go_to_history_entry(view, offset, url) {
                eprintln!("engine: history entry is no longer there");
            }
        }
    }

    pub(crate) fn extract_html(&self, id: ItemId) {
        let Some(permit) = self.views.get(&id).map(|view| view.event_permit.clone()) else {
            return;
        };
        let sink = self.sink.clone();
        self.read_html(id, move |read| {
            if let Some((html, truncated)) = read {
                permit.emit(
                    &sink,
                    EngineEvent::HtmlExtracted {
                        id,
                        html,
                        truncated,
                    },
                );
            }
        });
    }

    pub(crate) fn read_document(
        &self,
        id: ItemId,
        read: DocumentReadId,
        token: Arc<AtomicBool>,
        tile_limit: usize,
    ) {
        let sink = self.sink.clone();
        let request_token = token.clone();
        let finish = move |result| {
            sink.emit_for(token, EngineEvent::DocumentRead { id, read, result });
        };
        let Some(view) = self
            .views
            .get(&id)
            .filter(|view| view.event_permit.matches_token(&request_token))
        else {
            return finish(Err(DocumentReadRefusal::NoView));
        };
        let Some(epoch) = view.navigation.current_committed() else {
            return finish(Err(DocumentReadRefusal::NotCommitted));
        };
        if view.navigation.document_replaced(epoch) {
            return finish(Err(DocumentReadRefusal::DocumentChanged));
        }
        let navigation = view.navigation.clone();
        let engine = document_url(&navigation, epoch)
            .ok()
            .and_then(|url| url::Url::parse(&url).ok())
            .and_then(|url| {
                if url.host_str() == Some("html.duckduckgo.com") && url.path() == "/html/" {
                    Some(zephium_core::search::SearchEngine::DuckDuckGo)
                } else {
                    zephium_core::search::SearchEngine::of_results_url(&url)
                }
            });
        Self::evaluate_html(view, epoch, engine, tile_limit, move |read| {
            let result = read.and_then(|(html, truncated)| {
                Ok(DocumentSnapshot {
                    navigation: epoch.presentation_id(),
                    url: document_url(&navigation, epoch)?,
                    html: PageHtml(html),
                    truncated,
                })
            });
            finish(result);
        });
    }

    fn read_html(&self, id: ItemId, done: impl FnOnce(Option<(String, bool)>) + Send + 'static) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Some(epoch) = view.navigation.current_committed() else {
            return;
        };
        Self::evaluate_html(view, epoch, None, 0, move |read| done(read.ok()));
    }

    fn evaluate_html(
        view: &ObservedView,
        epoch: NavigationEpoch,
        engine: Option<zephium_core::search::SearchEngine>,
        tile_limit: usize,
        done: impl FnOnce(HtmlRead) + Send + 'static,
    ) {
        let navigation = view.navigation.clone();
        if navigation.shareable() != Some(epoch) {
            return done(Err(DocumentReadRefusal::DocumentChanged));
        }
        let args = match engine {
            Some(engine) => format!("{MAX_HTML_CHARS},'{}',{tile_limit}", engine.id()),
            None => MAX_HTML_CHARS.to_string(),
        };
        let script = EXTRACT_HTML_JS.replace("__MAX__", &args);
        let done = Arc::new(HtmlReply(Mutex::new(Some(done))));
        let on_result = done.clone();
        #[cfg(all(windows, feature = "wall-check"))]
        let requested = std::time::Instant::now();
        let started = view.evaluate_script_with_callback(&script, move |result| {
            let read = if navigation.shareable() == Some(epoch) {
                decode_html(&result)
            } else {
                Err(DocumentReadRefusal::DocumentChanged)
            };
            #[cfg(all(windows, feature = "wall-check"))]
            let read = read.map(|(mut html, truncated)| {
                if tile_limit == 6 && engine.is_some()
                    && let Some([status, flags, state, images, pending, lazy]) = wall_counts(&mut html)
                {
                    let grid = ["skipped", "exception", "missing", "found"][state as usize];
                    let question = html == "<main><p>Before you continue</p></main>";
                    eprintln!(
                        "SEEN wall step=dom source=hidden status={status} count={images} ms={} hidden={} sized={} complete={} grid={grid} pending={pending} lazy={lazy} question={question}",
                        requested.elapsed().as_millis(), flags & 1 != 0, flags & 2 != 0, flags & 4 != 0
                    );
                }
                (html, truncated)
            });
            on_result.finish(read);
        });
        if started.is_err() {
            done.finish(Err(DocumentReadRefusal::Evaluation));
        }
    }

    /// Saves the page through the platform's own Save As. On macOS the page's
    /// source is read first, so the panel can offer it beside the web
    /// archive; a page that gives none still saves as an archive.
    pub(crate) fn save_page(&self, id: ItemId) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        #[cfg(target_os = "macos")]
        {
            // The source is read beside the archive, which takes longer; the
            // panel offers it if it has arrived by then.
            let source = std::sync::Arc::new(std::sync::Mutex::new(None));
            let slot = source.clone();
            self.read_html(id, move |read| {
                if let Ok(mut slot) = slot.lock() {
                    *slot = saveable_source(read);
                }
            });
            let page = crate::platform::imp::native_webview(view);
            let permit = view.event_permit.clone();
            let navigation = view.navigation.clone();
            let Some(epoch) = navigation.current_committed() else {
                return;
            };
            let valid = move || {
                permit.active_token().is_some() && navigation.current_committed() == Some(epoch)
            };
            if !crate::platform::macos::page_save::save_page(page, source, valid) {
                eprintln!("engine: Save As is unavailable here");
            }
        }
        #[cfg(target_os = "windows")]
        if let Err(error) = {
            use wry::WebViewExtWindows;
            view.show_save_as()
        } {
            eprintln!("engine: Save As is unavailable: {error}");
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        let _ = view;
    }

    /// Run-owned agent pages are never in `views`, so they never get the
    /// panel.
    #[cfg(target_os = "macos")]
    pub(crate) fn autofill_password(&self, id: ItemId) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        // A password filled into a page that is not encrypted crosses the
        // network readable: the person is asked first. The page judged is the
        // one on screen, which a provisional load has not replaced yet; one
        // that can't be read counts as unencrypted.
        let Some((epoch, resident)) = view.navigation.resident_document_snapshot() else {
            return;
        };
        view.insecure_autofill.set(None);
        if resident_unencrypted(&resident) {
            view.insecure_autofill.set(Some(epoch));
            view.event_permit
                .emit(&self.sink, EngineEvent::InsecureAutofillRequested { id });
            return;
        }
        let page = crate::platform::imp::native_webview(view);
        if !crate::platform::macos::autofill::show_passwords(&page) {
            eprintln!("engine: AutoFill has no focused field here");
        }
    }

    /// The key in a sign-in field was pressed. A profile that keeps
    /// passwords looks among its own first.
    #[cfg(target_os = "macos")]
    pub(crate) fn passwords_requested(&self, id: ItemId) {
        match self.views.get(&id) {
            Some(view) if view.sign_in.is_some() => view
                .event_permit
                .emit(&self.sink, EngineEvent::PasswordsRequested { id }),
            _ => self.autofill_password(id),
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn sign_in_message(
        &self,
        id: ItemId,
        message: crate::platform::sign_in::SignInMessage,
    ) {
        use crate::platform::sign_in::SignInMessage;
        // Only views in `views` answer: agent pages never do.
        let Some(view) = self.views.get(&id) else {
            return;
        };
        #[cfg(windows)]
        if !self.windows_extensions.autofill(view.cleanup_profile)[0] {
            return;
        }
        let event = match message {
            SignInMessage::Sent(sign_in) => EngineEvent::SignInSent { id, sign_in },
            SignInMessage::Gone => EngineEvent::SignInGone { id },
        };
        view.event_permit.emit(&self.sink, event);
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn fill_sign_in(
        &self,
        id: ItemId,
        document: zephium_core::ports::engine::NavigationPresentationId,
        sign_in: &zephium_core::sign_in::SignIn,
        done: impl Fn(bool) + 'static,
    ) {
        let Some(view) = self.views.get(&id) else {
            return done(false);
        };
        let Some(forms) = &view.sign_in else {
            return done(false);
        };
        if !view.navigation.protect_password(document) {
            return done(false);
        }
        #[cfg(feature = "agentic-browser")]
        crate::page_reader::forget(id);
        self.focus_page(id);
        // Focusing a native view can synchronously re-enter navigation.
        if !view.navigation.protect_password(document) {
            return done(false);
        }
        forms.fill(sign_in, done)
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn sign_in_stays(&self, id: ItemId, done: impl Fn(bool) + 'static) {
        match self.views.get(&id).and_then(|view| view.sign_in.as_ref()) {
            Some(forms) => forms.stays(done),
            None => done(true),
        }
    }

    /// The person chose to fill a page that is not encrypted. Answering the
    /// card took the keyboard; the page gets it back, with the field it had.
    #[cfg(target_os = "macos")]
    pub(crate) fn autofill_insecure_password(&self, id: ItemId) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        // Only the document the warning was shown for: by now the tab may
        // have moved on to another page that was never asked about.
        let asked = view.insecure_autofill.take();
        if !fills_the_page_asked_about(asked, &view.navigation) {
            return;
        }
        let page = crate::platform::imp::native_webview(view);
        if let Some(window) = page.window() {
            window.makeFirstResponder(Some(&page));
        }
        if !crate::platform::macos::autofill::show_passwords(&page) {
            eprintln!("engine: AutoFill has no focused field here");
        }
    }

    /// Gives the page the keyboard inside the window that shows it. False
    /// when it is in no window yet.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn focus_page(&self, id: ItemId) -> bool {
        let Some(view) = self.views.get(&id) else {
            return false;
        };
        #[cfg(target_os = "macos")]
        {
            let page = crate::platform::imp::native_webview(view);
            // A page that has not drawn yet is hidden and would refuse, and the
            // window asks nobody twice. What it lies in takes it for now.
            page.window().is_some_and(|window| {
                page.isHiddenOrHasHiddenAncestor() || window.makeFirstResponder(Some(&page))
            })
        }
        #[cfg(target_os = "windows")]
        {
            use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
            use wry::WebViewExtWindows;
            // SAFETY: the controller belongs to this live view and this runs
            // on its UI thread.
            unsafe {
                view.view
                    .controller()
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
            }
            .is_ok()
        }
    }

    /// One step of finding text in `id`. Results travel the view's own event
    /// permit, so a result from a view since replaced is never delivered.
    pub(crate) fn find(&mut self, id: ItemId, request: Option<FindRequest>) {
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        let sink = self.sink.clone();
        let permit = view.event_permit.clone();
        let report = move || -> crate::platform::imp::FindReport {
            Box::new(move |query, matches, active, at| {
                permit.emit(
                    &sink,
                    EngineEvent::FindResult {
                        id,
                        query,
                        matches,
                        active,
                        at,
                    },
                );
            })
        };
        #[cfg(target_os = "macos")]
        let native = {
            use wry::WebViewExtMacOS;
            view.view.webview()
        };
        #[cfg(target_os = "windows")]
        let native = {
            use wry::WebViewExtWindows;
            view.view.webview()
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        let native = {
            use wry::WebViewExtUnix;
            view.view.webview()
        };
        let accepted =
            crate::platform::imp::find(&native, &mut view.find, request.as_ref(), report.clone());
        if !accepted {
            eprintln!("engine: find is unavailable in this web engine");
        }
        report_find_refusal(accepted, request, report());
    }

    pub(crate) fn print(&self, id: ItemId) {
        let Some(view) = self.views.get(&id).filter(|v| {
            v.event_permit.active_token().is_some()
                && v.presentation_permit
                    .load(std::sync::atomic::Ordering::Acquire)
                && v.download_surface_intent
                    .load(std::sync::atomic::Ordering::Acquire)
        }) else {
            return;
        };
        #[cfg(windows)]
        {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_16, COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM,
            };
            use windows_core::Interface;
            use wry::WebViewExtWindows;
            // SAFETY: the live controller belongs to this UI thread. Always show a dialog.
            let _ = view
                .webview()
                .cast::<ICoreWebView2_16>()
                .and_then(|core| unsafe {
                    core.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM)
                });
        }
        #[cfg(not(windows))]
        let _ = view.print();
    }

    pub(crate) fn open_devtools(&self, id: ItemId) {
        if let Some(view) = self.views.get(&id) {
            view.open_devtools();
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn a_search_keeps_only_the_store_of_the_page_that_answered() {
        use crate::host::EventPermit;
        use zephium_core::ids::ProfileId;

        let own = Partition::Ephemeral(ProfileId::generate());
        let other = Partition::Ephemeral(ProfileId::generate());
        let token = Arc::new(AtomicBool::new(true));
        let permit = EventPermit::bound(&token);
        let page = Some((&own, &permit));
        assert!(holds_search_store(own, page, &token));
        assert!(!holds_search_store(other, page, &token));
        assert!(!holds_search_store(own, None, &token));
        let replacement = Arc::new(AtomicBool::new(true));
        assert!(!holds_search_store(own, page, &replacement));
        permit.revoke();
        assert!(!holds_search_store(own, page, &token));
    }

    #[test]
    fn html_evaluation_settles_once_when_the_native_callback_is_dropped() {
        let mut answers = Vec::new();
        {
            let evaluation = Arc::new(HtmlReply(Mutex::new(Some(|answer| answers.push(answer)))));
            let callback = evaluation.clone();
            drop(evaluation);
            drop(callback);
        }
        assert_eq!(answers, [Err(DocumentReadRefusal::CallbackDropped)]);

        let mut answers = Vec::new();
        {
            let evaluation = HtmlReply(Mutex::new(Some(|answer| answers.push(answer))));
            evaluation.finish(Err(DocumentReadRefusal::Evaluation));
            evaluation.finish(Ok(("late".into(), false)));
        }
        assert_eq!(answers, [Err(DocumentReadRefusal::Evaluation)]);
    }

    #[cfg(all(windows, feature = "wall-check"))]
    #[test]
    fn wall_check_accepts_only_bounded_counts() {
        let mut html = "wall/403/7/2/12/4/3;<main></main>".to_owned();
        assert_eq!(wall_counts(&mut html), Some([403, 7, 2, 12, 4, 3]));
        assert_eq!(html, "<main></main>");
        for bad in [
            "wall/200/7/4/1/1/0;<main>",
            "wall/200/7/2/1/1/2;<main>",
            "wall/200/7/2/1/1/text;<main>",
            "wall/200/7/2/1/1/1/0;<main>",
            "wall/200/7/2/1/1/1;",
        ] {
            assert_eq!(wall_counts(&mut bad.to_owned()), None);
        }
    }

    #[test]
    fn html_evaluation_checks_the_envelope_and_extractor_limits() {
        assert_eq!(decode_html("null"), Err(DocumentReadRefusal::Empty));
        assert_eq!(decode_html("\"0\""), Err(DocumentReadRefusal::Empty));
        assert_eq!(
            decode_html("\"not-markup\""),
            Err(DocumentReadRefusal::Invalid)
        );
        assert_eq!(
            decode_html(&" ".repeat(MAX_HTML_RESULT_BYTES + 1)),
            Err(DocumentReadRefusal::Limit)
        );
        let html = "x".repeat(MAX_HTML_CHARS);
        assert_eq!(
            decode_html(&format!("\"1{html}\"")),
            Ok((html.clone(), true))
        );
        assert_eq!(
            decode_html(&format!("\"1{html}x\"")),
            Err(DocumentReadRefusal::Limit)
        );
    }

    #[test]
    fn document_read_joins_the_epoch_and_uses_the_latest_same_document_url() {
        use wry::{NavigationEvent, NavigationEventPhase, NavigationId};

        let navigation = NavigationEpochTracker::new();
        let initial = "https://duckduckgo.com/?q=acme";
        let updated = "https://duckduckgo.com/?q=acme&t=zephium";
        let epoch = navigation.begin(initial).unwrap();
        for phase in [
            NavigationEventPhase::Started,
            NavigationEventPhase::Committed,
        ] {
            navigation.observe_navigation(&NavigationEvent {
                id: NavigationId::from_raw(1),
                phase,
                url: initial.into(),
            });
        }
        assert!(navigation.observe_source(epoch, updated));
        assert_eq!(document_url(&navigation, epoch).as_deref(), Ok(updated));
        assert!(navigation.mark_document_replaced(epoch));
        assert_eq!(
            document_url(&navigation, epoch),
            Err(DocumentReadRefusal::DocumentChanged)
        );
        assert!(navigation
            .begin("https://duckduckgo.com/?q=other")
            .is_some());
        assert_eq!(
            document_url(&navigation, epoch),
            Err(DocumentReadRefusal::DocumentChanged)
        );
    }

    #[test]
    fn refused_find_reports_no_results_but_accepted_find_waits_for_native() {
        for accepted in [false, true] {
            let mut results = Vec::new();
            super::report_find_refusal(
                accepted,
                Some(FindRequest {
                    query: "needle".into(),
                    forward: true,
                }),
                |query, matches, active, _| results.push((query, matches, active)),
            );
            assert_eq!(
                results,
                if accepted {
                    vec![]
                } else {
                    vec![("needle".into(), 0, None)]
                }
            );
            super::report_find_refusal(false, None, |_, _, _, _| {
                panic!("closing find has no result")
            });
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn truncated_html_is_not_offered_for_saving() {
        assert_eq!(super::saveable_source(Some(("prefix".into(), true))), None);
        assert_eq!(super::saveable_source(None), None);
        assert_eq!(
            super::saveable_source(Some(("complete".into(), false))),
            Some("complete".into())
        );
    }

    use super::*;

    #[test]
    fn autofill_reaches_only_a_tabs_own_view() {
        let source = include_str!("page_ops.rs");
        let body = source
            .split_once("pub(crate) fn autofill_password(")
            .unwrap()
            .1
            .split_once("\n    }\n")
            .unwrap()
            .0;
        assert!(body.contains("self.views.get(&id)"));
        for agent in ["agent", "work_resources", "Work"] {
            assert!(!body.contains(agent), "{agent}");
        }
    }

    #[test]
    fn zoom_settlement_keeps_the_last_proven_native_scale_on_failure() {
        assert_eq!(settled_zoom_scale(1.0, 1.25, true), 1.25);
        assert_eq!(settled_zoom_scale(1.25, 1.5, false), 1.25);
    }
}

/// An approved AutoFill warning fills only while the document it was shown
/// for is still the one on screen.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn fills_the_page_asked_about(
    asked: Option<crate::navigation_epoch::NavigationEpoch>,
    navigation: &crate::navigation_epoch::NavigationEpochTracker,
) -> bool {
    asked.is_some()
        && navigation
            .resident_document_snapshot()
            .map(|(epoch, _)| epoch)
            == asked
}

/// Whether the page at `url` crosses the network unencrypted; an address
/// that can't be read is treated as if it did.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn resident_unencrypted(url: &str) -> bool {
    url::Url::parse(url).map_or(true, |url| {
        zephium_core::certificates::crosses_network_unencrypted(&url)
    })
}

#[cfg(test)]
mod autofill_tests {
    use super::resident_unencrypted;

    #[test]
    fn an_approval_fills_only_the_document_it_was_asked_about() {
        use crate::navigation_epoch::NavigationEpochTracker;
        use wry::{NavigationEvent, NavigationEventPhase, NavigationId};
        let event = |id: u64, phase, url: &str| NavigationEvent {
            id: NavigationId::from_raw(id),
            phase,
            url: url.to_owned(),
        };
        let navigation = NavigationEpochTracker::new();
        navigation.begin("http://shop.example/login").unwrap();
        for phase in [
            NavigationEventPhase::Started,
            NavigationEventPhase::Committed,
        ] {
            navigation.observe_navigation(&event(1, phase, "http://shop.example/login"));
        }
        let asked = navigation
            .resident_document_snapshot()
            .map(|(epoch, _)| epoch);
        assert!(super::fills_the_page_asked_about(asked, &navigation));
        assert!(!super::fills_the_page_asked_about(None, &navigation));
        // Another page commits before the approval lands.
        navigation.begin("http://other.example/").unwrap();
        for phase in [
            NavigationEventPhase::Started,
            NavigationEventPhase::Committed,
        ] {
            navigation.observe_navigation(&event(2, phase, "http://other.example/"));
        }
        assert!(!super::fills_the_page_asked_about(asked, &navigation));
    }

    #[test]
    fn autofill_asks_first_on_plain_http_and_on_an_address_it_cannot_read() {
        assert!(resident_unencrypted("http://shop.example/login"));
        assert!(resident_unencrypted("not a url"));
        assert!(!resident_unencrypted("https://shop.example/login"));
        assert!(!resident_unencrypted("http://router.lan/"));
    }
}
