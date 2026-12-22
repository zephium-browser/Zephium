//! Whether a site may save files. A site the person has not answered for
//! waits on a card under the address field of the tab that shows it; one
//! that is allowed still asks about a download nobody clicked; one that is
//! blocked is refused before anything is recorded. Downloads the person
//! starts from browser menus and extensions never come here.

use std::cell::Cell;

use zephium_core::ids::ItemId;
use zephium_core::permissions::{
    download_answer_allows, download_gate, DownloadGate, DownloadPermissionPrompt,
    MAX_DOWNLOAD_SITES,
};
use zephium_core::ports::engine::EngineEvent;

use super::*;
use crate::host::permits::Sink;

/// The tab a page's download is asked about on, and the site it shows.
#[derive(Clone)]
pub(in crate::host) struct SiteAsk {
    pub item: Rc<Cell<ItemId>>,
    pub permit: EventPermit,
    pub sink: Sink,
    pub site: Option<PageOrigin>,
    /// A person's click opened the new tab this download starts in. Only
    /// macOS reads it: WebView2 never says whether a download was clicked.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub opened_by_click: bool,
}

/// A transfer that may not choose its destination until the person answers.
pub(super) struct SiteHold {
    ask: SiteAsk,
    site: PageOrigin,
    allowed: bool,
    clicked: bool,
    preferences: Option<DownloadPreferences>,
    request: Option<u32>,
    /// Hands the download to Prism once the person allows it, when it would
    /// have gone there had the site not asked first. True when it went.
    prism: Option<Box<dyn FnOnce() -> bool>>,
}

impl SiteHold {
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(super) fn hand_to_prism_on_allow(&mut self, hand: Box<dyn FnOnce() -> bool>) {
        self.prism = Some(hand);
    }
}

pub(super) struct Prompt {
    item: Rc<Cell<ItemId>>,
    shown_on: ItemId,
    permit: EventPermit,
    sink: Sink,
    site: PageOrigin,
    /// Only the site question gathers further downloads; a confirmation of
    /// one unclicked download stands alone.
    gathers: bool,
    transfers: Vec<DownloadId>,
}

/// What admission does with a page's download.
pub(super) enum SiteAdmission {
    Open,
    Hold(SiteHold),
    Refuse,
}

impl Downloads {
    /// Replaces what `profile` keeps per site.
    pub(in crate::host) fn set_sites(&self, profile: ProfileId, sites: Vec<(PageOrigin, bool)>) {
        self.sites.borrow_mut().insert(
            profile,
            sites.into_iter().take(MAX_DOWNLOAD_SITES).collect(),
        );
    }

    /// Whether this Space blocked downloads from the site `page_url` shows.
    pub(in crate::host) fn site_blocked(&self, profile: ProfileId, page_url: &str) -> bool {
        let Some(origin) = url::Url::parse(page_url)
            .ok()
            .and_then(|url| PageOrigin::from_url(&url).ok())
        else {
            return false;
        };
        self.sites
            .borrow()
            .get(&profile)
            .and_then(|sites| sites.get(&origin).copied())
            == Some(false)
    }

    /// `ask` is None for a download the person started from the browser
    /// itself. `fallback` names the site when the tab has not committed one.
    pub(super) fn site_admission(
        &self,
        profile: ProfileId,
        ask: Option<SiteAsk>,
        fallback: &PageOrigin,
        clicked: bool,
    ) -> SiteAdmission {
        let Some(ask) = ask else {
            return SiteAdmission::Open;
        };
        let site = ask.site.clone().unwrap_or_else(|| fallback.clone());
        let remembered = self
            .sites
            .borrow()
            .get(&profile)
            .and_then(|sites| sites.get(&site).copied());
        // The Space's preferences, and with them "Auto-allow downloads", are
        // read after admission: `hold_for_site` answers for it before any
        // card is shown.
        match download_gate(remembered, clicked, false) {
            DownloadGate::Open => SiteAdmission::Open,
            DownloadGate::Refuse => SiteAdmission::Refuse,
            DownloadGate::Ask => SiteAdmission::Hold(SiteHold {
                ask,
                site,
                allowed: remembered == Some(true),
                clicked,
                preferences: None,
                request: None,
                prism: None,
            }),
        }
    }

