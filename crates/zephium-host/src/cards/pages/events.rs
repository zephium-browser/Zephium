use super::*;
impl CardPages {
    /// Retire the exact discarded view without sending a second close.
    pub fn observe(&mut self, event: &EngineEvent) -> Option<CardId> {
        use EngineEvent::*;
        let id = match event {
            // Refuse any mutation not admitted by the window’s current surface.
            ExtensionBrowserRequested { request } => {
                use zephium_core::extensions::{
                    ExtensionBrowserRequestRejection, ExtensionBrowserRequestSettlement,
                };
                let _ = self.engine.settle_extension_browser_request(
                    request.profile(),
                    request.id(),
                    ExtensionBrowserRequestSettlement::Rejected(
                        ExtensionBrowserRequestRejection::Unsupported,
                    ),
                    None,
                );
                return None;
            }
            WebExtensionDataRequested(request) => {
                use zephium_core::{
                    extension_data::{ExtensionDataCall, ExtensionDataReply, HistoryRequest},
                    ports::store::Store,
                };
                // The native API checks the calling context's live permission.
                // This boundary separately restricts the store, operation and cost.
                let mut reply = ExtensionDataReply::Unavailable;
                if !self.private
                    && request.profile == self.profile()
                    && request.call.validate()
                    && let ExtensionDataCall::History(
                        query @ (HistoryRequest::Search { .. }
                        | HistoryRequest::Address { .. }
                        | HistoryRequest::Visits { .. }
                        | HistoryRequest::MostVisited { .. }),
                    ) = &request.call
                {
                    static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
                    if let Ok(permit) = READS.try_acquire() {
                        let query = query.clone();
                        let (profile, number) = (request.profile, request.request);
                        let (store, engine) = (self.store.clone(), self.engine.clone());
                        tokio::task::spawn_blocking(move || {
                            let _permit = permit;
                            let response = store.extension_history(profile, query);
                            let _ = engine.answer_web_extension_data(
                                profile,
                                number,
                                ExtensionDataReply::History(response),
                            );
                        });
                        return None;
                    }
                    reply = ExtensionDataReply::Busy;
                }
                let _ =
                    self.engine
                        .answer_web_extension_data(request.profile, request.request, reply);
                return None;
            }
            WebExtensionAccessRequested(request) => {
                let _ = self.engine.answer_web_extension_access(
                    request.profile,
                    request.request,
                    false,
                );
                return None;
            }
            WebExtensionAccessRemoved(removal) if removal.profile == self.partition.profile() => {
                webext::access_removed(
                    &self.extensions,
                    self.engine.clone(),
                    removal.as_ref().clone(),
                );
                return None;
            }
            FindResult { id, .. }
            | ZoomSettled { id, .. }
            | ZoomGesture { id, .. }
            | MediaChanged { id, .. }
            | DocumentRead { id, .. } => {
                if let Some(p) = self.live.values_mut().find(|p| p.item == *id) {
                    p.tools.observe(event)
                }
                return None;
            }
            SignInSent { id, sign_in } => {
                self.sign_in_sent(*id, sign_in.clone());
                return None;
            }
            SignInGone { id } => {
                self.sign_in_worked(*id, false);
                return None;
            }
            LoadingChanged { id, loading } => {
                self.sign_in_lands(*id, Some(!loading));
                *id
            }
            UrlChanged { id, .. }
            | PresentationPending { id, .. }
            | PresentationReady { id, .. }
            | TitleChanged { id, .. }
            | MediaCaptureChanged { id, .. }
            | AudioChanged { id, .. }
            | DiscardSafety { id, .. }
            | ViewDiscarded { id, .. }
            | ViewDiscardRefused { id, .. }
            | PermissionRequested { id, .. }
            | HttpAuthRequested { id, .. }
            | HttpAuthEnded { id, .. }
            | DownloadPermissionRequested { id, .. }
            | DownloadPermissionEnded { id, .. }
            | NavigationFailureReported { id, .. }
            | PageResponsiveness { id, .. } => *id,
            _ => return None,
        };
        let Some((&card, p)) = self.live.iter_mut().find(|(_, p)| p.item == id) else {
            match event {
                PermissionRequested {
                    profile, request, ..
                } => {
                    let _ = self.engine.settle_page_permission_request(
                        *profile,
                        id,
                        request.id,
                        PagePermissionRequestSettlement::Deny,
                    );
                }
                HttpAuthRequested { prompt, .. } => {
                    self.deny(id, &Question::SignIn(prompt.clone()));
                }
                DownloadPermissionRequested { prompt, .. } => {
                    self.deny(id, &Question::Download(prompt.clone()));
                }
                _ => {}
            }
            return None;
        };
        let anonymous = p.anonymous;
        let profile = self.partition.profile();
        if matches!(event,UrlChanged{url,..} if url!=&p.url)
            || matches!(event,PresentationPending{navigation,..}|PresentationReady{navigation,..} if Some(*navigation)!=p.document)
        {
            p.acknowledged = false;
            p.admission(false, &self.engine);
            p.tools.presented(false);
            self.visible.revoke(id)
        }
        if anonymous {
            match event {
                HttpAuthRequested { prompt, .. } => {
                    self.deny(id, &Question::SignIn(prompt.clone()));
                    return None;
                }
                DownloadPermissionRequested { prompt, .. } => {
                    self.deny(id, &Question::Download(prompt.clone()));
                    return None;
                }
                NavigationFailureReported { .. } => return None,
                _ => {}
            }
        }
        let record = |url: &str, trail: &mut Trail| {
            let found = trail.next(url);
            if anonymous
                || matches!(self.partition, Partition::Ephemeral(_))
                || url.len() > 8 * 1024
                || !navigation::is_allowed_str(url)
                || url == "about:blank"
            {
                return None;
            }
            let scope = if self.active {
                self.visible.history_scope(card)?
            } else {
                self.binding.scope.filter(|_| {
                    self.binding.pages.contains(&card) && !self.binding.anonymous.contains(&card)
                })?
            };
            self.history
                .upgrade()?
                .record(scope, card, url.to_owned(), found)
                .ok()
        };
        let q = match event {
            LoadingChanged { loading: false, .. } => {
                p.tools.observe(event);
                return None;
            }
            LoadingChanged { loading: true, .. } if p.panel.is_some() => None,
            UrlChanged { url, .. } => {
                if p.url == *url {
                    return None;
                }
                p.tools.reset();
                p.url = url.clone();
                p.own = navigation::extension_page(url).is_some();
                if p.own {
                    self.visible.stopped(card);
                }
                p.document = None;
                p.visit = record(url, &mut p.trail);
                None
            }
            TitleChanged { title, .. } => {
                if !anonymous
                    && title.len() <= 4096
                    && let Some(visit) = &p.visit
                    && let Some(history) = self.history.upgrade()
                {
                    let _ = history.title(visit.clone(), title.clone());
                }
                return None;
            }
            PresentationPending {
                navigation, url, ..
            }
            | PresentationReady {
                navigation, url, ..
            } => {
                if &p.url != url || p.document == Some(*navigation) {
                    return None;
                }
                if p.document.is_some() {
                    // A reload can commit a new document at the identical address.
                    p.visit = record(url, &mut p.trail);
                }
                if p.capture_document != Some(*navigation) {
                    p.capturing = false;
                    p.capture_document = Some(*navigation);
                }
                p.document = Some(*navigation);
                p.pdf = (p.local_pdf || crate::documents::web_pdf(url)).then(Arc::default);
                #[cfg(target_os = "macos")]
                if !anonymous
                    && !self.private
                    && let Some(origin) = Url::parse(url)
                        .ok()
                        .and_then(|u| PageOrigin::from_url(&u).ok())
                    && let Some(decision) = self.permissions.borrow().as_ref().and_then(|catalog| {
                        catalog.decision(&origin, PagePermissionKind::Notifications)
                    })
                {
                    self.engine.saved_notice_permission(
                        id,
                        *navigation,
                        origin,
                        decision == RememberedPagePermission::Allow,
                    );
                }
                p.tools.document(&self.engine, navigation.into_raw(), url);
                p.tools.remembers(
                    p.visit
                        .clone()
                        .filter(|_| !crate::cards::sensitive_page(url))
                        .map(|visit| (self.history.clone(), visit)),
                );
                None
            }
            MediaCaptureChanged {
                navigation, state, ..
            } if p.capture_document == Some(*navigation) => {
                p.capturing = state.is_capturing();
                if p.capturing
                    && let Some(probe) = p.probe.take()
                {
                    self.engine.cancel_discard(p.item, probe);
                }
                // A page that waited for this to end may rest now.
                crate::moments::look_again(Duration::from_secs(5));
                self.sleep_hidden();
                return None;
            }
            AudioChanged { audible, .. } => {
                p.audible = *audible;
                // A page that waited for this to end may rest now.
                crate::moments::look_again(Duration::from_secs(5));
                self.sleep_hidden();
                return None;
            }
            DiscardSafety {
                probe, can_discard, ..
            } => {
                if p.probe == Some(*probe)
                    && (!can_discard
                        || !self.settings.borrow().value.may_sleep(&p.url)
                        || p.visible
                        || p.audible
                        || p.capturing
                        || p.prompt.is_some()
                        || p.pdf
                            .as_ref()
                            .is_some_and(|input| input.revision().is_some())
                        || p.picker.available_permits() == 0
                        || self.visible.in_use(id)
                        || !self.engine.discard_view(id, *probe))
                {
                    p.probe = None
                }
                return None;
            }
            ViewDiscardRefused { probe, .. } => {
                if p.probe == Some(*probe) {
                    p.probe = None
                }
                return None;
            }
            ViewDiscarded { profile: owner, .. }
                if *owner
                    == if anonymous {
                        self.public.profile()
                    } else {
                        profile
                    } =>
            {
                self.discarded.insert(card, (*owner, id));
                const RESTING_BYTES: usize = 64 * 1024;
                while self.discarded.len() * size_of::<(CardId, ProfileId, ItemId)>()
                    > RESTING_BYTES
                {
                    if let Some((&old, _)) = self.discarded.first() {
                        self.release_resting(old);
                    }
                }
                self.forget(card);
                return Some(card);
            }
            PermissionRequested {
                profile: owner,
                navigation,
                require_prompt,
                request,
                ..
            } => {
                let origin = Url::parse(&p.url)
                    .ok()
                    .and_then(|u| PageOrigin::from_url(&u).ok());
                let device = request.kind.contains(PagePermissionKind::Camera)
                    || request.kind.contains(PagePermissionKind::Microphone);
                let valid = (!device || p.capture_access.is_some())
                    && *owner == profile
                    && self.active
                    && p.visible
                    && Some(*navigation) == p.document
                    && origin.as_ref() == Some(&request.origin);
                let mut granted = 0;
                let catalog = self.permissions.borrow_and_update();
                let mut denied = !valid || catalog.is_none();
                #[cfg(debug_assertions)]
                if denied {
                    // Which condition, never the site.
                    println!("SEEN permission turned down active={} visible={} document={} origin={} system={} catalog={}",
                        self.active, p.visible, Some(*navigation) == p.document,
                        origin.as_ref() == Some(&request.origin), request.blocked_by_system, catalog.is_some());
                }
                for grant in catalog
                    .iter()
                    .flat_map(|catalog| catalog.grants())
                    .filter(|g| g.origin == request.origin && request.kind.contains(g.kind))
                {
                    match saved_answer(grant.decision, *require_prompt) {
                        Some(RememberedPagePermission::Deny) => denied = true,
                        Some(RememberedPagePermission::Allow) if !self.private => granted += 1,
                        _ => {}
                    }
                }
                // Even a remembered grant cannot override the system. Show
                // why the page cannot get a position, with dismissal only.
                if denied || (!request.blocked_by_system && granted == request.kind.len()) {
                    let answer = if denied {
                        PagePermissionRequestSettlement::Deny
                    } else {
                        PagePermissionRequestSettlement::Allow
                    };
                    let _ = self
                        .engine
                        .settle_page_permission_request(*owner, id, request.id, answer);
                    return None;
                }
                p.permission_revision = catalog.as_ref().map(|c| c.revision());
                Some(Question::Permission(request.clone()))
            }
            HttpAuthRequested { prompt, .. } => {
                // A refused password is not sent again by anything of ours.
                if prompt.proxy && prompt.retry {
                    zephium_public_fetch::forget_proxy_sign_in(&prompt.host);
                }
                Some(Question::SignIn(prompt.clone()))
            }
            DownloadPermissionRequested { prompt, .. } => Some(Question::Download(prompt.clone())),
            HttpAuthEnded { request, .. } if matches!(&p.prompt,Some((_,_,Question::SignIn(q))) if q.request==*request) =>
            {
                p.prompt = None;
                self.publish_prompts();
                return None;
            }
            DownloadPermissionEnded { request, .. } if matches!(&p.prompt,Some((_,_,Question::Download(q))) if q.request==*request) =>
            {
                p.prompt = None;
                self.publish_prompts();
                return None;
            }
            NavigationFailureReported {
                reason: NavigationFailureReason::Certificate(problem),
                url: Some(url),
                ..
            } => {
                let url = Url::parse(url).ok().filter(navigation::is_allowed)?;
                p.tools.certificate_failed(&self.engine, &url, *problem);
                Some(Question::Certificate {
                    can_continue: certificates::may_continue(&url),
                    url,
                    problem: *problem,
                })
            }
            PageResponsiveness {
                responding: false, ..
            } if p.visible && p.prompt.is_none() => Some(Question::Unresponsive),
            PageResponsiveness {
                responding: true, ..
            } if matches!(p.prompt, Some((_, _, Question::Unresponsive))) => None,
            _ => return None,
        };
        p.panel.take();
        let old = p.prompt.take();
        // A site often takes a few steps after signing in. The offer stays on
        // through them, for as long as it is the same site.
        if q.is_none() && sign_in::still_offers(&old, &p.url) {
            p.prompt = old;
            return None;
        }
        if matches!(old, Some((_, _, Question::KeepPassword { .. }))) {
            p.sign_in = None;
        }
        if let Some(q) = q {
            self.serial += 1;
            p.prompt = Some((Ticket(self.serial), Instant::now(), q));
        }
        let changed = old.is_some() || p.prompt.is_some();
        if matches!(event, PresentationPending { .. } | PresentationReady { .. }) {
            self.sign_in_lands(id, None);
        }
        if changed {
            self.publish_prompts();
        }
        if let Some((_, _, old)) = old {
            self.deny(id, &old);
        }
        None
    }
}
