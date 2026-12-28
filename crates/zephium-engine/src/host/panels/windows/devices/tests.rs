use super::*;

struct Page {
    tracks: Rc<Tracks>,
    panels: Panels,
    access: Arc<()>,
    cards: Rc<RefCell<Vec<PanelRequest>>>,
    answers: Rc<RefCell<Vec<(u64, bool)>>>,
}

impl Page {
    fn new() -> Self {
        let visible = Arc::new(AtomicBool::new(true));
        let cards = Rc::new(RefCell::new(Vec::new()));
        let sent = cards.clone();
        let panels = Panels {
            item: Rc::new(Cell::new(ItemId::generate())),
            permit: EventPermit::bound(&visible),
            navigation: committed_page(),
            visible,
            handler: Rc::new(move |p| sent.borrow_mut().push(p)),
        };
        let tracks = Rc::new(Tracks::default());
        tracks.commit(panels.navigation.current_committed().unwrap());
        Self {
            tracks,
            panels,
            access: Arc::new(()),
            cards,
            answers: Default::default(),
        }
    }

    fn enter(&self) {
        self.tracks.surface(Some(Arc::downgrade(&self.access)));
    }

    fn request(&self, mask: u8, frame: Frame, issued: Instant) {
        let ticket = self.tracks.pending.serial.get() + 1;
        let answers = self.answers.clone();
        let kind = match mask {
            CAMERA => COREWEBVIEW2_PERMISSION_KIND_CAMERA,
            MICROPHONE => COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            _ => panic!("expected one device"),
        };
        request(
            &self.panels,
            &self.tracks,
            frame,
            kind,
            Some("https://page.example/frame"),
            issued,
            || {
                Ok(Box::new(move |allow| {
                    answers.borrow_mut().push((ticket, allow));
                    true
                }))
            },
        )
        .unwrap();
    }

    fn turn(&self) {
        // Deliver the scheduled UI turn without a window or a message loop.
        assert!(self.tracks.pending.wake.take().is_some());
        pump(&self.tracks, |_| true);
    }

    fn card(&self, expected: Kind) -> PanelRequest {
        let mut cards = self.cards.take();
        assert_eq!(cards.len(), 1);
        let card = cards.pop().unwrap();
        assert!(matches!(&card.panel, Panel::Device { origin, kind, .. }
            if *kind == expected && origin.as_str() == "https://page.example"));
        card
    }
}

#[test]
fn unknown_kinds_and_foreign_frames_are_refused_before_deferring() {
    let page = Page::new();
    for (kind, uri) in [
        (
            COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION,
            "https://page.example/",
        ),
        (
            COREWEBVIEW2_PERMISSION_KIND_CAMERA,
            "https://other.example/",
        ),
        (
            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            "https://page.example:444/",
        ),
        (COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, "null"),
    ] {
        request(
            &page.panels,
            &page.tracks,
            Some(Rc::new(Cell::new(true))),
            kind,
            Some(uri),
            Instant::now(),
            || panic!("unexpected native deferral"),
        )
        .unwrap();
    }
}

#[test]
fn one_card_settles_both_deferrals_in_either_order() {
    for first in [CAMERA, MICROPHONE] {
        for allow in [true, false] {
            let page = Page::new();
            page.enter();
            let at = Instant::now() - JOIN;
            page.request(first, None, at);
            page.request(BOTH ^ first, None, at);
            assert!(page.cards.borrow().is_empty());
            page.turn();
            let card = page.card(Kind::CameraAndMicrophone);
            assert!(card.finish(if allow { Reply::Accept } else { Reply::Cancel }));
            assert_eq!(page.answers.take(), [(1, allow), (2, allow)]);
            assert_eq!(page.tracks.granted(BOTH), allow);
            page.tracks.leave();
            assert!(page.answers.borrow().is_empty());
        }
    }
}

#[test]
fn a_published_answer_never_expands_to_a_later_device() {
    let page = Page::new();
    page.enter();
    let at = Instant::now() - JOIN;
    page.request(MICROPHONE, None, at);
    page.turn();
    let mic = page.card(Kind::Single(PagePermissionKind::Microphone));
    page.request(CAMERA, None, at);
    page.turn();
    assert!(page.cards.borrow().is_empty());
    assert!(mic.finish(Reply::Accept));
    assert_eq!(page.answers.take(), [(1, true)]);
    page.turn();
    drop(page.card(Kind::Single(PagePermissionKind::Camera)));
    assert_eq!(page.answers.take(), [(2, false)]);
    assert!(!page.tracks.granted(CAMERA));
}

#[test]
fn a_single_frame_microphone_waits_for_entry_then_refuses_on_card_close() {
    let page = Page::new();
    page.request(
        MICROPHONE,
        Some(Rc::new(Cell::new(true))),
        Instant::now() - JOIN,
    );
    page.turn();
    assert!(page.cards.borrow().is_empty() && page.answers.borrow().is_empty());
    page.enter();
    page.turn();
    drop(page.card(Kind::Single(PagePermissionKind::Microphone)));
    assert_eq!(page.answers.take(), [(1, false)]);
}

#[test]
fn a_frame_can_ask_before_first_paint_and_without_its_own_focus() {
    let page = Page::new();
    let frame = Rc::new(Cell::new(true));
    let at = Instant::now() - JOIN;
    page.request(MICROPHONE, Some(frame.clone()), at);
    page.request(CAMERA, Some(frame), at);
    page.turn();
    assert!(page.cards.borrow().is_empty() && page.answers.borrow().is_empty());
    page.tracks.commit(page.tracks.epoch.get().unwrap());
    page.enter();
    page.turn();
    assert!(page.card(Kind::CameraAndMicrophone).finish(Reply::Accept));
    assert_eq!(page.answers.take(), [(1, true), (2, true)]);
}

