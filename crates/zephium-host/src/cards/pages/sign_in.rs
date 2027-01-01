//! Signing in to a site: what was typed waits until it is seen to have
//! worked, is offered for keeping once, and is gone otherwise.
use super::*;
use crate::passwords::{Filling, Offer, PasswordAsk};
use std::collections::HashSet;
use zephium_core::sign_in::{SignIn, SignInSite};

/// A sign-in that takes longer than this is not waited for.
const WAIT: Duration = Duration::from_secs(60);

pub(super) struct Sent {
    sign_in: SignIn,
    at: Instant,
    /// The document it was typed into.
    from: Option<NavigationPresentationId>,
    considering: bool,
    offer: Option<Offer>,
    finished: bool,
}

enum Word {
    /// The document after it still asks for a password, or no longer does.
    Stays(Instant, NavigationPresentationId, bool),
    Offer(Instant, Option<Offer>),
}

pub(super) struct SignIns {
    ask: crate::owner::Line<PasswordAsk>,
    off: bool,
    says: async_channel::Sender<(ItemId, Word)>,
    words: async_channel::Receiver<(ItemId, Word)>,
    tell: Option<async_channel::Sender<Event>>,
    /// What the person didn't want kept, until the window closes.
    declined: HashSet<(SignInSite, String)>,
}
impl Sent {
    pub(super) fn expired(&self) -> bool {
        self.at.elapsed() >= WAIT
    }
    pub(super) fn left(&self) -> Duration {
        WAIT.saturating_sub(self.at.elapsed())
    }
}
impl SignIns {
    pub fn new(profile: &Profile) -> Self {
        let (says, words) = async_channel::bounded(16);
        Self {
            ask: profile.passwords.line(),
            off: profile.system.keys.off(),
            says,
            words,
            tell: None,
            declined: HashSet::new(),
        }
    }
    /// Says it in the channel, then wakes the window that has the page.
    fn teller(&self, item: ItemId) -> Option<impl Fn(Word) + Clone + Send + use<>> {
        let (says, tell) = (self.says.clone(), self.tell.clone()?);
        Some(move |word| {
            if says.try_send((item, word)).is_ok() {
                crate::cards::emit(&tell, Event::SignIn(item));
            }
        })
    }
}

/// Whether the offer still belongs to what the page shows.
pub(super) fn still_offers(old: &Option<(Ticket, Instant, Question)>, url: &str) -> bool {
    let Some((_, _, Question::KeepPassword { site, .. })) = old else {
        return false;
    };
    Url::parse(url).ok().and_then(|url| SignInSite::of(&url)) == Some(site.clone())
}

impl CardPages {
    pub(in crate::cards) fn follow_passwords(&mut self, tx: &async_channel::Sender<Event>) {
        self.sign_ins.tell = Some(tx.clone());
        self.keep_sign_ins();
    }
    /// Said before the first page is made, so that each can be filled in, and
    /// again whenever the person changes their mind about being asked.
    pub(super) fn keep_sign_ins(&self) {
        if !self.private {
            self.engine
                .keep_sign_ins(self.partition.profile(), self.offers_passwords());
        }
    }
    fn offers_passwords(&self) -> bool {
        use zephium_core::preferences::{Preference, PreferenceValue};
        let settings = self.settings.borrow();
        !self.sign_ins.off
            && !matches!(
                settings.value.values.get(&Preference::KeepPasswords),
                Some(PreferenceValue::Switch(false))
            )
    }

    pub(super) fn sign_in_sent(&mut self, item: ItemId, sign_in: SignIn) {
        if self.private || !self.offers_passwords() {
            return;
        }
        let Some((&card, p)) = self.live.iter_mut().find(|(_, p)| p.item == item) else {
            return;
        };
        let here = Url::parse(&p.url).ok().and_then(|url| SignInSite::of(&url));
        // What an agent types on the page is not the person's to keep.
        if p.anonymous
            || p.prompt.is_some()
            || !p.visible
            || self.binding.anonymous.contains(&card)
            || self.visible.in_use(item)
            || here.as_ref() != Some(&sign_in.site)
        {
            return;
        }
        p.sign_in = Some(Sent {
            sign_in,
            at: Instant::now(),
            from: p.document,
            considering: false,
            offer: None,
            finished: false,
        });
        self.look_when_due();
    }

