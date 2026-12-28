//! Host-initiated observation only. A track report may protect a page from
//! sleep. It cannot grant access or replace a WebKit camera/microphone fact.
use super::{EngineHost, ObservedView};
use crate::navigation_epoch::NavigationEpoch;
use std::cell::Cell;
use zephium_core::{
    ids::ItemId,
    ports::engine::{
        CaptureDevice, CaptureDeviceState as State, EngineEvent, MediaCaptureState,
        NavigationPresentationId,
    },
};

#[derive(Default)]
pub(super) struct Tracks {
    pub(super) epoch: Cell<Option<NavigationEpoch>>,
    observed: Cell<Option<NavigationEpoch>>,
    grants: Cell<u8>,
    stopped: Cell<bool>,
    uncertain: Cell<u8>,
    #[cfg(windows)]
    pub(super) pending: super::panels::Devices,
    access: std::cell::RefCell<std::sync::Weak<()>>,
    reported: Cell<MediaCaptureState>,
    stopping: Cell<MediaCaptureState>,
}

pub(super) const CAMERA: u8 = 1;
pub(super) const MICROPHONE: u8 = 2;
#[cfg(windows)]
pub(super) const SCREEN: u8 = 4;

impl Tracks {
    // On Windows a frame can ask between the native commit and presentation.
    // Reset once at commit so the later presentation cannot erase its request.
    pub(super) fn commit(&self, epoch: NavigationEpoch) {
        if self.epoch.replace(Some(epoch)) != Some(epoch) {
            self.reset();
        }
    }
    pub(super) fn granted(&self, mask: u8) -> bool {
        mask != 0 && self.grants.get() & mask == mask
    }
    pub(super) fn grant(&self, mask: u8) {
        self.grants.set(self.grants.get() | mask);
    }
    #[cfg(windows)]
    pub(super) fn frame(&self, mask: u8) {
        self.uncertain.set(self.uncertain.get() | mask);
    }
    pub(super) fn require_prompt(&self, mask: u8) -> bool {
        mask != 0 && self.stopped.get() && !self.granted(mask)
    }
    pub(super) fn revoke(&self) {
        self.stopped.set(true);
        self.grants.set(0);
        #[cfg(windows)]
        self.pending.clear();
    }
    fn reset(&self) {
        self.revoke();
        self.stopped.set(false);
        self.uncertain.set(0);
        self.access.take();
        self.reported.take();
        self.stopping.take();
    }

    pub(super) fn allowed(&self) -> bool {
        self.access.borrow().upgrade().is_some()
    }

    #[cfg(windows)]
    pub(super) fn leave(&self) {
        self.access.take();
        self.pending.clear();
    }

    pub(super) fn surface(self: &std::rc::Rc<Self>, access: Option<std::sync::Weak<()>>) {
        #[cfg(windows)]
        if access.is_none() {
            return self.leave();
        }
        self.access.replace(access.unwrap_or_default());
        #[cfg(windows)]
        super::panels::resume(self);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn with_screen(&self, native: MediaCaptureState) -> MediaCaptureState {
        MediaCaptureState {
            screen: self.reported.get().screen,
            ..native
        }
    }
    fn report(&self, bytes: &[u8]) -> Option<MediaCaptureState> {
        let [a, b, c] = bytes else { return None };
        let stopped = self.stopping.get();
        let state = |digit: &u8, was: State| match digit {
            b'0' if was != State::None => Some(State::Unverified),
            b'0' => Some(State::None),
            b'1' => Some(State::Active),
            b'2' => Some(State::Muted),
            _ => None,
        };
        Some(MediaCaptureState {
            camera: state(a, stopped.camera)?,
            microphone: state(b, stopped.microphone)?,
            screen: if *c == b'3' {
                State::Unknown
            } else {
                state(c, stopped.screen)?
            },
        })
    }
}

impl ObservedView {
    fn observed_capture(&self) -> MediaCaptureState {
        #[cfg(target_os = "macos")]
        {
            self.tracks
                .with_screen(crate::platform::macos::capture::sample(
                    &crate::platform::macos::native_webview(&self.view),
                ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut result = self.tracks.reported.get();
            let mask = self.tracks.uncertain.get();
            if mask & CAMERA != 0 {
                result.camera = State::Unknown;
            }
            if mask & MICROPHONE != 0 {
                result.microphone = State::Unknown;
            }
            if mask & SCREEN != 0 {
                result.screen = State::Unknown;
            }
            result
        }
    }
}
impl EngineHost {
    pub(crate) fn capture_surface(
        &self,
        id: ItemId,
        nav: NavigationPresentationId,
        access: Option<std::sync::Weak<()>>,
    ) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        if view
            .navigation
            .resident_media_epoch()
            .is_none_or(|epoch| epoch.presentation_id() != nav)
        {
            return;
        }
        view.tracks.surface(access);
        let action = if view.tracks.allowed() {
            "open"
        } else {
            "hide"
        };
        let _ = view
            .view
            .evaluate_script(&format!("globalThis.__zephium_tracks_v1__?.('{action}')"));
    }

    #[cfg(windows)]
    pub(super) fn frame_capture(
        id: ItemId,
        epoch: NavigationEpoch,
        mask: u8,
        tracks: &std::rc::Rc<Tracks>,
    ) {
        let source = std::rc::Rc::downgrade(tracks);
        let _ = super::try_with(move |host| {
            if let Some(view) = host.views.get(&id).filter(|v| {
                v.tracks.epoch.get() == Some(epoch)
                    && source.ptr_eq(&std::rc::Rc::downgrade(&v.tracks))
            }) {
                view.tracks.frame(mask);
                host.publish_capture(id, view, epoch);
            }
        });
    }

    fn publish_capture(&self, id: ItemId, view: &ObservedView, epoch: NavigationEpoch) {
        let state = view.observed_capture();
        if view.navigation.resident_media_epoch() == Some(epoch) {
            view.event_permit.emit(
                &self.sink,
                EngineEvent::MediaCaptureChanged {
                    id,
                    navigation: epoch.presentation_id(),
                    state,
                },
            );
        }
    }

    pub(super) fn observe_tracks(&self, id: ItemId, epoch: NavigationEpoch, url: &str) {
        let Some(view) = self
            .views
            .get(&id)
            .filter(|v| v.navigation.current_committed() == Some(epoch))
        else {
            return;
        };
        let first = view.tracks.observed.replace(Some(epoch)) != Some(epoch);
        view.tracks.commit(epoch);
        self.publish_capture(id, view, epoch);
        if first && (url.starts_with("https://") || url.starts_with("http://")) {
            self.watch_tracks(id, epoch, "000");
        }
    }

    fn watch_tracks(&self, id: ItemId, epoch: NavigationEpoch, last: &str) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        let Some(token) = view.event_permit.active_token() else {
            return;
        };
        // 'last' is exactly three validated digits. Never interpolate page text.
        let expression = format!("globalThis.__zephium_tracks_v1__?.('watch','{last}')");
        let last = last.to_owned();
        crate::platform::cosmetic_pull::evaluate(&view.view, &expression, move |answer| {
            let Some(answer) = answer.filter(|v| v.len() == 3 && *v != last) else {
                return;
            };
            let _ = super::try_with(move |host| {
                let Some(view) = host.views.get(&id).filter(|v| {
                    v.event_permit.matches_token(&token)
                        && v.navigation.resident_media_epoch() == Some(epoch)
                }) else {
                    return;
                };
                let Some(report) = view.tracks.report(answer.as_bytes()) else {
                    return;
                };
                if view.tracks.reported.replace(report) != report {
                    host.publish_capture(id, view, epoch);
                }
                host.watch_tracks(id, epoch, &answer);
            });
        });
    }