#[test]
fn different_frames_and_distant_events_never_pair() {
    for other in [None, Some(Rc::new(Cell::new(true)))] {
        let page = Page::new();
        page.enter();
        let frame = Rc::new(Cell::new(true));
        let at = Instant::now() - JOIN;
        page.request(MICROPHONE, Some(frame.clone()), at);
        page.request(CAMERA, other, at);
        page.turn();
        let old = page.card(Kind::Single(PagePermissionKind::Microphone));
        retire_frame(&page.tracks, &frame);
        assert!(!old.finish(Reply::Accept));
        page.turn();
        assert!(page
            .card(Kind::Single(PagePermissionKind::Camera))
            .finish(Reply::Accept));
        assert_eq!(page.answers.take(), [(1, false), (2, true)]);
    }
    let page = Page::new();
    page.enter();
    let at = Instant::now() - JOIN;
    page.request(CAMERA, None, at - JOIN - JOIN);
    page.request(MICROPHONE, None, at);
    page.turn();
    drop(page.card(Kind::Single(PagePermissionKind::Camera)));
    page.turn();
    drop(page.card(Kind::Single(PagePermissionKind::Microphone)));
    assert_eq!(page.answers.take(), [(1, false), (2, false)]);
}

#[test]
fn a_background_renewal_passes_a_waiting_camera_and_stop_requires_a_new_answer() {
    let page = Page::new();
    page.tracks.grant(MICROPHONE);
    let at = Instant::now() - JOIN;
    page.request(CAMERA, None, at - JOIN - JOIN);
    page.request(MICROPHONE, None, at);
    page.turn();
    assert_eq!(page.answers.take(), [(2, true)]);
    assert!(page.cards.borrow().is_empty());
    page.enter();
    page.turn();
    let camera = page.card(Kind::Single(PagePermissionKind::Camera));
    page.tracks.revoke();
    assert!(!camera.finish(Reply::Accept));
    assert_eq!(page.answers.take(), [(1, false)]);
    page.request(MICROPHONE, None, at);
    page.turn();
    let mic = page.card(Kind::Single(PagePermissionKind::Microphone));
    assert!(matches!(
        mic.panel,
        Panel::Device {
            require_prompt: true,
            ..
        }
    ));
    drop(mic);
    assert_eq!(page.answers.take(), [(3, false)]);
}

#[test]
fn a_failed_completion_cannot_grant_the_pair_or_leave_the_other_half_pending() {
    let page = Page::new();
    page.enter();
    let at = Instant::now() - JOIN;
    let answers = page.answers.clone();
    request(
        &page.panels,
        &page.tracks,
        None,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        Some("https://page.example/"),
        at,
        || {
            Ok(Box::new(move |allow| {
                answers.borrow_mut().push((1, allow));
                false
            }))
        },
    )
    .unwrap();
    page.request(CAMERA, None, at);
    page.turn();
    page.card(Kind::CameraAndMicrophone).finish(Reply::Accept);
    assert_eq!(page.answers.take(), [(1, true), (2, false)]);
    assert!(!page.tracks.granted(CAMERA) && !page.tracks.granted(MICROPHONE));
}

#[test]
fn overflow_and_page_close_settle_every_outstanding_call_once() {
    let page = Page::new();
    let at = Instant::now() - JOIN;
    for _ in 0..6 {
        page.request(MICROPHONE, None, at);
    }
    assert_eq!(page.answers.take(), [(5, false), (6, false)]);
    page.panels.permit.revoke();
    page.tracks.leave();
    drop(page.tracks);
    assert_eq!(
        page.answers.take(),
        [(1, false), (2, false), (3, false), (4, false)]
    );
}

#[test]
fn leaving_before_entry_refuses_without_a_late_card() {
    let page = Page::new();
    page.request(MICROPHONE, None, Instant::now() - JOIN);
    page.turn();
    page.tracks.surface(None);
    page.enter();
    pump(&page.tracks, |_| true);
    assert!(page.cards.borrow().is_empty());
    assert_eq!(page.answers.take(), [(1, false)]);
}

#[test]
fn dismiss_navigation_window_loss_and_retirement_each_refuse_once() {
    for case in [
        "dismiss", "navigate", "leave", "window", "profile", "timeout",
    ] {
        let page = Page::new();
        page.enter();
        let at = Instant::now() - JOIN;
        page.request(MICROPHONE, None, at);
        page.request(CAMERA, None, at);
        page.turn();
        let card = page.card(Kind::CameraAndMicrophone);
        match case {
            "dismiss" => drop(card),
            "navigate" => {
                page.panels
                    .navigation
                    .begin("https://page.example/next")
                    .unwrap();
                assert!(!card.finish(Reply::Accept));
            }
            "leave" => {
                page.tracks.surface(None);
                assert!(!card.finish(Reply::Accept));
            }
            "window" => {
                page.tracks.leave();
                assert!(!card.finish(Reply::Accept));
            }
            "profile" => {
                page.panels.permit.revoke();
                drop(page.tracks);
                assert!(!card.finish(Reply::Accept));
            }
            _ => {
                page.tracks.pending.cancel(|p| p.ticket == 1);
                assert!(!card.finish(Reply::Accept));
            }
        }
        assert_eq!(page.answers.take(), [(1, false), (2, false)], "{case}");
    }
}
