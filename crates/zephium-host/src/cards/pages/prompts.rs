use super::*;
use zephium_core::permissions::DownloadAnswer;

/// How long a question waits for the person.
const ANSWER: Duration = Duration::from_secs(120);

#[cfg(windows)]
fn device_answer(
    kind: PagePermissionRequestKind,
    private: bool,
    require_prompt: bool,
    decision: impl Fn(PagePermissionKind) -> Option<RememberedPagePermission>,
) -> Option<RememberedPagePermission> {
    use PagePermissionKind::{Camera, Microphone};
    use RememberedPagePermission::{Allow, Deny};
    let mut allowed = 0;
    for device in [Camera, Microphone]
        .into_iter()
        .filter(|d| kind.contains(*d))
    {
        match decision(device).and_then(|d| saved_answer(d, require_prompt)) {
            Some(Deny) => return Some(Deny),
            Some(Allow) if !private => allowed += 1,
            _ => {}
        }
    }
    (allowed == kind.len()).then_some(Allow)
}

#[cfg(windows)]
#[test]
fn both_devices_need_a_yes_and_either_can_block_the_call() {
    use PagePermissionKind::Camera;
    use PagePermissionRequestKind::CameraAndMicrophone;
    use RememberedPagePermission::{Allow, Deny};
    let answer = |camera, mic, private, stopped| {
        device_answer(CameraAndMicrophone, private, stopped, |d| {
            if d == Camera {
                camera
            } else {
                mic
            }
        })
    };
    assert_eq!(answer(Some(Allow), None, false, false), None);
    assert_eq!(answer(None, Some(Allow), false, false), None);
    assert_eq!(answer(Some(Allow), Some(Allow), false, false), Some(Allow));
    assert_eq!(answer(Some(Allow), Some(Allow), true, false), None);
    assert_eq!(answer(Some(Allow), Some(Allow), false, true), None);
    assert_eq!(answer(Some(Deny), Some(Allow), false, false), Some(Deny));
    assert_eq!(answer(None, Some(Deny), true, true), Some(Deny));
}

impl Question {
    fn device(&self) -> bool {
        match self {
            Question::Permission(r) => {
                r.kind.contains(PagePermissionKind::Camera)
                    || r.kind.contains(PagePermissionKind::Microphone)
            }
            #[cfg(windows)]
            Question::Panel(Panel::Device { .. }) => true,
            _ => false,
        }
    }
}

impl Resident {
    fn take_device(&mut self) -> Option<Question> {
        if !self.prompt.as_ref()?.2.device() {
            return None;
        }
        // Dropping the native panel refuses the request on Windows.
        self.panel.take();
        self.permission_revision = None;
        self.prompt.take().map(|(_, _, question)| question)
    }
}

impl CardPages {
    pub(crate) fn withdraw_device(&mut self, card: CardId) {
        if let Some(page) = self.live.get_mut(&card)
            && let Some(question) = page.take_device()
        {
            let item = page.item;
            page.admission(self.active, &self.engine);
            self.deny(item, &question);
            self.publish_prompts();
        }
    }

