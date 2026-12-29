use super::*;
use crate::{
    host::{
        capture::{Tracks, CAMERA, MICROPHONE},
        EngineHost,
    },
    navigation_epoch::NavigationEpoch,
    platform::imp::{schedule_browser_timeout, ContentPolicyTimeout},
};
use windows_core::Interface;
use zephium_core::permissions::{PagePermissionKind, PagePermissionRequestKind as Kind};

// WebView2 supplies one kind per event and no getUserMedia call identifier.
// Only adjacent events in this short interval can share an unpublished card.
const JOIN: Duration = Duration::from_millis(32);
const LIMIT: Duration = Duration::from_secs(120);
const BOTH: u8 = CAMERA | MICROPHONE;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(in crate::host) struct Devices {
    waiting: RefCell<Vec<Pending>>,
    presenting: RefCell<Option<Pending>>,
    wake: RefCell<Option<ContentPolicyTimeout>>,
    serial: Cell<u64>,
    retired: Cell<u64>,
}

type Completion = Box<dyn FnOnce(bool) -> bool>;

// One token per frame document, including nested frames. None is the main frame.
type Frame = Option<Rc<Cell<bool>>>;

struct Pending {
    ticket: u64,
    issued: Instant,
    epoch: NavigationEpoch,
    panels: Panels,
    origin: PageOrigin,
    mask: u8,
    frame: Frame,
    answers: [Option<Completion>; 2],
    _deadline: Option<ContentPolicyTimeout>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        for done in self.answers.iter_mut().filter_map(Option::take) {
            done(false);
        }
    }
}

impl Devices {
    pub(in crate::host) fn clear(&self) {
        self.retired.set(self.serial.get());
        self.wake.take();
        let old = self.waiting.take();
        let presenting = self.presenting.take();
        // Complete may re-enter. Detach everything before calling out.
        drop(presenting);
        drop(old);
    }

    fn cancel(&self, matches: impl Fn(&Pending) -> bool) {
        let old: Vec<_> = self
            .waiting
            .borrow_mut()
            .extract_if(.., |p| matches(p))
            .collect();
        let presenting = self.presenting.borrow_mut().take_if(|p| matches(p));
        drop(presenting);
        drop(old);
    }

    fn enqueue(&self, tracks: &Rc<Tracks>, mut next: Pending) {
        if let Some(last) = self.waiting.borrow_mut().last_mut()
            && last.joins(&next)
        {
            last.mask = BOTH;
            last.answers[1] = next.answers[0].take();
            return;
        }
        if self.waiting.borrow().len() >= 4 {
            return;
        }
        let ticket = next.ticket;
        let weak = Rc::downgrade(tracks);
        let Some(deadline) = schedule_browser_timeout(LIMIT, move || {
            if let Some(tracks) = weak.upgrade() {
                tracks.pending.cancel(|p| p.ticket == ticket);
                resume(&tracks);
            }
        }) else {
            return;
        };
        next._deadline = Some(deadline);
        self.waiting.borrow_mut().push(next);
        resume(tracks);
    }
}

fn foreground(panels: &Panels) -> bool {
    crate::host::dispatch::permission_window(&panels.permit)
        .is_some_and(crate::platform::imp::permission_window_is_foreground)
}

impl Pending {
    fn joins(&self, next: &Self) -> bool {
        self.ticket.checked_add(1) == Some(next.ticket)
            && next.issued.duration_since(self.issued) <= JOIN
            && (self.mask ^ next.mask) == BOTH
            && self.epoch == next.epoch
            && self.origin == next.origin
            && self.panels.permit.same_generation(&next.panels.permit)
            && match (&self.frame, &next.frame) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }

    fn current(&self, tracks: &Tracks) -> bool {
        self.issued.elapsed() < LIMIT
            && self.ticket > tracks.pending.retired.get()
            && self.frame.as_ref().is_none_or(|frame| frame.get())
            && self.panels.permit.active_token().is_some()
            && tracks.epoch.get() == Some(self.epoch)
            && self.panels.navigation.current_committed() == Some(self.epoch)
            && crate::host::construction::committed_origin(&self.panels.navigation).as_ref()
                == Some(&self.origin)
    }