    // Finished can precede the queued presentation of a very small page.
    pub(super) fn sign_in_lands(&mut self, item: ItemId, finished: Option<bool>) {
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return;
        };
        let Some(sent) = &mut p.sign_in else { return };
        if let Some(finished) = finished {
            sent.finished = finished;
        }
        let Some(doc) = p.document else { return };
        let at = sent.at;
        if sent.finished
            && !sent.considering
            && p.prompt.is_none()
            && sent.from != Some(doc)
            && at.elapsed() < WAIT
            && let Some(tell) = self.sign_ins.teller(item)
        {
            let _ = self
                .engine
                .sign_in_stays(item, move |stays| tell(Word::Stays(at, doc, stays)));
        }
    }

    /// The form disappeared in its own document, or a new document was checked.
    pub(super) fn sign_in_worked(&mut self, item: ItemId, landed: bool) {
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return;
        };
        let Some(sent) = &mut p.sign_in else { return };
        if p.prompt.is_some()
            || sent.considering
            || (!landed && p.document != sent.from)
            || sent.at.elapsed() >= WAIT
        {
            return;
        }
        sent.considering = true;
        let at = sent.at;
        let sign_in = &sent.sign_in;
        let who = (sign_in.site.clone(), sign_in.name.clone());
        let Some(tell) = self.sign_ins.teller(item) else {
            return;
        };
        if self.sign_ins.declined.contains(&who) {
            p.sign_in = None;
            return;
        }
        let (to, offer) = tokio::sync::oneshot::channel();
        if self
            .sign_ins
            .ask
            .ask(PasswordAsk::Consider(sign_in.clone(), to))
            .is_err()
        {
            p.sign_in = None;
            return;
        }
        tokio::spawn(async move {
            tell(Word::Offer(at, offer.await.ok().flatten()));
        });
    }

    /// Takes what came back for this window's pages.
    pub fn sign_in_word(&mut self) {
        while let Ok((item, word)) = self.sign_ins.words.try_recv() {
            match word {
                // They are asked again, so it was wrong. Nothing is kept.
                Word::Stays(at, doc, stays) => {
                    let Some(page) = self.live.values_mut().find(|p| p.item == item) else {
                        continue;
                    };
                    if page.document != Some(doc)
                        || !page
                            .sign_in
                            .as_ref()
                            .is_some_and(|s| s.at == at && !s.considering)
                    {
                        continue;
                    }
                    if stays {
                        page.sign_in = None;
                    } else {
                        self.sign_in_worked(item, true);
                    }
                }
                Word::Offer(at, offer) => self.offer(item, at, offer),
            }
        }
    }

    fn offer(&mut self, item: ItemId, at: Instant, offer: Option<Offer>) {
        let enabled = self.active && !self.private && self.offers_passwords();
        let Some((&card, p)) = self.live.iter_mut().find(|(_, p)| p.item == item) else {
            return;
        };
        let Some(mut sent) = p.sign_in.take_if(|s| s.at == at && s.considering) else {
            return;
        };
        let Some(offer) = offer else { return };
        let sign_in = &sent.sign_in;
        let here = Url::parse(&p.url).ok().and_then(|url| SignInSite::of(&url));
        if !enabled
            || !p.visible
            || p.prompt.is_some()
            || p.panel.is_some()
            || p.anonymous
            || self.binding.anonymous.contains(&card)
            || self.visible.in_use(item)
            || here.as_ref() != Some(&sign_in.site)
            || at.elapsed() >= WAIT
        {
            return;
        }
        self.serial += 1;
        p.prompt = Some((
            Ticket(self.serial),
            Instant::now(),
            Question::KeepPassword {
                site: sign_in.site.clone(),
                name: sign_in.name.clone(),
                change: matches!(offer, Offer::Change(_)),
            },
        ));
        sent.offer = Some(offer);
        p.sign_in = Some(sent);
        self.publish_prompts();
    }

    pub(super) fn keep_answer(&mut self, item: ItemId, answer: Answer) -> bool {
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return false;
        };
        let Some(Sent {
            sign_in,
            offer: Some(offer),
            ..
        }) = p.sign_in.take()
        else {
            return false;
        };
        match answer {
            Answer::AllowOnce => self
                .sign_ins
                .ask
                .ask(match offer {
                    Offer::Keep => PasswordAsk::Keep(sign_in),
                    Offer::Change(id) => PasswordAsk::Change(id, sign_in),
                })
                .is_ok(),
            Answer::Never => {
                let site = sign_in.site.clone();
                self.sign_ins.ask.ask(PasswordAsk::Never(site)).is_ok()
            }
            _ => {
                self.sign_ins
                    .declined
                    .insert((sign_in.site.clone(), sign_in.name.clone()));
                true
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn clear_previous_passwords(&self) -> tokio::sync::oneshot::Receiver<bool> {
        use zephium_core::browsing_data::{EngineDataCompletion, EngineDataReply};
        let (send, reply) = tokio::sync::oneshot::channel();
        if self.active && !self.private {
            self.engine.clear_previous_passwords(
                self.partition,
                EngineDataCompletion::new(move |result| {
                    let _ = send.send(matches!(result, EngineDataReply::Cleared));
                }),
            );
        }
        reply
    }

    /// Fills in the page that is shown, and only where it was kept for.
    /// Answers whether the page had fields to fill in.
    pub(crate) fn fill(
        &mut self,
        card: CardId,
        expected: zephium_core::ports::engine::NavigationPresentationId,
        filling: Filling,
    ) -> crate::owner::Result<tokio::sync::oneshot::Receiver<bool>> {
        let page = self
            .live
            .get(&card)
            .filter(|p| self.active && p.visible && p.acknowledged && p.prompt.is_none())
            .ok_or(crate::owner::STALE)?;
        if self.private || page.anonymous || self.binding.anonymous.contains(&card) {
            return Err("Passwords are filled in on your own pages only.");
        }
        let here = Url::parse(&page.url)
            .ok()
            .and_then(|url| SignInSite::of(&url));
        if here.as_ref() != Some(&filling.sign_in.site) {
            return Err(crate::owner::STALE);
        }
        let document = page
            .document
            .filter(|doc| *doc == expected)
            .ok_or(crate::owner::STALE)?;
        if page.picker.available_permits() == 0
            || !self
                .visible
                .begin_fill(card, page.item, document.into_raw())
        {
            return Err("Passwords are filled in on your own pages only.");
        }
        let (to, filled) = tokio::sync::oneshot::channel();
        let to = std::sync::Mutex::new(Some(to));
        let done = move |had| {
            if let Some(to) = to.lock().ok().and_then(|mut to| to.take()) {
                let _ = to.send(had);
            }
        };
        match self
            .engine
            .fill_sign_in(page.item, document, filling.sign_in, done)
        {
            NativeDispatch::Scheduled => Ok(filled),
            _ => Err("This page can’t be filled in."),
        }
    }
}