    pub fn panel(&mut self) {
        let Ok(request) = self.panels.try_recv() else {
            return;
        };
        // A frame may have navigated while its old card was on screen. The
        // next live question can arrive before the expiry check removes it.
        #[cfg(windows)]
        if let Some((&card, _)) = self.live.iter().find(|(_, p)| {
            p.panel
                .as_ref()
                .is_some_and(|r| matches!(r.panel, Panel::Device { .. }) && !r.current())
        }) {
            self.withdraw_device(card);
        }
        #[cfg(all(windows, debug_assertions, feature = "notice-check"))]
        if matches!(request.panel, Panel::Notifications { .. }) {
            let page = self.live.values().find(|r| r.item == request.item);
            println!(
                "SEEN notification host active={} current={} busy={} visible={} prompt={}",
                self.active,
                request.current(),
                self.live.values().any(|r| r.panel.is_some()),
                page.is_some_and(|p| p.visible),
                page.is_some_and(|p| p.prompt.is_some())
            );
        }
        if !self.active || !request.current() || self.live.values().any(|r| r.panel.is_some()) {
            return;
        }
        let Some(p) = self
            .live
            .values_mut()
            .find(|r| r.item == request.item && r.visible && r.prompt.is_none())
        else {
            return;
        };
        // The engine also uses ephemeral storage for ordinary temporary
        // sessions. Only the owning window knows whether it is private.
        #[cfg(windows)]
        if let Panel::Notifications { origin } = &request.panel {
            let catalog = self.permissions.borrow();
            let Some(catalog) = catalog.as_ref() else {
                return;
            };
            if self.private
                || p.anonymous
                || catalog.decision(origin, PagePermissionKind::Notifications)
                    == Some(RememberedPagePermission::Deny)
            {
                return;
            }
            p.permission_revision = Some(catalog.revision());
        }
        #[cfg(windows)]
        if let Panel::Device {
            origin,
            kind,
            require_prompt,
        } = &request.panel
        {
            let catalog = self.permissions.borrow();
            let Some(catalog) = catalog.as_ref() else {
                return;
            };
            if p.anonymous || p.capture_access.is_none() {
                return;
            }
            if let Some(decision) = device_answer(*kind, self.private, *require_prompt, |device| {
                catalog.decision(origin, device)
            }) {
                if decision == RememberedPagePermission::Allow {
                    request.finish(Reply::Accept);
                }
                return;
            }
            p.permission_revision = Some(catalog.revision());
        }
        #[cfg(windows)]
        if let Panel::Location { origin } = &request.panel {
            let catalog = self.permissions.borrow();
            let Some(revision) =
                location_revision(self.private, p.anonymous, catalog.as_deref(), origin)
            else {
                return;
            };
            p.permission_revision = Some(revision);
        }
        self.serial += 1;
        p.prompt = Some((
            Ticket(self.serial),
            Instant::now(),
            Question::Panel(request.panel.clone()),
        ));
        p.panel = Some(request);
        self.publish_prompts();
    }
    pub fn expire(&mut self) -> bool {
        if self.settings.has_changed().unwrap_or(false) {
            self.settings.mark_unchanged();
            self.keep_sign_ins();
            self.sleep_hidden();
        }
        let settings = self.settings.borrow().value.clone();
        let delay = settings.sleep_after();
        for card in self
            .live
            .iter()
            .filter(|(_, p)| {
                !p.visible && p.hidden_since.elapsed() >= delay && settings.may_sleep(&p.url)
            })
            .map(|(&card, _)| card)
            .collect::<Vec<_>>()
        {
            self.discard(card);
        }
        for page in self.live.values_mut() {
            if page.prompt.is_none() && page.sign_in.as_ref().is_some_and(sign_in::Sent::expired) {
                page.sign_in = None;
            }
        }
        let expired = self
            .live
            .values()
            .filter_map(|p| {
                let (ticket, time, _) = p.prompt.as_ref()?;
                (time.elapsed() >= ANSWER || p.panel.as_ref().is_some_and(|r| !r.current()))
                    .then_some(*ticket)
            })
            .collect::<Vec<_>>();
        let changed = !expired.is_empty();
        for ticket in expired {
            self.answer(ticket, Answer::Deny);
        }
        self.look_when_due();
        changed
    }
    /// Asks for `expire` when the next page may rest or the next question ends.
    pub(super) fn look_when_due(&self) {
        let settings = self.settings.borrow().value.clone();
        let delay = settings.sleep_after();
        let next = self
            .live
            .values()
            .filter_map(|p| {
                let ends = match &p.prompt {
                    // The page can withdraw what a panel asks at any time.
                    Some(_) if p.panel.is_some() => Some(Duration::from_secs(5)),
                    Some((_, issued, _)) => Some(ANSWER.saturating_sub(issued.elapsed())),
                    None => p.sign_in.as_ref().map(sign_in::Sent::left),
                };
                let rests = (!p.visible && !p.own && settings.may_sleep(&p.url)).then(|| {
                    let hidden = p.hidden_since.elapsed();
                    if hidden < delay {
                        delay - hidden
                    } else {
                        // Something holds it awake. Try again, less and less often.
                        (hidden - delay)
                            .clamp(Duration::from_secs(30), Duration::from_secs(15 * 60))
                    }
                });
                ends.into_iter().chain(rests).min()
            })
            .min();
        if let Some(next) = next {
            crate::moments::look_again(next.max(Duration::from_secs(1)));
        }
    }
    pub(super) fn publish_prompts(&self) {
        self.look_when_due();
        let Some(publish) = &self.prompts else { return };
        let mut entries: Vec<_> = self
            .live
            .iter()
            .filter_map(|(&card, p)| {
                let (ticket, issued, question) = p.prompt.as_ref()?;
                (p.visible
                    && issued.elapsed() < ANSWER
                    && p.panel.as_ref().is_none_or(PanelRequest::current))
                .then(|| Prompt {
                    card,
                    ticket: *ticket,
                    question: question.clone(),
                })
            })
            .collect();
        entries.sort_by_key(|p| p.ticket.id());
        #[cfg(all(windows, debug_assertions, feature = "notice-check"))]
        if entries
            .iter()
            .any(|p| matches!(p.question, Question::Panel(Panel::Notifications { .. })))
        {
            println!("SEEN notification host publishing");
        }
        publish(entries);
    }
    pub(super) fn deny(&self, item: ItemId, q: &Question) -> bool {
        let status = match q {
            Question::Permission(r) => self.engine.settle_page_permission_request(
                self.partition.profile(),
                item,
                r.id,
                PagePermissionRequestSettlement::Deny,
            ),
            Question::SignIn(r) => self.engine.answer_http_auth(item, r.request, None),
            Question::Download(r) => {
                self.engine
                    .answer_download_permission(item, r.request, DownloadAnswer::Refuse)
            }
            _ => return true,
        };
        status == NativeDispatch::Scheduled
    }
    pub(crate) fn answer(&mut self, ticket: Ticket, answer: Answer) -> bool {
        let result = self.resolve(ticket, answer);
        for page in self.live.values_mut() {
            page.admission(self.active, &self.engine);
        }
        self.publish_prompts();
        result
    }
    fn resolve(&mut self, ticket: Ticket, answer: Answer) -> bool {
        let Some(p) = self
            .live
            .values_mut()
            .find(|p| p.prompt.as_ref().is_some_and(|v| v.0 == ticket))
        else {
            return false;
        };
        let Some((_, issued, q)) = p.prompt.take() else {
            return false;
        };
        let item = p.item;
        let panel = p.panel.take();
        let device = q.device();
        if !self.active
            || (device && p.capture_access.is_none())
            || matches!(&q,Question::Permission(_) if self.permissions.borrow().as_ref().is_none_or(|c|Some(c.revision())!=p.permission_revision))
            || !p.visible
            || issued.elapsed() >= Duration::from_secs(120)
            || matches!(answer, Answer::Deny)
        {
            if matches!(q, Question::KeepPassword { .. }) {
                self.keep_answer(item, Answer::Deny);
            }
            return self.deny(item, &q) && matches!(answer, Answer::Deny);
        }
        #[cfg(windows)]
        if matches!(
            &q,
            Question::Panel(
                Panel::Location { .. } | Panel::Notifications { .. } | Panel::Device { .. }
            )
        ) && self
            .permissions
            .borrow()
            .as_ref()
            .is_none_or(|c| Some(c.revision()) != p.permission_revision)
        {
            return false;
        }
        if let (Question::Panel(kind), Some(request)) = (&q, panel) {
            let response = match (kind, answer) {
                (
                    Panel::Dialog {
                        kind: Dialog::Prompt(_),
                        ..
                    },
                    Answer::Text(text),
                ) => Reply::Text(text),
                (
                    Panel::Dialog {
                        kind: Dialog::Prompt(_),
                        ..
                    },
                    _,
                ) => return false,
                (_, Answer::AllowOnce) => Reply::Accept,
                _ => return false,
            };
            return request.finish(response);
        }
        let status = match (&q, answer) {
            (Question::Permission(r), Answer::AllowOnce) if !r.blocked_by_system => {
                self.engine.settle_page_permission_request(
                    self.partition.profile(),
                    item,
                    r.id,
                    PagePermissionRequestSettlement::Allow,
                )
            }
            (Question::SignIn(r), Answer::SignIn(credentials)) => {
                // Our own requests pass the proxy with what was typed for it,
                // never out of a private window.
                if r.proxy && matches!(self.partition, Partition::Persistent(_)) {
                    zephium_public_fetch::remember_proxy_sign_in(&r.host, credentials.clone());
                }
                self.engine
                    .answer_http_auth(item, r.request, Some(credentials))
            }
            (Question::Download(r), Answer::AllowOnce) => {
                self.engine
                    .answer_download_permission(item, r.request, DownloadAnswer::Save)
            }
            (Question::Download(r), Answer::Never) => {
                self.engine
                    .answer_download_permission(item, r.request, DownloadAnswer::Never)
            }
            (
                Question::Certificate {
                    url,
                    can_continue: true,
                    ..
                },
                Answer::AllowOnce,
            ) => {
                self.serial += 1;
                return certificates::may_continue(url)
                    && self
                        .engine
                        .allow_certificate_exception(item, url.to_string())
                        == NativeDispatch::Scheduled
                    && self
                        .engine
                        .navigate(item, url.as_str(), NavigationRequestId(self.serial));
            }
            (Question::KeepPassword { .. }, answer) => return self.keep_answer(item, answer),
            (Question::Unresponsive, Answer::EndProcess) => self.engine.end_unresponsive_page(item),
            _ => {
                self.deny(item, &q);
                return false;
            }
        };
        status == NativeDispatch::Scheduled
    }
}