    fn allow(mut self, tracks: &Rc<Tracks>) {
        for i in 0..self.answers.len() {
            if !self.current(tracks) {
                return;
            }
            if let Some(done) = self.answers[i].take()
                && !done(true)
            {
                return;
            }
        }
        if !self.current(tracks) {
            return;
        }
        tracks.grant(self.mask);
        if self.frame.is_some() {
            EngineHost::frame_capture(self.panels.item.get(), self.epoch, self.mask, tracks);
        } else {
            EngineHost::renewed_capture(self.panels.item.get(), self.epoch, tracks);
        }
    }
}

// Both capture_surface and try_with already borrow the host mutably. The
// foreground check needs a fresh borrow on a later STA turn.
pub(in crate::host) fn resume(tracks: &Rc<Tracks>) {
    let queue = &tracks.pending;
    if queue.waiting.borrow().is_empty() || queue.wake.borrow().is_some() {
        return;
    }
    let weak = Rc::downgrade(tracks);
    let Some(wake) = schedule_browser_timeout(JOIN, move || {
        if let Some(tracks) = weak.upgrade() {
            tracks.pending.wake.take();
            if crate::host::dispatch::surface_busy() {
                resume(&tracks);
            } else {
                pump(&tracks, foreground);
            }
        }
    }) else {
        queue.clear();
        return;
    };
    queue.wake.replace(Some(wake));
}

fn pump(tracks: &Rc<Tracks>, front: fn(&Panels) -> bool) {
    let queue = &tracks.pending;
    loop {
        // A renewal must not wait behind a first request in a background page.
        let free = queue.presenting.borrow().is_none();
        let Some(index) = queue.waiting.borrow().iter().position(|p| {
            !p.current(tracks) || tracks.granted(p.mask) || (free && tracks.allowed())
        }) else {
            return;
        };
        let next = queue.waiting.borrow_mut().remove(index);
        if !next.current(tracks) {
            continue;
        }
        if next.mask != BOTH && next.issued.elapsed() < JOIN {
            queue.waiting.borrow_mut().insert(index, next);
            return resume(tracks);
        }
        if tracks.granted(next.mask) {
            next.allow(tracks);
            continue;
        }
        if !front(&next.panels) {
            queue.waiting.borrow_mut().insert(index, next);
            return;
        }
        let question = Panel::Device {
            origin: next.origin.clone(),
            kind: match next.mask {
                BOTH => Kind::CameraAndMicrophone,
                CAMERA => Kind::Single(PagePermissionKind::Camera),
                MICROPHONE => Kind::Single(PagePermissionKind::Microphone),
                _ => continue,
            },
            require_prompt: tracks.require_prompt(next.mask),
        };
        let ticket = next.ticket;
        let weak = Rc::downgrade(tracks);
        let active = weak.clone();
        let panels = next.panels.clone();
        queue.presenting.replace(Some(next));
        panels.ask_while(
            Some(question),
            move || {
                active.upgrade().is_some_and(|t| {
                    t.pending
                        .presenting
                        .borrow()
                        .as_ref()
                        .is_some_and(|p| p.ticket == ticket && p.current(&t))
                })
            },
            move |reply| {
                let Some(tracks) = weak.upgrade() else { return };
                let Some(next) = tracks
                    .pending
                    .presenting
                    .borrow_mut()
                    .take_if(|p| p.ticket == ticket)
                else {
                    return;
                };
                if matches!(reply, Reply::Accept) && tracks.allowed() && front(&next.panels) {
                    next.allow(&tracks);
                } else {
                    drop(next);
                }
                resume(&tracks);
            },
        );
        return;
    }
}

fn device_mask(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<u8> {
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => Some(CAMERA),
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Some(MICROPHONE),
        _ => None,
    }
}

fn receive(
    panels: &Panels,
    tracks: &Rc<Tracks>,
    args: ICoreWebView2PermissionRequestedEventArgs,
    frame: Frame,
) -> windows_core::Result<()> {
    // All COM objects, including queued deferrals, stay on the controller's STA.
    unsafe {
        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
        let mut kind = Default::default();
        args.PermissionKind(&mut kind)?;
        let uri = text(|p| args.Uri(p), 8192);
        request(
            panels,
            tracks,
            frame,
            kind,
            uri.as_deref(),
            Instant::now(),
            || {
                let deferral = args.GetDeferral()?;
                Ok(Box::new(move |allow| {
                    let set = !allow || args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW).is_ok();
                    deferral.Complete().is_ok() && set
                }))
            },
        )
    }
}