    pub(crate) fn control_capture(
        &mut self,
        id: ItemId,
        navigation: NavigationPresentationId,
        change: Option<(CaptureDevice, bool)>,
    ) {
        let Some(view) = self.views.get(&id) else {
            return;
        };
        if view
            .navigation
            .resident_media_epoch()
            .is_none_or(|e| e.presentation_id() != navigation)
        {
            return;
        }
        if change.is_none() {
            view.tracks.revoke();
            #[cfg(target_os = "macos")]
            self.cancel_device_request(id);
        }
        let Some(view) = self.views.get(&id) else {
            return;
        };
        #[cfg(target_os = "macos")]
        match change {
            None => crate::platform::macos::capture::stop(&view.view),
            Some((device, muted)) if device != CaptureDevice::Screen => {
                return crate::platform::macos::capture::mute(&view.view, device, muted)
            }
            _ => {}
        }
        if view
            .navigation
            .current_committed()
            .is_none_or(|e| e.presentation_id() != navigation)
        {
            return;
        }
        let (action, device) = match change {
            None => {
                view.tracks.stopping.set(view.tracks.reported.get());
                ("stop", "all")
            }
            Some((device, muted)) => (
                if muted { "mute" } else { "resume" },
                match device {
                    CaptureDevice::Camera => "camera",
                    CaptureDevice::Microphone => "microphone",
                    CaptureDevice::Screen => "screen",
                },
            ),
        };
        let _ = view.view.evaluate_script(&format!(
            "globalThis.__zephium_tracks_v1__?.('{action}','{device}')"
        ));
    }
}

#[test]
fn background_renewal_is_limited_to_the_granted_device_and_document() {
    let tracks = Tracks::default();
    tracks.grant(MICROPHONE);
    assert!(tracks.granted(MICROPHONE));
    assert!(!tracks.granted(CAMERA | MICROPHONE));
    tracks.revoke();
    assert!(!tracks.granted(MICROPHONE));
    assert!(tracks.require_prompt(MICROPHONE));
    tracks.grant(MICROPHONE);
    assert!(tracks.granted(MICROPHONE));
    assert!(!tracks.require_prompt(MICROPHONE));
    assert!(tracks.require_prompt(CAMERA | MICROPHONE));
    tracks.reset();
    assert!(!tracks.require_prompt(CAMERA));
    assert!(!tracks.granted(MICROPHONE));
}

#[test]
fn track_loss_cannot_confirm_stop() {
    let tracks = Tracks::default();
    let before = tracks.report(b"021").unwrap();
    tracks.stopping.set(before);
    let after = tracks.report(b"000").unwrap();
    assert_eq!(after.camera, State::None);
    assert_eq!(after.microphone, State::Unverified);
    assert_eq!(after.screen, State::Unverified);
    assert!(after.is_capturing());
    assert!(tracks.report(b"000extra").is_none());
    assert!(tracks.report(b"x00").is_none());
}