#[cfg(windows)]
fn location_revision(
    private: bool,
    anonymous: bool,
    catalog: Option<&PagePermissionCatalog>,
    origin: &PageOrigin,
) -> Option<PagePermissionCatalogRevision> {
    let catalog = catalog?;
    if private
        || anonymous
        || catalog.decision(origin, PagePermissionKind::Geolocation)
            == Some(RememberedPagePermission::Deny)
    {
        return None;
    }
    Some(catalog.revision())
}

#[cfg(windows)]
#[test]
fn location_respects_private_and_public_cards_and_saved_refusals() {
    let site = PageOrigin::from_url(&Url::parse("https://site.example/").unwrap()).unwrap();
    let revision = PagePermissionCatalogRevision::INITIAL;
    let empty = PagePermissionCatalog::new(revision, vec![]).unwrap();
    assert_eq!(
        location_revision(false, false, Some(&empty), &site),
        Some(revision)
    );
    assert_eq!(location_revision(true, false, Some(&empty), &site), None);
    assert_eq!(location_revision(false, true, Some(&empty), &site), None);
    assert_eq!(location_revision(false, false, None, &site), None);
    let refused = PagePermissionCatalog::new(
        revision,
        vec![PagePermissionGrant {
            id: zephium_core::ids::PagePermissionGrantId::generate(),
            revision: PagePermissionGrantRevision::INITIAL,
            origin: site.clone(),
            kind: PagePermissionKind::Geolocation,
            decision: RememberedPagePermission::Deny,
        }],
    )
    .unwrap();
    assert_eq!(location_revision(false, false, Some(&refused), &site), None);
}

#[tokio::test]
async fn closing_a_private_page_revokes_both_devices_and_rejects_a_second_answer() {
    let (dir, _keep) = ProfileDirectory::throwaway().unwrap();
    let owner = Profile::prepare(dir).await.unwrap();
    let mut page = Resident::new(
        ItemId::generate(),
        false,
        Weak::new(),
        owner.settings.feed(),
    );
    let request = PagePermissionRequest {
        id: PagePermissionRequestId::new(1).unwrap(),
        origin: PageOrigin::from_url(&Url::parse("https://example.org").unwrap()).unwrap(),
        kind: PagePermissionRequestKind::CameraAndMicrophone,
        blocked_by_system: false,
    };
    page.permission_revision = PagePermissionCatalogRevision::new(9);
    page.prompt = Some((
        Ticket(1),
        Instant::now(),
        Question::Permission(request.clone()),
    ));
    assert!(matches!(page.take_device(), Some(Question::Permission(q)) if q == request));
    assert!(page.prompt.is_none() && page.permission_revision.is_none());
    assert!(page.take_device().is_none());
    page.prompt = Some((Ticket(2), Instant::now(), Question::Unresponsive));
    assert!(page.take_device().is_none() && page.prompt.is_some());
    assert!(owner.close().await);
}