fn request(
    panels: &Panels,
    tracks: &Rc<Tracks>,
    frame: Frame,
    kind: COREWEBVIEW2_PERMISSION_KIND,
    uri: Option<&str>,
    issued: Instant,
    defer: impl FnOnce() -> windows_core::Result<Completion>,
) -> windows_core::Result<()> {
    let Some(ticket) = tracks.pending.serial.get().checked_add(1) else {
        return Ok(());
    };
    tracks.pending.serial.set(ticket);
    let Some(mask) = device_mask(kind) else {
        return Ok(());
    };
    let Some(epoch) = panels.navigation.current_committed() else {
        return Ok(());
    };
    let Some(origin) = uri.and_then(|uri| location_origin(&panels.navigation, uri)) else {
        return Ok(());
    };
    if panels.permit.active_token().is_none() || frame.as_ref().is_some_and(|f| !f.get()) {
        return Ok(());
    }
    tracks.pending.enqueue(
        tracks,
        Pending {
            ticket,
            issued,
            epoch,
            panels: panels.clone(),
            origin,
            mask,
            frame,
            answers: [Some(defer()?), None],
            _deadline: None,
        },
    );
    Ok(())
}

pub(in crate::host) fn device(
    panels: Panels,
    tracks: Rc<Tracks>,
) -> impl Fn(ICoreWebView2PermissionRequestedEventArgs) -> windows_core::Result<()> {
    move |args| receive(&panels, &tracks, args, None)
}

pub(super) fn frames(
    view: &ICoreWebView2,
    panels: Panels,
    tracks: Rc<Tracks>,
) -> windows_core::Result<()> {
    let handler = webview2_com::FrameCreatedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            attach(args, panels.clone(), tracks.clone())?
        }
        Ok(())
    }));
    unsafe {
        view.cast::<ICoreWebView2_4>()?
            .add_FrameCreated(&handler, &mut 0)
    }
}

fn attach(
    args: ICoreWebView2FrameCreatedEventArgs,
    panels: Panels,
    tracks: Rc<Tracks>,
) -> windows_core::Result<()> {
    unsafe {
        let frame = args.Frame()?;
        if let Ok(nested) = frame.cast::<ICoreWebView2Frame7>() {
            let parent = panels.clone();
            let state = tracks.clone();
            let child = webview2_com::FrameChildFrameCreatedEventHandler::create(Box::new(
                move |_, args| {
                    if let Some(args) = args {
                        attach(args, parent.clone(), state.clone())?
                    }
                    Ok(())
                },
            ));
            nested.add_FrameCreated(&child, &mut 0)?;
        }
        let document = Rc::new(RefCell::new(Rc::new(Cell::new(true))));
        let navigation = document.clone();
        let state = tracks.clone();
        let starting =
            webview2_com::FrameNavigationStartingEventHandler::create(Box::new(move |_, _| {
                let old = navigation.replace(Rc::new(Cell::new(true)));
                retire_frame(&state, &old);
                Ok(())
            }));
        frame
            .cast::<ICoreWebView2Frame2>()?
            .add_NavigationStarting(&starting, &mut 0)?;
        let closing = document.clone();
        let state = tracks.clone();
        let destroyed = webview2_com::FrameDestroyedEventHandler::create(Box::new(move |_, _| {
            let old = closing.borrow().clone();
            retire_frame(&state, &old);
            Ok(())
        }));
        frame.add_Destroyed(&destroyed, &mut 0)?;
        let handler =
            webview2_com::FramePermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = Default::default();
                args.PermissionKind(&mut kind)?;
                if device_mask(kind).is_some() {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    args.SetHandled(true)?;
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    let source = document.borrow().clone();
                    receive(&panels, &tracks, args.cast()?, Some(source))?;
                }
                Ok(())
            }));
        frame
            .cast::<ICoreWebView2Frame3>()?
            .add_PermissionRequested(&handler, &mut 0)
    }
}

fn retire_frame(tracks: &Rc<Tracks>, frame: &Rc<Cell<bool>>) {
    frame.set(false);
    tracks.pending.cancel(|p| {
        p.frame
            .as_ref()
            .is_some_and(|source| Rc::ptr_eq(source, frame))
    });
    resume(tracks);
}
