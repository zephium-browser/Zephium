use super::*;
use std::{cell::RefCell, rc::Weak};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, ScriptDialogOpeningEventHandler};
use windows_core::{PCWSTR, PWSTR};

type Answer = Box<dyn FnOnce(bool)>;

// The panel owns the deferrals. The WebView2 handler keeps only a weak
// reference so the event arguments cannot keep their own view alive.
#[derive(Default)]
struct Location {
    pending: RefCell<Weak<Question>>,
}

impl Drop for Location {
    fn drop(&mut self) {
        if let Some(question) = self.pending.get_mut().upgrade() {
            question.finish(false);
        }
    }
}

struct Question {
    origin: PageOrigin,
    valid: Box<dyn Fn() -> bool>,
    answers: RefCell<Vec<Answer>>,
}

impl Question {
    fn current(&self) -> bool {
        !self.answers.borrow().is_empty() && (self.valid)()
    }

    fn finish(&self, allow: bool) {
        // Complete can re-enter the event handler. Retire the entire group first.
        for answer in self.answers.take() {
            answer(allow);
        }
    }
}

impl Location {
    fn ask(
        &self,
        panels: &Panels,
        uri: Option<&str>,
        foreground: impl Fn() -> bool + 'static,
        answer: Answer,
    ) {
        let origin = uri.and_then(|uri| location_origin(&panels.navigation, uri));
        let waiting = self.pending.borrow().upgrade();
        if let Some(question) = waiting {
            // Reparenting temporarily leaves the controller without a foreground
            // owner. A repeat inherits the original question and its deadline.
            if origin.as_ref() == Some(&question.origin)
                && question.current()
                && question.answers.borrow().len() < 32
            {
                question.answers.borrow_mut().push(answer);
            } else {
                question.finish(false);
                answer(false);
            }
            return;
        }
        let (Some(origin), Some(valid)) = (origin, panels.validity()) else {
            return answer(false);
        };
        let navigation = panels.navigation.clone();
        let site = origin.clone();
        let question = Rc::new(Question {
            origin: origin.clone(),
            valid: Box::new(move || {
                valid()
                    && super::super::construction::committed_origin(&navigation).as_ref()
                        == Some(&site)
            }),
            answers: RefCell::new(vec![answer]),
        });
        *self.pending.borrow_mut() = Rc::downgrade(&question);
        if !foreground() || !question.current() {
            return question.finish(false);
        }
        let check = question.clone();
        (panels.handler)(PanelRequest {
            item: panels.item.get(),
            panel: Panel::Location { origin },
            valid: Box::new(move || check.current()),
            done: Some(Box::new(move |reply| {
                let allow = matches!(reply, Reply::Accept) && foreground() && question.current();
                question.finish(allow);
            })),
        });
    }
}

pub(in crate::host) fn location(
    panels: Panels,
) -> impl Fn(ICoreWebView2PermissionRequestedEventArgs) -> windows_core::Result<()> {
    let location = Location::default();
    move |args| {
        let permit = panels.permit.clone();
        let foreground = move || {
            super::super::dispatch::permission_window(&permit)
                .is_some_and(crate::platform::imp::permission_window_is_foreground)
        };
        // SAFETY: the event and its deferral stay on the owning STA.
        unsafe {
            let deferred = args.GetDeferral()?;
            let uri = text(|p| args.Uri(p), 8192);
            location.ask(
                &panels,
                uri.as_deref(),
                foreground,
                Box::new(move |allow| {
                    let state = if allow {
                        COREWEBVIEW2_PERMISSION_STATE_ALLOW
                    } else {
                        COREWEBVIEW2_PERMISSION_STATE_DENY
                    };
                    let _ = args.SetState(state);
                    let _ = deferred.Complete();
                }),
            );
        }
        Ok(())
    }
}

fn can_ask_for_notifications(installed: &Cell<bool>, foreground: impl FnOnce() -> bool) -> bool {
    installed.get() && foreground()
}

#[test]
fn refused_notification_hook_denies_before_opening_a_prompt() {
    let hook = Cell::new(false);
    assert!(!can_ask_for_notifications(&hook, || panic!(
        "no permission owner"
    )));
    hook.set(true);
    assert!(!can_ask_for_notifications(&hook, || false));
    assert!(can_ask_for_notifications(&hook, || true));
}

mod devices;
pub(in crate::host) use devices::{device, resume, Devices};

