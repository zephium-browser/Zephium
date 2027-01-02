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
    #[cfg(windows)]
    device_grants: Cell<[u32; 2]>,
    #[cfg(windows)]
    revoked: Cell<Option<[u32; 2]>>,
    #[cfg(windows)]
    stop_request: std::cell::RefCell<Option<std::sync::Arc<()>>>,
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
        #[cfg(windows)]
        {
            self.stop_request.take();
            let mut counts = self.device_grants.get();
            for (count, kind) in counts.iter_mut().zip([CAMERA, MICROPHONE]) {
                if mask & kind != 0 {
                    if let Some(next) = count.checked_add(1) {
                        *count = next;
                    } else {
                        self.frame(kind);
                    }
                }
            }
            self.device_grants.set(counts);
        }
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
        {
            self.stop_request.take();
            self.revoked.set(Some(self.device_grants.get()));
            self.pending.clear();
        }
    }
    fn reset(&self) {
        self.revoke();
        #[cfg(windows)]
        {
            self.device_grants.take();
            self.revoked.take();
        }
        self.stopped.set(false);
        self.uncertain.set(0);
        self.access.take();
        self.reported.take();
        self.stopping.take();
    }

    pub(super) fn allowed(&self) -> bool {
        self.access.borrow().upgrade().is_some()
    }

    fn surface_script(&self) -> &'static str {
        if self.allowed() {
            "globalThis.__zephium_tracks_v1__?.('open')"
        } else {
            "globalThis.__zephium_tracks_v1__?.('hide')"
        }
    }

    #[cfg(windows)]
    fn begin_stop(&self) -> std::sync::Arc<()> {
        let request = std::sync::Arc::new(());
        self.stop_request.replace(Some(request.clone()));
        request
    }

    // Both sides count originals over the whole document, including ones
    // already proven ended. Only this Stop can attest the live device mask.
    #[cfg(windows)]
    fn confirm_stop(&self, request: &std::sync::Arc<()>, answer: &str) -> bool {
        if !self
            .stop_request
            .borrow()
            .as_ref()
            .is_some_and(|current| std::sync::Arc::ptr_eq(current, request))
        {
            return false;
        }
        self.stop_request.take();
        let before = self.stopping.get();
        let [camera, microphone] = self.device_grants.get();
        let mask = (u8::from(before.camera != State::None) * CAMERA)
            | (u8::from(before.microphone != State::None) * MICROPHONE);
        if self.uncertain.get() != 0
            || self.revoked.get() != Some([camera, microphone])
            || mask == 0
            || (mask & CAMERA != 0 && camera == 0)
            || (mask & MICROPHONE != 0 && microphone == 0)
            || answer != format!("ended:{camera}:{microphone}:{mask}")
        {
            return false;
        }
        self.finish_stop(false);
        true
    }

    // A successful new Allow is not evidence that the old tracks ended.
    // Require a separate, read-only receipt for the exact pre-Allow totals.
    #[cfg(windows)]
    fn confirm_retired(&self, grants: [u32; 2], answer: &str) -> bool {
        let Some([camera, microphone]) = self.revoked.get() else {
            return false;
        };
        let before = self.stopping.get();
        if self.uncertain.get() != 0
            || self.device_grants.get() != grants
            || grants == [camera, microphone]
            || !before.is_capturing()
            || before.screen != State::None
            || (before.camera != State::None && camera == 0)
            || (before.microphone != State::None && microphone == 0)
            || answer != format!("retired:{camera}:{microphone}")
        {
            return false;
        }
        self.finish_stop(true);
        true
    }

    #[cfg(windows)]
    fn finish_stop(&self, renewed: bool) {
        self.revoked.take();
        let mut before = self.stopping.get();
        let mut now = self.reported.get();
        if before.camera != State::None && (!renewed || now.camera == State::Unverified) {
            now.camera = State::None;
        }
        if before.microphone != State::None && (!renewed || now.microphone == State::Unverified) {
            now.microphone = State::None;
        }
        before.camera = State::None;
        before.microphone = State::None;
        if before.screen == State::None {
            now.stop_generation = now.stop_generation.saturating_add(1);
        }
        self.stopping.set(before);
        self.reported.set(now);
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
        let device = |digit: &u8, was, kind| {
            let ended = cfg!(windows) && *digit == b'4';
            let value = state(if ended { &b'0' } else { digit }, was)?;
            let tell = ended
                && value == State::None
                && self.granted(kind)
                && self.uncertain.get() & kind == 0;
            Some((value, tell))
        };
        let (camera, video) = device(a, stopped.camera, CAMERA)?;
        let (microphone, audio) = device(b, stopped.microphone, MICROPHONE)?;
        Some(MediaCaptureState {
            camera,
            microphone,
            interrupted: [video, audio],
            screen: if *c == b'3' {
                State::Unknown
            } else {
                state(c, stopped.screen)?
            },
            stop_generation: self.reported.get().stop_generation,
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
        #[cfg(windows)]
        if view.preview.sleeping() {
            let navigation = view.navigation.clone();
            let permit = view.event_permit.clone();
            let tracks = std::rc::Rc::downgrade(&view.tracks);
            view.preview.defer_tracks(move |controller| {
                let Some(tracks) = tracks.upgrade() else {
                    return;
                };
                // The native grant changed immediately. Mirror only the current one.
                let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
                    return;
                };
                // A provisional load still reports the old resident's media,
                // but ExecuteScript can already target the incoming document.
                if permit.active_token().is_none()
                    || navigation
                        .committed_epoch_for_presentation(nav)
                        .is_none_or(|epoch| navigation.document_replaced(epoch))
                {
                    return;
                }
                let script = windows_core::HSTRING::from(tracks.surface_script());
                let done =
                    webview2_com::ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
                #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                crate::measure_controller_write(controller, "Script.Tracks");
                // SAFETY: this is the same controller on its owning thread.
                let _ = unsafe { core.ExecuteScript(&script, &done) };
            });
            return;
        }
        #[cfg(all(windows, debug_assertions, feature = "measure", feature = "check-app"))]
        view.preview.trace.write("Script.Tracks");
        let _ = view.view.evaluate_script(view.tracks.surface_script());
    }

    #[cfg(windows)]
    pub(super) fn renewed_capture(
        id: ItemId,
        epoch: NavigationEpoch,
        tracks: &std::rc::Rc<Tracks>,
    ) {
        if tracks.revoked.get().is_none() || !tracks.stopping.get().is_capturing() {
            return;
        }
        let source = std::rc::Rc::downgrade(tracks);
        let grants = tracks.device_grants.get();
        let _ = super::try_with(move |host| {
            let Some(view) = host.views.get(&id).filter(|v| {
                v.navigation.current_committed() == Some(epoch)
                    && source.ptr_eq(&std::rc::Rc::downgrade(&v.tracks))
                    && v.tracks.device_grants.get() == grants
            }) else {
                return;
            };
            let Some(token) = view.event_permit.active_token() else {
                return;
            };
            let expression = "this.__zephium_tracks_v1__?.('retired')";
            crate::platform::cosmetic_pull::evaluate(&view.view, expression, move |answer| {
                let Some(answer) = answer else { return };
                let _ = super::try_with(move |host| {
                    if let Some(view) = host.views.get(&id)
                        && view.navigation.current_committed() == Some(epoch)
                        && view.event_permit.matches_token(&token)
                        && view.tracks.confirm_retired(grants, &answer)
                    {
                        host.publish_capture(id, view, epoch);
                    }
                });
            });
        });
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
        let root = if cfg!(windows) { "this" } else { "globalThis" };
        let expression = format!("{root}.__zephium_tracks_v1__?.('watch','{last}')");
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
                #[cfg(windows)]
                return self.stop_tracks(id, view, navigation);
                #[cfg(not(windows))]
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

    #[cfg(windows)]
    fn stop_tracks(&self, id: ItemId, view: &ObservedView, navigation: NavigationPresentationId) {
        let Some(token) = view.event_permit.active_token() else {
            return;
        };
        let request = view.tracks.begin_stop();
        // The global binding can be shadowed. Use the actual window and the
        // non-configurable document-start hook, in one host-initiated call.
        let expression = "this.__zephium_tracks_v1__?.('stop','all')";
        let sent =
            crate::platform::cosmetic_pull::evaluate(&view.view, expression, move |answer| {
                let Some(answer) = answer else { return };
                let _ = super::try_with(move |host| {
                    let Some(view) = host.views.get(&id) else {
                        return;
                    };
                    let Some(epoch) = view.navigation.current_committed() else {
                        return;
                    };
                    if epoch.presentation_id() == navigation
                        && view.event_permit.matches_token(&token)
                        && view.tracks.confirm_stop(&request, &answer)
                    {
                        host.publish_capture(id, view, epoch);
                    }
                });
            });
        if !sent {
            // Still attempt Stop when the result channel is unavailable.
            view.tracks.stop_request.take();
            let _ = view.view.evaluate_script(expression);
        }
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

#[cfg(windows)]
#[test]
fn an_external_end_needs_the_device_grant_and_cannot_settle_stop() {
    let tracks = Tracks::default();
    assert_eq!(tracks.report(b"440").unwrap().interrupted, [false, false]);
    tracks.grant(CAMERA | MICROPHONE);
    let both = tracks.report(b"443").unwrap();
    assert_eq!(both.interrupted, [true, true]);
    assert_eq!(both.screen, State::Unknown);
    assert!(tracks.report(b"004").is_none());
    assert!(tracks.report(b"4000").is_none());
    tracks.frame(MICROPHONE);
    assert_eq!(tracks.report(b"440").unwrap().interrupted, [true, false]);
    tracks.revoke();
    assert_eq!(tracks.report(b"400").unwrap().interrupted, [false, false]);
    tracks.stopping.set(tracks.report(b"100").unwrap());
    tracks.grant(CAMERA);
    let after = tracks.report(b"400").unwrap();
    assert_eq!(after.camera, State::Unverified);
    assert_eq!(after.interrupted, [false, false]);
    assert_eq!(after.stop_generation, 0);
    tracks.reset();
    assert_eq!(tracks.report(b"440").unwrap(), MediaCaptureState::default());
}

#[cfg(windows)]
#[test]
fn background_stop_needs_its_own_complete_device_readback() {
    let alpha = Tracks::default();
    let beta = Tracks::default();
    alpha.grant(MICROPHONE);
    alpha.leave();
    beta.grant(CAMERA);
    alpha.reported.set(alpha.report(b"020").unwrap());
    beta.reported.set(beta.report(b"100").unwrap());
    alpha.revoke();
    alpha.stopping.set(alpha.reported.get());
    let request = alpha.begin_stop();
    alpha.reported.set(alpha.report(b"000").unwrap());
    assert_eq!(alpha.reported.get().microphone, State::Unverified);
    assert!(!beta.confirm_stop(&request, "ended:0:1:2"));
    assert!(alpha.confirm_stop(&request, "ended:0:1:2"));
    assert!(!alpha.reported.get().is_capturing());
    assert!(!alpha.report(b"000").unwrap().is_capturing());
    assert!(alpha.require_prompt(MICROPHONE));
    assert_eq!(beta.reported.get().camera, State::Active);
    assert!(!alpha.confirm_stop(&request, "ended:0:1:2"));
}

#[cfg(windows)]
#[test]
fn missing_grants_frames_and_stale_stops_cannot_clear_capture() {
    let tracks = Tracks::default();
    tracks.grant(CAMERA | MICROPHONE);
    tracks.grant(MICROPHONE);
    tracks.reported.set(tracks.report(b"111").unwrap());
    tracks.revoke();
    tracks.stopping.set(tracks.reported.get());
    for bad in ["000", "ended:1:1:3", "ended:2:1:3", "ended:1:2:3extra"] {
        assert!(!tracks.confirm_stop(&tracks.begin_stop(), bad));
    }
    let first = tracks.begin_stop();
    let second = tracks.begin_stop();
    assert!(!tracks.confirm_stop(&first, "ended:1:2:3"));
    assert!(tracks.confirm_stop(&second, "ended:1:2:3"));
    assert_eq!(tracks.report(b"000").unwrap().screen, State::Unverified);

    tracks.grant(CAMERA);
    tracks.reported.set(tracks.report(b"100").unwrap());
    tracks.revoke();
    tracks.stopping.set(tracks.reported.get());
    let stale = tracks.begin_stop();
    tracks.grant(CAMERA);
    assert!(!tracks.confirm_stop(&stale, "ended:3:2:1"));
    tracks.frame(CAMERA);
    tracks.revoke();
    assert!(!tracks.confirm_stop(&tracks.begin_stop(), "ended:3:2:1"));
    assert_eq!(tracks.reported.get().camera, State::Active);
}

#[cfg(windows)]
#[test]
fn a_stop_reply_cannot_clear_another_kind_observed_in_flight() {
    let tracks = Tracks::default();
    tracks.grant(MICROPHONE);
    tracks.stopping.set(tracks.report(b"010").unwrap());
    tracks.revoke();
    let request = tracks.begin_stop();
    tracks.reported.set(tracks.report(b"101").unwrap());
    assert!(tracks.confirm_stop(&request, "ended:0:1:2"));
    assert_eq!(tracks.reported.get(), tracks.report(b"101").unwrap());
}

#[cfg(windows)]
#[test]
fn repeated_camera_stops_require_the_full_document_count_and_a_live_original() {
    let tracks = Tracks::default();
    tracks.grant(CAMERA);
    tracks.reported.set(tracks.report(b"100").unwrap());
    tracks.reported.set(tracks.report(b"000").unwrap());
    assert!(tracks.granted(CAMERA));
    for n in 2_u16..=4 {
        tracks.grant(CAMERA);
        tracks.reported.set(tracks.report(b"100").unwrap());
        tracks.revoke();
        tracks.stopping.set(tracks.reported.get());
        let request = tracks.begin_stop();
        tracks.reported.set(tracks.report(b"000").unwrap());
        assert_eq!(tracks.reported.get().camera, State::Unverified);
        assert!(tracks.confirm_stop(&request, &format!("ended:{n}:0:1")));
        assert!(!tracks.reported.get().is_capturing());
        assert_eq!(tracks.reported.get().stop_generation, n - 1);
        assert!(tracks.require_prompt(CAMERA));
    }
}

#[cfg(windows)]
#[test]
fn a_new_allow_needs_independent_proof_of_the_revoked_tracks() {
    let tracks = Tracks::default();
    tracks.grant(CAMERA);
    tracks.grant(CAMERA);
    tracks.stopping.set(tracks.report(b"100").unwrap());
    tracks.revoke();
    let stop = tracks.begin_stop();
    tracks.reported.set(tracks.report(b"000").unwrap());
    assert!(!tracks.confirm_stop(&stop, "ended:1:0:1"));
    assert!(!tracks.confirm_stop(&tracks.begin_stop(), "ended:2:0:0"));
    assert_eq!(tracks.reported.get().camera, State::Unverified);
    assert!(!tracks.confirm_retired([2, 0], "retired:2:0"));
    tracks.grant(CAMERA);
    tracks.reported.set(tracks.report(b"100").unwrap());
    for bad in ["000", "ended:2:0:1", "retired:1:0", "retired:3:0"] {
        assert!(!tracks.confirm_retired([3, 0], bad));
    }
    assert_eq!(tracks.reported.get().stop_generation, 0);
    assert!(tracks.confirm_retired([3, 0], "retired:2:0"));
    assert_eq!(tracks.reported.get().camera, State::Active);
    assert_eq!(tracks.reported.get().stop_generation, 1);
    assert!(!tracks.confirm_retired([3, 0], "retired:2:0"));
    tracks.revoke();
    tracks.stopping.set(tracks.reported.get());
    assert!(tracks.confirm_stop(&tracks.begin_stop(), "ended:3:0:1"));
    assert!(!tracks.reported.get().is_capturing());
}

#[cfg(windows)]
#[test]
fn stale_or_framed_renewals_cannot_clear_an_unverified_stop() {
    let tracks = Tracks::default();
    tracks.grant(CAMERA);
    tracks.stopping.set(tracks.report(b"100").unwrap());
    tracks.revoke();
    tracks.reported.set(tracks.report(b"000").unwrap());
    tracks.grant(CAMERA);
    tracks.grant(MICROPHONE);
    assert!(!tracks.confirm_retired([2, 0], "retired:1:0"));
    tracks.frame(MICROPHONE);
    assert!(!tracks.confirm_retired([2, 1], "retired:1:0"));
    assert_eq!(tracks.reported.get().camera, State::Unverified);
}