    /// Chooses the destination, unless the transfer waits for the person.
    pub(super) fn decide(self: &Rc<Self>, id: DownloadId, preferences: DownloadPreferences) {
        if !self.hold_for_site(id, preferences.clone()) {
            self.choose_destination(id, preferences);
        }
    }

    fn hold_for_site(self: &Rc<Self>, id: DownloadId, preferences: DownloadPreferences) -> bool {
        let mut active = self.active.borrow_mut();
        let Some(transfer) = active.get_mut(&id) else {
            return false;
        };
        if !may_become_active(transfer.record.state, transfer.cancelling) {
            return false;
        }
        let filename = transfer.record.filename.clone();
        let profile = transfer.partition.profile();
        let Some(hold) = transfer.site.as_ref() else {
            return false;
        };
        if hold.request.is_some() {
            return true;
        }
        // "Auto-allow downloads" stands in for the person's Allow on a site
        // they have not decided about, for a clicked download only. Read the
        // site's decision again: a block made since admission still refuses
        // through the card's own answer path.
        let remembered = self
            .sites
            .borrow()
            .get(&profile)
            .and_then(|sites| sites.get(&hold.site).copied());
        if download_gate(remembered, hold.clicked, preferences.auto_allow_sites)
            == DownloadGate::Open
        {
            let prism = transfer.site.take().and_then(|mut hold| hold.prism.take());
            drop(active);
            if prism.is_some_and(|hand| hand()) {
                self.withdraw_to_prism(id);
                return true;
            }
            return false;
        }
        let Some(hold) = transfer.site.as_mut() else {
            return false;
        };
        hold.preferences = Some(preferences);
        let shown_on = hold.ask.item.get();
        let gathers = !hold.allowed;
        let mut prompts = self.prompts.borrow_mut();
        let joined = prompts.iter_mut().find(|(_, prompt)| {
            prompt.gathers
                && gathers
                && prompt.shown_on == shown_on
                && prompt.item.get() == shown_on
                && prompt.site == hold.site
        });
        if let Some((request, prompt)) = joined {
            prompt.transfers.push(id);
            hold.request = Some(*request);
            transfer.deadline =
                DecisionDeadline::new(DecisionPhase::SitePermission, Instant::now());
            drop(prompts);
            drop(active);
            // The list shows the file's own name while it waits.
            self.indicator
                .borrow_mut()
                .waiting(profile, &id.to_string());
            self.changed(profile);
            return true;
        }
        if prompts.values().any(|prompt| prompt.shown_on == shown_on) {
            // One question per tab: a page that keeps asking while one waits
            // is not heard.
            hold.request = None;
            drop(prompts);
            drop(active);
            self.cancel(id, None);
            return true;
        }
        let request = self.next_prompt.get().max(1);
        self.next_prompt.set(request.wrapping_add(1).max(1));
        let prompt = DownloadPermissionPrompt {
            request,
            site: hold.site.clone(),
            filename,
            allowed: hold.allowed,
            unclicked: !hold.clicked,
        };
        prompts.insert(
            request,
            Prompt {
                item: hold.ask.item.clone(),
                shown_on,
                permit: hold.ask.permit.clone(),
                sink: hold.ask.sink.clone(),
                site: hold.site.clone(),
                gathers,
                transfers: vec![id],
            },
        );
        hold.request = Some(request);
        transfer.deadline = DecisionDeadline::new(DecisionPhase::SitePermission, Instant::now());
        let (permit, sink) = (hold.ask.permit.clone(), hold.ask.sink.clone());
        drop(prompts);
        drop(active);
        self.indicator
            .borrow_mut()
            .waiting(profile, &id.to_string());
        self.changed(profile);
        permit.emit(
            &sink,
            EngineEvent::DownloadPermissionRequested {
                id: shown_on,
                prompt,
            },
        );
        true
    }