pub(in crate::host) fn screen(
    view: &ICoreWebView2,
    panels: Option<Panels>,
    tracks: Rc<super::super::capture::Tracks>,
) -> windows_core::Result<()> {
    use windows_core::Interface;
    if let Some(owner) = panels.clone() {
        devices::frames(view, owner, tracks.clone())?;
    }
    let handler =
        webview2_com::ScreenCaptureStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let allowed = tracks.allowed()
                && panels.as_ref().is_some_and(|p| {
                    p.validity().is_some_and(|valid| valid())
                        && super::super::dispatch::permission_window(&p.permit)
                            .is_some_and(crate::platform::imp::permission_window_is_foreground)
                });
            // Only veto. The runtime always owns selection and consent.
            if !allowed {
                unsafe { args.SetCancel(true)? }
            } else if let Some(owner) = &panels
                && let Some(epoch) = owner.navigation.current_committed()
            {
                let mut kind = Default::default();
                let main = unsafe {
                    args.OriginalSourceFrameInfo()
                        .and_then(|info| info.cast::<ICoreWebView2FrameInfo2>())
                        .and_then(|info| info.FrameKind(&mut kind))
                        .is_ok()
                        && kind == COREWEBVIEW2_FRAME_KIND_MAIN_FRAME
                };
                if !main {
                    crate::host::EngineHost::frame_capture(
                        owner.item.get(),
                        epoch,
                        crate::host::capture::SCREEN,
                        &tracks,
                    );
                }
            }
            Ok(())
        }));
    unsafe {
        view.cast::<ICoreWebView2_27>()?
            .add_ScreenCaptureStarting(&handler, &mut 0)
    }
}

pub(in crate::host) fn notifications(
    panels: Panels,
    installed: Rc<Cell<bool>>,
) -> impl Fn(ICoreWebView2PermissionRequestedEventArgs) -> windows_core::Result<()> {
    move |args| {
        let permit = panels.permit.clone();
        let foreground = move || {
            super::super::dispatch::permission_window(&permit)
                .is_some_and(crate::platform::imp::permission_window_is_foreground)
        };
        // SAFETY: the panel and deferral stay on the controller's STA. A
        // dropped, stale or background question always completes as denied.
        unsafe {
            let origin = text(|p| args.Uri(p), 8192)
                .and_then(|uri| location_origin(&panels.navigation, &uri));
            let eligible = origin.is_some() && can_ask_for_notifications(&installed, &foreground);
            #[cfg(all(debug_assertions, feature = "check-app"))]
            {
                let mut user = windows_core::BOOL::default();
                let gesture = args.IsUserInitiated(&mut user).ok().map(|_| user.as_bool());
                println!("SEEN notification PermissionRequested gesture={gesture:?} origin_ok={} installed={} eligible={eligible}",
                    origin.is_some(), installed.get());
            }
            let Some(origin) = origin.filter(|_| eligible) else {
                return args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            };
            let panel = Panel::Notifications { origin };
            let deferred = args.GetDeferral()?;
            #[cfg(all(debug_assertions, feature = "check-app"))]
            println!("SEEN notification deferred");
            panels.ask(Some(panel), move |reply| {
                let state = if matches!(reply, Reply::Accept) && foreground() {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                };
                #[cfg(all(debug_assertions, feature = "check-app"))]
                println!(
                    "SEEN notification reply allow={}",
                    state == COREWEBVIEW2_PERMISSION_STATE_ALLOW
                );
                let _ = args.SetState(state);
                let _ = deferred.Complete();
            });
        }
        Ok(())
    }
}

pub(in crate::host) fn install(view: &ICoreWebView2, panels: Panels) -> windows_core::Result<()> {
    let handler = ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let Some(panel) = read(&args) else {
            return Ok(());
        };
        // SAFETY: native event and deferral live on the owning STA. Complete
        // exactly once, including refusal, stale navigation and shutdown.
        let deferred = unsafe { args.GetDeferral()? };
        panels.ask(Some(panel), move |reply| unsafe {
            match reply {
                Reply::Accept => {
                    let _ = args.Accept();
                }
                Reply::Text(text) => {
                    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
                    if args.SetResultText(PCWSTR(text.as_ptr())).is_ok() {
                        let _ = args.Accept();
                    }
                }
                Reply::Cancel => {}
            }
            let _ = deferred.Complete();
        });
        Ok(())
    }));
    unsafe { view.add_ScriptDialogOpening(&handler, &mut 0) }
}

