//! Only human card views opt in. Native completions stay on the UI thread.
use super::permits::EventPermit;
use crate::navigation_epoch::NavigationEpochTracker;
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use zephium_core::{ids::ItemId, permissions::PageOrigin};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub(super) use mac::Delegate;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::{device, install, location, notifications, resume, screen, Devices};

#[derive(Clone)]
pub enum Panel {
    #[cfg(windows)]
    Device {
        origin: PageOrigin,
        kind: zephium_core::permissions::PagePermissionRequestKind,
        require_prompt: bool,
    },
    #[cfg(windows)]
    Location { origin: PageOrigin },
    #[cfg(windows)]
    Notifications { origin: PageOrigin },
    Files {
        origin: PageOrigin,
        directories: bool,
        multiple: bool,
    },
    Dialog {
        origin: PageOrigin,
        message: String,
        kind: Dialog,
    },
}

#[derive(Clone)]
pub enum Dialog {
    Alert,
    Confirm,
    Prompt(String),
    BeforeLeave,
}

pub enum Reply {
    Cancel,
    Accept,
    Text(String),
}

pub struct PanelRequest {
    pub item: ItemId,
    pub panel: Panel,
    valid: Box<dyn Fn() -> bool>,
    done: Option<Box<dyn FnOnce(Reply)>>,
}
impl PanelRequest {
    pub fn current(&self) -> bool {
        (self.valid)()
    }

    pub fn finish(mut self, reply: Reply) -> bool {
        if !self.current() || matches!(&reply,Reply::Text(s) if s.len()>4096 || s.contains('\0')) {
            return false; // Drop delivers Cancel.
        }
        let Some(done) = self.done.take() else {
            return false;
        };
        done(reply);
        true
    }
}
impl Drop for PanelRequest {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(Reply::Cancel)
        }
    }
}

pub(super) type Handler = Rc<dyn Fn(PanelRequest)>;

/// Register on the engine's UI thread before creating any card views.
pub fn on_panel(handler: impl Fn(PanelRequest) + 'static) -> bool {
    super::dispatch::try_with(move |host| host.panels = Some(Rc::new(handler)))
}

#[derive(Clone)]
pub(super) struct Panels {
    pub item: Rc<Cell<ItemId>>,
    pub permit: EventPermit,
    pub navigation: NavigationEpochTracker,
    pub visible: Arc<AtomicBool>,
    pub handler: Handler,
}

/// Pages can ask the same question directly. Only the native Print button
/// grants it, for the current visible navigation, and never a silent print.
pub use crate::PRINT_QUESTION;

impl Panels {
    fn validity(&self) -> Option<impl Fn() -> bool + 'static> {
        let epoch = self.navigation.current_committed()?;
        let activity = self.navigation.activity_snapshot()?;
        let source = self.clone();
        let item = self.item.get();
        let issued = Instant::now();
        Some(move || {
            source.item.get() == item
                && source.permit.active_token().is_some()
                && source.visible.load(Ordering::Acquire)
                && source.navigation.current_committed() == Some(epoch)
                && source.navigation.matches_activity(activity)
                && issued.elapsed() < Duration::from_secs(120)
        })
    }

    fn ask(&self, panel: Option<Panel>, done: impl FnOnce(Reply) + 'static) {
        self.ask_while(panel, || true, done)
    }

    fn ask_while(
        &self,
        panel: Option<Panel>,
        current: impl Fn() -> bool + 'static,
        done: impl FnOnce(Reply) + 'static,
    ) {
        let (Some(panel), Some(valid)) = (panel, self.validity()) else {
            return done(Reply::Cancel);
        };
        if !valid() {
            return done(Reply::Cancel);
        }
        let print = matches!(&panel, Panel::Dialog { kind: Dialog::Confirm, message, .. } if message == PRINT_QUESTION);
        let item = self.item.get();
        let still_here = self.validity();
        let done = move |reply| {
            if !print {
                return done(reply);
            }
            done(Reply::Cancel);
            if matches!(reply, Reply::Accept)
                && let Some(valid) = still_here
            {
                super::dispatch::best_effort_with(move |host| {
                    if valid() {
                        host.print(item)
                    }
                });
            }
        };
        (self.handler)(PanelRequest {
            item: self.item.get(),
            panel,
            valid: Box::new(move || current() && valid()),
            done: Some(Box::new(done)),
        });
    }

    #[cfg(target_os = "macos")]
    pub(super) fn files(
        &self,
        request: wry::FileUploadRequest,
        done: impl FnOnce(wry::FileUploadRequest) + 'static,
    ) {
        let origin = &request.origin;
        let panel =
            PageOrigin::from_native_components(origin.scheme(), origin.host(), origin.port())
                .ok()
                .map(|origin| Panel::Files {
                    origin,
                    multiple: request.allows_multiple_selection,
                    directories: request.allows_directories,
                });
        self.ask(panel, move |answer| {
            if matches!(answer, Reply::Accept) {
                done(request)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use wry::{NavigationEvent, NavigationEventPhase, NavigationId};

    #[test]
    fn text_replies_belong_to_one_live_document() {
        let url = "https://page.example/";
        for case in ["answer", "navigate", "close", "malformed", "dismiss"] {
            let navigation = NavigationEpochTracker::new();
            navigation.begin(url).unwrap();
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
            let visible = Arc::new(AtomicBool::new(true));
            let pending = Rc::new(RefCell::new(None));
            let slot = pending.clone();
            let panels = Panels {
                item: Rc::new(Cell::new(ItemId::generate())),
                permit: EventPermit::bound(&visible),
                navigation,
                visible,
                handler: Rc::new(move |p| *slot.borrow_mut() = Some(p)),
            };
            let answer = Rc::new(RefCell::new(None));
            let output = answer.clone();
            panels.ask(
                Some(Panel::Dialog {
                    origin: PageOrigin::from_url(&url::Url::parse(url).unwrap()).unwrap(),
                    message: "Name?".into(),
                    kind: Dialog::Prompt("original".into()),
                }),
                move |r| *output.borrow_mut() = Some(r),
            );
            let request = pending.borrow_mut().take().unwrap();
            assert!(
                matches!(&request.panel,Panel::Dialog{kind:Dialog::Prompt(s),..} if s=="original")
            );
            match case {
                "navigate" => {
                    panels.navigation.begin(url).unwrap();
                }
                "close" => panels.permit.revoke(),
                _ => {}
            }
            assert_eq!(request.current(), !matches!(case, "navigate" | "close"));
            if case == "dismiss" {
                drop(request)
            } else {
                request.finish(Reply::Text(
                    if case == "malformed" {
                        "x\0y"
                    } else {
                        "edited"
                    }
                    .into(),
                ));
            }
            let result = answer.borrow_mut().take().unwrap();
            if case == "answer" {
                assert!(matches!(result,Reply::Text(s) if s=="edited"))
            } else {
                assert!(matches!(result, Reply::Cancel))
            }
        }
    }
}
