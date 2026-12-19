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
}

enum Word {
    /// The document after it still asks for a password, or no longer does.
    Stays(bool),
    Offer(SignIn, Offer),
}

pub(super) struct SignIns {
    ask: crate::owner::Line<PasswordAsk>,
    says: async_channel::Sender<(ItemId, Word)>,
    words: async_channel::Receiver<(ItemId, Word)>,
    tell: Option<async_channel::Sender<Event>>,
    /// What the person didn't want kept, until the window closes.
    declined: HashSet<(SignInSite, String)>,
}
impl SignIns {
    pub fn new(profile: &Profile) -> Self {
        let (says, words) = async_channel::bounded(16);
        Self {
            ask: profile.passwords.line(),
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
        !matches!(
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
        });
    }

    /// Another document has finished loading after a sign-in was sent. Always
    /// false: the event goes on to whoever else listens.
    pub(super) fn sign_in_lands(&self, item: ItemId) -> bool {
        let page = self.live.values().find(|p| p.item == item);
        let moved = page.is_some_and(|p| {
            let sent = p.sign_in.as_ref();
            sent.is_some_and(|s| s.from != p.document && s.at.elapsed() < WAIT)
        });
        if moved && let Some(tell) = self.sign_ins.teller(item) {
            let _ = self
                .engine
                .sign_in_stays(item, move |stays| tell(Word::Stays(stays)));
        }
        false
    }

    /// It worked: is it new to the person's passwords?
    pub(super) fn sign_in_worked(&mut self, item: ItemId) {
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return;
        };
        let Some(sent) = p.sign_in.take().filter(|s| s.at.elapsed() < WAIT) else {
            return;
        };
        let sign_in = sent.sign_in;
        let who = (sign_in.site.clone(), sign_in.name.clone());
        let Some(tell) = self.sign_ins.teller(item) else {
            return;
        };
        if self.sign_ins.declined.contains(&who) {
            return;
        }
        let (to, offer) = tokio::sync::oneshot::channel();
        if self
            .sign_ins
            .ask
            .ask(PasswordAsk::Consider(sign_in.clone(), to))
            .is_err()
        {
            return;
        }
        tokio::spawn(async move {
            if let Ok(Some(offer)) = offer.await {
                tell(Word::Offer(sign_in, offer));
            }
        });
    }

    /// Takes what came back for this window's pages.
    pub fn sign_in_word(&mut self) {
        while let Ok((item, word)) = self.sign_ins.words.try_recv() {
            match word {
                // They are asked again, so it was wrong. Nothing is kept.
                Word::Stays(true) => {
                    if let Some(p) = self.live.values_mut().find(|p| p.item == item) {
                        p.sign_in = None;
                    }
                }
                Word::Stays(false) => self.sign_in_worked(item),
                Word::Offer(sign_in, offer) => self.offer(item, sign_in, offer),
            }
        }
    }

    fn offer(&mut self, item: ItemId, sign_in: SignIn, offer: Offer) {
        let active = self.active;
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return;
        };
        // A question of the page itself goes first, and this is no reason to
        // come back later.
        if !active || !p.visible || p.prompt.is_some() || p.panel.is_some() {
            return;
        }
        self.serial += 1;
        p.prompt = Some((
            Ticket(self.serial),
            Instant::now(),
            Question::KeepPassword {
                site: sign_in.site.clone(),
                name: sign_in.name.clone(),
                change: offer == Offer::Change,
            },
        ));
        p.sign_in = Some(Sent {
            sign_in,
            at: Instant::now(),
            from: p.document,
        });
        self.publish_prompts();
    }

    pub(super) fn keep_answer(&mut self, item: ItemId, answer: Answer) -> bool {
        let Some(p) = self.live.values_mut().find(|p| p.item == item) else {
            return false;
        };
        let Some(Sent { sign_in, .. }) = p.sign_in.take() else {
            return false;
        };
        match answer {
            Answer::AllowOnce => self.sign_ins.ask.ask(PasswordAsk::Keep(sign_in)).is_ok(),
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

    /// Fills in the page that is shown, and only where it was kept for.
    /// Answers whether the page had fields to fill in.
    pub(crate) fn fill(
        &mut self,
        card: CardId,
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
        let (to, filled) = tokio::sync::oneshot::channel();
        let to = std::sync::Mutex::new(Some(to));
        let done = move |had| {
            if let Some(to) = to.lock().ok().and_then(|mut to| to.take()) {
                let _ = to.send(had);
            }
        };
        match self.engine.fill_sign_in(page.item, filling.sign_in, done) {
            NativeDispatch::Scheduled => Ok(filled),
            _ => Err("This page can’t be filled in."),
        }
    }
}