    /// The person's answer to `request` on `item`. False when nothing waits
    /// on it there.
    pub(in crate::host) fn answer_site(
        self: &Rc<Self>,
        item: ItemId,
        request: u32,
        allow: bool,
    ) -> bool {
        let prompt = {
            let mut prompts = self.prompts.borrow_mut();
            match prompts.get(&request) {
                Some(prompt) if prompt.shown_on == item && prompt.item.get() == item => {
                    prompts.remove(&request)
                }
                _ => None,
            }
        };
        let Some(prompt) = prompt else {
            return false;
        };
        for id in prompt.transfers {
            let prism;
            let preferences = {
                let mut active = self.active.borrow_mut();
                let Some(transfer) = active.get_mut(&id) else {
                    continue;
                };
                let Some(mut hold) = transfer.site.take() else {
                    continue;
                };
                prism = hold.prism.take();
                let remembered = self
                    .sites
                    .borrow()
                    .get(&transfer.partition.profile())
                    .and_then(|sites| sites.get(&hold.site).copied());
                let expired = transfer.deadline.expired(Instant::now());
                if !download_answer_allows(allow, remembered, expired) {
                    None
                } else {
                    transfer.confirmed = true;
                    transfer.deadline =
                        DecisionDeadline::new(DecisionPhase::Admission, Instant::now());
                    hold.preferences
                }
            };
            match preferences {
                Some(_) if prism.is_some_and(|hand| hand()) => self.withdraw_to_prism(id),
                Some(preferences) => self.choose_destination(id, preferences),
                None => self.cancel(id, None),
            }
        }
        true
    }

    /// The allowed download went to Prism: the native transfer, which never
    /// chose a destination or wrote a byte, leaves without a result.
    fn withdraw_to_prism(&self, id: DownloadId) {
        let transfer = self.active.borrow_mut().remove(&id);
        let Some(transfer) = transfer else {
            return;
        };
        let profile = transfer.partition.profile();
        // Dropped outside the borrow: its destination reply completes the
        // native deferral and looks the (gone) transfer up again.
        drop(transfer);
        self.indicator
            .borrow_mut()
            .withdraw(profile, &id.to_string());
        self.changed(profile);
    }

    /// The transfer stops waiting on its prompt; a prompt nothing waits on
    /// any more is taken down.
    pub(super) fn release_site(&self, id: DownloadId) {
        let request = self
            .active
            .borrow_mut()
            .get_mut(&id)
            .and_then(|transfer| transfer.site.take())
            .and_then(|hold| hold.request);
        let Some(request) = request else {
            return;
        };
        let ended = {
            let mut prompts = self.prompts.borrow_mut();
            let Some(prompt) = prompts.get_mut(&request) else {
                return;
            };
            prompt.transfers.retain(|transfer| *transfer != id);
            if !prompt.transfers.is_empty() {
                return;
            }
            prompts.remove(&request)
        };
        if let Some(prompt) = ended {
            prompt.permit.emit(
                &prompt.sink,
                EngineEvent::DownloadPermissionEnded {
                    id: prompt.shown_on,
                    request,
                },
            );
        }
    }

    /// Whether a transfer waits for the person, which only its page going
    /// away or its deadline ends.
    pub(super) fn waits_for_site(transfer: &Transfer) -> bool {
        transfer
            .site
            .as_ref()
            .is_some_and(|hold| hold.request.is_some())
    }

    /// The page a waiting transfer came from is still the one it was.
    pub(super) fn site_source_current(transfer: &Transfer) -> bool {
        transfer
            .site
            .as_ref()
            .is_some_and(|hold| hold.ask.permit.active_token().is_some())
            && transfer.source.as_ref().is_some_and(Source::current)
    }
}

