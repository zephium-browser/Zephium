use super::*;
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

impl CardPages {
    pub(crate) fn withdraw_device(&mut self, card: CardId) {
        if self
            .live
            .get(&card)
            .and_then(|p| p.prompt.as_ref())
            .is_some_and(|(_, _, q)| q.device())
        {
            self.withdraw(card);
            if let Some(page) = self.live.get_mut(&card) {
                page.admission(self.active, &self.engine);
            }
        }
    }

    pub fn panel(&mut self) {
        let Ok(request) = self.panels.try_recv() else {
            return;
        };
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
            camera,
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
            let kind = if *camera {
                PagePermissionKind::Camera
            } else {
                PagePermissionKind::Microphone
            };
            if let Some(decision) = catalog
                .decision(origin, kind)
                .and_then(|d| saved_answer(d, *require_prompt))
            {
                if !self.private && decision == RememberedPagePermission::Allow {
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
                (time.elapsed() >= Duration::from_secs(120)
                    || p.panel.as_ref().is_some_and(|r| !r.current()))
                .then_some(*ticket)
            })
            .collect::<Vec<_>>();
        let changed = !expired.is_empty();
        for ticket in expired {
            self.answer(ticket, Answer::Deny);
        }
        changed
    }
    pub(super) fn publish_prompts(&self) {
        let Some(publish) = &self.prompts else { return };
        let mut entries: Vec<_> = self
            .live
            .iter()
            .filter_map(|(&card, p)| {
                let (ticket, issued, question) = p.prompt.as_ref()?;
                (p.visible
                    && issued.elapsed() < Duration::from_secs(120)
                    && p.panel.as_ref().is_none_or(PanelRequest::current))
                .then(|| Prompt {
                    card,
                    ticket: *ticket,
                    question: question.clone(),
                })
            })
            .collect();
        entries.sort_by_key(|p| p.ticket.id());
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
            Question::Download(r) => self
                .engine
                .answer_download_permission(item, r.request, false),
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
                self.engine
                    .answer_http_auth(item, r.request, Some(credentials))
            }
            (Question::Download(r), Answer::AllowOnce) => self
                .engine
                .answer_download_permission(item, r.request, true),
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
