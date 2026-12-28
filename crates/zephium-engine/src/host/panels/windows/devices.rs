use super::*;
use crate::{
    host::{
        capture::{Tracks, CAMERA, MICROPHONE},
        EngineHost,
    },
    navigation_epoch::NavigationEpoch,
};
use windows_core::Interface;

#[derive(Default)]
pub(in crate::host) struct Devices {
    waiting: RefCell<std::collections::VecDeque<Pending>>,
    asking: Cell<Option<u64>>,
    serial: Cell<u64>,
    presenting: Cell<Option<Pending>>,
}

struct Pending {
    epoch: NavigationEpoch,
    panels: Panels,
    origin: PageOrigin,
    mask: u8,
    frame: bool,
    answer: Option<Box<dyn FnOnce(bool) -> bool>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(done) = self.answer.take() {
            done(false);
        }
    }
}

impl Devices {
    pub(in crate::host) fn clear(&self) {
        self.asking.take();
        let old = self.waiting.take();
        drop(self.presenting.take());
        drop(old);
    }
}

fn foreground(panels: &Panels) -> bool {
    crate::host::dispatch::permission_window(&panels.permit)
        .is_some_and(crate::platform::imp::permission_window_is_foreground)
}

impl Pending {
    fn current(&self, tracks: &Tracks) -> bool {
        self.panels.permit.active_token().is_some()
            && tracks.epoch.get() == Some(self.epoch)
            && self.panels.navigation.current_committed() == Some(self.epoch)
            && crate::host::construction::committed_origin(&self.panels.navigation).as_ref()
                == Some(&self.origin)
    }
    fn allow(mut self, tracks: &Rc<Tracks>) {
        if !self.current(tracks)
            || !self.answer.take().is_some_and(|done| done(true))
            || !self.current(tracks)
        {
            return;
        }
        tracks.grant(self.mask);
        if self.frame {
            EngineHost::frame_capture(self.panels.item.get(), self.epoch, self.mask, tracks);
        }
    }
}

pub(in crate::host) fn resume(tracks: &Rc<Tracks>) {
    let queue = &tracks.pending;
    while queue.asking.get().is_none() {
        let Some(next) = queue.waiting.borrow_mut().pop_front() else {
            break;
        };
        if !next.current(tracks) {
            continue;
        }
        if tracks.granted(next.mask) {
            next.allow(tracks);
            continue;
        }
        if !tracks.allowed() || !foreground(&next.panels) {
            queue.waiting.borrow_mut().push_front(next);
            break;
        }
        let question = Panel::Device {
            origin: next.origin.clone(),
            camera: next.mask == CAMERA,
            require_prompt: tracks.require_prompt(next.mask),
        };
        // Stop can cancel and restart within the very same navigation.
        let ticket = queue.serial.get().wrapping_add(1);
        queue.serial.set(ticket);
        queue.asking.set(Some(ticket));
        let weak = Rc::downgrade(tracks);
        let active = weak.clone();
        let panels = next.panels.clone();
        queue.presenting.set(Some(next));
        panels.ask_while(
            Some(question),
            move || {
                active
                    .upgrade()
                    .is_some_and(|t| t.pending.asking.get() == Some(ticket))
            },
            move |reply| {
                let Some(tracks) = weak.upgrade() else { return };
                if tracks.pending.asking.get() != Some(ticket) {
                    return;
                }
                let Some(next) = tracks.pending.presenting.take() else {
                    return;
                };
                if matches!(reply, Reply::Accept) && tracks.allowed() && foreground(&next.panels) {
                    next.allow(&tracks);
                }
                // Let the sheet release its presentation lease before the next
                // device asks. A live card may still be regaining the keyboard.
                if !crate::host::try_with(move |_| {
                    if let Some(tracks) = weak.upgrade()
                        && tracks.pending.asking.get() == Some(ticket)
                    {
                        tracks.pending.asking.take();
                        resume(&tracks);
                    }
                }) && tracks.pending.asking.get() == Some(ticket)
                {
                    tracks.pending.clear();
                }
            },
        );
    }
}

fn receive(
    panels: &Panels,
    tracks: &Rc<Tracks>,
    args: ICoreWebView2PermissionRequestedEventArgs,
    frame: bool,
) -> windows_core::Result<()> {
    // All COM objects, including queued deferrals, stay on the controller's STA.
    unsafe {
        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
        let mut kind = Default::default();
        args.PermissionKind(&mut kind)?;
        let mask = match kind {
            COREWEBVIEW2_PERMISSION_KIND_CAMERA => CAMERA,
            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => MICROPHONE,
            _ => return Ok(()),
        };
        let Some(epoch) = panels.navigation.current_committed() else {
            return Ok(());
        };
        let Some(origin) =
            text(|p| args.Uri(p), 8192).and_then(|uri| location_origin(&panels.navigation, &uri))
        else {
            return Ok(());
        };
        if tracks.pending.waiting.borrow().len() >= 4 {
            return Ok(());
        }
        let deferral = args.GetDeferral()?;
        let next = Pending {
            epoch,
            panels: panels.clone(),
            origin,
            mask,
            frame,
            answer: Some(Box::new(move |allow| {
                let set = !allow || args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW).is_ok();
                deferral.Complete().is_ok() && set
            })),
        };
        if tracks.granted(mask) {
            next.allow(tracks)
        } else {
            tracks.pending.waiting.borrow_mut().push_back(next);
            resume(tracks);
        }
        Ok(())
    }
}

pub(in crate::host) fn device(
    panels: Panels,
    tracks: Rc<Tracks>,
) -> impl Fn(ICoreWebView2PermissionRequestedEventArgs) -> windows_core::Result<()> {
    move |args| receive(&panels, &tracks, args, false)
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
        let handler =
            webview2_com::FramePermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = Default::default();
                args.PermissionKind(&mut kind)?;
                if matches!(
                    kind,
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA | COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                ) {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    args.SetHandled(true)?;
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    receive(&panels, &tracks, args.cast()?, true)?;
                }
                Ok(())
            }));
        frame
            .cast::<ICoreWebView2Frame3>()?
            .add_PermissionRequested(&handler, &mut 0)
    }
}