impl crate::host::EngineHost {
    pub(crate) fn set_download_sites(
        &mut self,
        profile: ProfileId,
        sites: Vec<(PageOrigin, bool)>,
    ) {
        if self.erasure_tombstones.contains(&profile) {
            return;
        }
        if let Some(downloads) = &self.downloads {
            downloads.set_sites(profile, sites);
        }
    }

    pub(crate) fn answer_download_permission(&mut self, item: ItemId, request: u32, allow: bool) {
        if let Some(downloads) = self.downloads.clone() {
            downloads.answer_site(item, request, allow);
        }
    }
}

/// Resolves a held site decision against `auto_allow_sites`. Returns `Some(prism)`
/// when the gate opens (clearing `site` and extracting any Prism handoff callback),
/// or `None` when the transfer must still wait or be refused.
#[cfg(test)]
fn resolve_auto_allow(
    site: &mut Option<SiteHold>,
    remembered: Option<bool>,
    auto_allow_sites: bool,
) -> Option<Option<Box<dyn FnOnce() -> bool>>> {
    let hold = site.as_ref()?;
    if download_gate(remembered, hold.clicked, auto_allow_sites) != DownloadGate::Open {
        return None;
    }
    Some(site.take().and_then(|mut hold| hold.prism.take()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn test_site_hold(clicked: bool) -> SiteHold {
        let origin = url::Url::parse("https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/")
            .ok()
            .and_then(|u| PageOrigin::from_url(&u).ok())
            .expect("valid https origin");
        let token = Arc::new(AtomicBool::new(true));
        SiteHold {
            ask: SiteAsk {
                item: Rc::new(Cell::new(ItemId::generate())),
                permit: EventPermit::bound(&token),
                sink: Sink::new(Arc::new(|_| {})),
                site: Some(origin.clone()),
                opened_by_click: clicked,
            },
            site: origin,
            allowed: false,
            clicked,
            preferences: None,
            request: None,
            prism: None,
        }
    }

    #[test]
    fn auto_allow_on_undecided_site_invokes_prism_handoff() {
        let mut hold = test_site_hold(true);
        let handed = Rc::new(Cell::new(false));
        let flag = handed.clone();
        hold.hand_to_prism_on_allow(Box::new(move || {
            flag.set(true);
            true
        }));
        let mut slot = Some(hold);

        let prism = resolve_auto_allow(&mut slot, None, true);
        assert!(slot.is_none(), "site hold cleared when auto-allow opens");
        let Some(Some(hand)) = prism else {
            panic!("expected Prism handoff callback on auto-allow");
        };
        assert!(hand());
        assert!(handed.get(), "Prism handoff callback must be invoked");
    }

    #[test]
    fn blocked_site_refuses_and_never_invokes_prism() {
        let mut hold = test_site_hold(true);
        let handed = Rc::new(Cell::new(false));
        let flag = handed.clone();
        hold.hand_to_prism_on_allow(Box::new(move || {
            flag.set(true);
            true
        }));
        let mut slot = Some(hold);

        // Explicit block (`Some(false)`) must NOT open even with `auto_allow_sites == true`.
        assert_eq!(
            download_gate(Some(false), true, false),
            DownloadGate::Refuse
        );
        assert_eq!(download_gate(Some(false), true, true), DownloadGate::Refuse);
        assert!(resolve_auto_allow(&mut slot, Some(false), true).is_none());
        assert!(
            slot.is_some(),
            "blocked site must not clear hold via auto-allow"
        );
        assert!(
            !handed.get(),
            "Prism must never be invoked for a blocked site"
        );
    }

    #[test]
    fn auto_allow_without_prism_callback_continues_native_path() {
        // e.g. Private Space or "Save link as" leaves `hold.prism == None`.
        let mut slot = Some(test_site_hold(true));
        let prism = resolve_auto_allow(&mut slot, None, true);
        assert!(slot.is_none());
        assert!(matches!(prism, Some(None)));
    }
}