fn location_origin(navigation: &NavigationEpochTracker, uri: &str) -> Option<PageOrigin> {
    let origin = PageOrigin::from_url(&url::Url::parse(uri).ok()?).ok()?;
    (super::super::construction::committed_origin(navigation)? == origin).then_some(origin)
}

fn text(get: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>, limit: usize) -> Option<String> {
    let mut raw = PWSTR::null();
    let ok = get(&mut raw);
    let value = crate::platform::imp::take_pwstr_bounded(raw, limit, limit * 2);
    ok.ok()?;
    value
}

fn read(args: &ICoreWebView2ScriptDialogOpeningEventArgs) -> Option<Panel> {
    // SAFETY: the getters write owned CoTaskMem strings, released by text.
    unsafe {
        let url = url::Url::parse(&text(|p| args.Uri(p), 8192)?).ok()?;
        let origin = PageOrigin::from_url(&url).ok()?;
        let mut kind = Default::default();
        args.Kind(&mut kind).ok()?;
        let kind = match kind {
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => Dialog::Alert,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Dialog::Confirm,
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => {
                Dialog::Prompt(text(|p| args.DefaultText(p), 2048)?)
            }
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => Dialog::BeforeLeave,
            _ => return None,
        };
        let message = text(|p| args.Message(p), 2048)?
            .chars()
            .take(1024)
            .collect();
        Some(Panel::Dialog {
            origin,
            message,
            kind,
        })
    }
}

#[cfg(test)]
fn committed_page() -> NavigationEpochTracker {
    use wry::{NavigationEvent, NavigationEventPhase, NavigationId};
    let navigation = NavigationEpochTracker::new();
    let url = "https://page.example/read";
    navigation.begin(url).unwrap();
    assert!(location_origin(&navigation, url).is_none());
    for phase in [
        NavigationEventPhase::Started,
        NavigationEventPhase::Committed,
    ] {
        navigation.observe_navigation(&NavigationEvent {
            id: NavigationId::from_raw(1),
            phase,
            url: url.into(),
        });
    }
    navigation
}

#[test]
fn location_must_belong_to_the_committed_site() {
    let navigation = committed_page();
    assert!(location_origin(&navigation, "https://page.example/").is_some());
    for other in [
        "https://frame.example/",
        "https://page.example:8443/",
        "null",
    ] {
        assert!(location_origin(&navigation, other).is_none());
    }
}

#[test]
fn one_location_answer_follows_the_document_through_both_moves() {
    for case in [
        "allow",
        "deny",
        "background",
        "navigate",
        "close",
        "shutdown",
        "other origin",
        "dismiss",
    ] {
        let visible = Arc::new(AtomicBool::new(true));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let sent = requests.clone();
        let panels = Panels {
            item: Rc::new(Cell::new(ItemId::generate())),
            permit: EventPermit::bound(&visible),
            navigation: committed_page(),
            visible,
            handler: Rc::new(move |p| sent.borrow_mut().push(p)),
        };
        let location = Location::default();
        let front = Rc::new(Cell::new(false));
        let answers = Rc::new(RefCell::new(Vec::new()));
        let ask = |id, uri: &str| {
            let foreground = front.clone();
            let replies = answers.clone();
            location.ask(
                &panels,
                Some(uri),
                move || foreground.get(),
                Box::new(move |allow| replies.borrow_mut().push((id, allow))),
            );
        };
        let site = "https://page.example/";
        ask(0, site);
        assert!(requests.borrow().is_empty());
        assert_eq!(answers.take(), [(0, false)]);
        for (id, active) in [(1, true), (2, true), (3, false), (4, false)] {
            front.set(active);
            ask(id, site);
            assert!(answers.borrow().is_empty(), "{case}");
            assert_eq!(requests.borrow().len(), 1);
        }
        let request = requests.borrow_mut().pop().unwrap();
        front.set(case != "background");
        match case {
            "navigate" => {
                panels.navigation.begin(site).unwrap();
            }
            "close" => panels.permit.revoke(),
            "shutdown" => drop(location),
            "other origin" => ask(5, "https://frame.example/"),
            _ => {}
        }
        if case == "dismiss" {
            drop(request);
        } else {
            request.finish(if case == "deny" {
                Reply::Cancel
            } else {
                Reply::Accept
            });
        }
        let count = if case == "other origin" { 5 } else { 4 };
        assert_eq!(
            answers.take(),
            (1..=count)
                .map(|id| (id, case == "allow"))
                .collect::<Vec<_>>(),
            "{case}"
        );
        assert!(requests.borrow().is_empty());
    }
}
