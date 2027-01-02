//! The passwords a person keeps. They are offered once, after a sign-in that
//! worked; filled only when the person asks, on the site they were kept for;
//! and shown only after the system has checked who is there. A password never
//! enters the list, a log or a question.
pub mod clipboard;
mod person;
mod sealed;
mod transfer;
pub use transfer::{Counts, Review, Source};
#[cfg(test)]
mod tests;

use crate::owner::{Owner, Result, STALE};
pub use person::{Person, Proven};
pub(crate) use sealed::{Fault, Keys};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::sync::oneshot;
use zephium_core::ids::ProfileId;
use zephium_core::sign_in::{SignIn, SignInSite};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<String>;
/// Whether pages can be filled in here at all.
pub const FORMS: bool = zephium_engine::SIGN_IN_FORMS;
/// How long the system's check counts for, so a person who looks at three
/// passwords is asked once.
const PROVEN: Duration = Duration::from_secs(60);
const MAX_KEPT: usize = 10_000;
/// They closed the system's question. Nobody needs to be told.
pub const UNPROVEN: &str = "The system didn’t say it was you.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub id: u64,
    pub site: SignInSite,
    pub name: String,
    /// When it was last kept or filled, in seconds.
    pub used: i64,
    pub variant: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lock {
    /// Not read yet, so it is not known whether there are any.
    #[default]
    Unread,
    Open,
    /// They are there and cannot be opened on this computer.
    Lost,
    /// This copy of the program keeps none, see
    /// [`keeps_secrets`](crate::launch::keeps_secrets).
    Off,
}

#[derive(Clone, Default)]
pub struct Passwords {
    pub lock: Lock,
    pub logins: Arc<[Login]>,
    /// Sites the person never wants to be asked about.
    pub never: Arc<[SignInSite]>,
    /// Whose password `Restore` brings back.
    pub removed: Option<Login>,
}
impl Passwords {
    /// What is kept for a site, the one used last first.
    pub fn on<'a>(&'a self, site: &'a SignInSite) -> impl Iterator<Item = &'a Login> {
        self.logins.iter().filter(move |l| l.site == *site)
    }
}

/// What to do about a sign-in that worked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Keep,
    /// This name is kept with another password.
    Change(u64),
}

/// A password on its way into a page. Nobody reads it on the way.
pub struct Filling {
    pub(crate) sign_in: SignIn,
}

pub enum PasswordAsk {
    /// Reads them. Nothing is opened before something needs it.
    Open,
    Review(std::path::PathBuf, oneshot::Sender<Review>),
    Import(Review, bool, oneshot::Sender<Source>),
    Export(std::path::PathBuf, Proven, oneshot::Sender<bool>),
    Bin(Source),
    /// Whether a sign-in that worked is worth a question.
    Consider(SignIn, oneshot::Sender<Option<Offer>>),
    Keep(SignIn),
    Change(u64, SignIn),
    Never(SignInSite),
    /// The person may be asked about this site again.
    Allow(SignInSite),
    FlushOrder,
    Fill(u64, oneshot::Sender<Filling>),
    /// Shown or copied, once the system knows who asks.
    Show(u64, Proven, oneshot::Sender<Secret>),
    Remove(u64),
    Restore(u64),
    /// Everything goes, also what can no longer be opened.
    Forget(Proven),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    next: u64,
    logins: Vec<One>,
    never: Vec<SignInSite>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct One {
    id: u64,
    site: SignInSite,
    name: String,
    password: Secret,
    #[serde(default)]
    changed: i64,
    used: i64,
}
impl Kept {
    // Two accounts may be chosen within the same second.
    fn next_use(&self) -> i64 {
        self.logins
            .iter()
            .map(|one| one.used.saturating_add(1))
            .max()
            .unwrap_or_default()
            .max(now())
    }
}
impl One {
    fn plain(&self) -> Login {
        Login {
            id: self.id,
            site: self.site.clone(),
            name: self.name.clone(),
            used: self.used,
            variant: None,
        }
    }
}

pub type PasswordOwner = Owner<PasswordAsk, Passwords>;

/// Where the keys are and who answers for the person. Only the real app, which
/// names itself to the system when it starts, uses the system's. A throwaway
/// profile, a test or a tool gets made-up ones and can never reach them. A
/// copy that keeps no secrets has none, and never asks who is here.
#[derive(Clone)]
pub(crate) struct System {
    pub keys: Arc<dyn Keys>,
    pub person: Arc<dyn Person>,
}
impl System {
    pub fn new(throwaway: bool) -> Self {
        if !throwaway && !cfg!(test) && !crate::launch::keeps_secrets() {
            Self {
                keys: Arc::new(sealed::NoKeys),
                person: Arc::new(person::MadeUpPerson(false)),
            }
        } else if throwaway || cfg!(test) || zephium_credentials::running_identity().is_none() {
            Self {
                keys: Arc::new(sealed::MadeUpKeys::default()),
                person: Arc::new(person::MadeUpPerson(true)),
            }
        } else {
            Self {
                keys: Arc::new(sealed::SystemKeys),
                person: Arc::new(person::SystemPerson),
            }
        }
    }
    /// Asks the system who is here. `why` ends its sentence.
    pub async fn prove(self, why: &'static str) -> Result<Proven> {
        person::proven(&*self.person, why).await
    }
}

struct Service {
    off: bool,
    file: sealed::File,
    kept: Option<Kept>,
    removed: Option<(Login, sealed::Removed)>,
    order_changed: bool,
    generation: Arc<()>,
}

fn words(fault: Fault) -> &'static str {
    match fault {
        Fault::Lost => "Your passwords can’t be opened on this computer.",
        Fault::Closed => "The system didn’t open your passwords. Try again.",
        Fault::Unsaved => "Couldn’t save your passwords. Nothing was changed.",
    }
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn new(root: &Path, profile: ProfileId, keys: Arc<dyn Keys>) -> PasswordOwner {
    let off = keys.off();
    let file = sealed::File::new(root, profile, keys);
    // With no file there is nothing to open, and the list is known to be empty.
    let lock = if off {
        Lock::Off
    } else if file.exists() {
        Lock::Unread
    } else {
        Lock::Open
    };
    let mut service = Service {
        off,
        file,
        kept: None,
        removed: None,
        order_changed: false,
        generation: Arc::new(()),
    };
    let first = Passwords {
        lock,
        ..Default::default()
    };
    Owner::with_final(
        first,
        move |ask, old| service.apply(ask, old),
        Some(PasswordAsk::FlushOrder),
    )
}
/// What a removed profile kept.
pub(crate) fn forget(root: &Path, profile: ProfileId, keys: &dyn Keys) -> bool {
    sealed::forget(&sealed::path(root, profile), profile, keys).is_ok()
}

impl Service {
    fn view(&self, lock: Lock) -> Passwords {
        let mut logins: Vec<_> = self
            .kept
            .iter()
            .flat_map(|kept| &kept.logins)
            .map(One::plain)
            .collect();
        // Number same-name alternatives in storage order, before sorting by use.
        let mut first = std::collections::HashMap::new();
        for (i, one) in self.kept.iter().flat_map(|k| &k.logins).enumerate() {
            let (index, count) = first.entry((&one.site, &one.name)).or_insert((i, 0));
            *count += 1;
            if *count > 1 {
                logins[*index].variant = Some(1);
                logins[i].variant = Some(*count);
            }
        }
        logins.sort_by(|a, b| b.used.cmp(&a.used).then(b.id.cmp(&a.id)));
        Passwords {
            lock,
            logins: logins.into(),
            never: self
                .kept
                .as_ref()
                .map(|kept| kept.never.clone())
                .unwrap_or_default()
                .into(),
            removed: self.removed.as_ref().map(|(login, ..)| login.clone()),
        }
    }
    fn open(&mut self) -> Result<&mut Kept> {
        if self.kept.is_none() {
            self.kept = Some(self.file.read().map_err(words)?);
        }
        self.kept.as_mut().ok_or(STALE)
    }
    /// Changes what is kept and writes it, or changes nothing.
    fn change(&mut self, change: impl FnOnce(&mut Kept) -> Result<()>) -> Result<()> {
        let old = self.open()?;
        let before = Kept {
            next: old.next,
            logins: old.logins.clone(),
            never: old.never.clone(),
        };
        let done = change(old).and_then(|()| {
            let kept = self.kept.as_ref().ok_or(STALE)?;
            self.file.write(kept).map_err(words)
        });
        if done.is_ok() {
            // New saves and replacements both allocate a fresh id. Keep
            // undo for unrelated changes, including imports and site rules.
            if let Some((removed, _)) = &self.removed
                && let Some(kept) = &self.kept
                && (kept.logins.len() >= MAX_KEPT
                    || kept.logins.iter().any(|l| {
                        l.id > before.next && l.site == removed.site && l.name == removed.name
                    }))
            {
                self.removed = None;
            }
            self.generation = Arc::new(());
            self.order_changed = false;
        } else {
            self.kept = Some(before);
        }
        done
    }
    fn apply(&mut self, ask: PasswordAsk, old: &Passwords) -> Result<Passwords> {
        use PasswordAsk as A;
        if self.off {
            return match ask {
                A::FlushOrder => Ok(old.clone()),
                _ => Err(crate::launch::NO_SECRETS),
            };
        }
        match ask {
            A::Review(path, to) => {
                let _ = to.send(self.review(path)?);
                if old.lock == Lock::Open {
                    return Ok(old.clone());
                }
            }
            A::Import(review, newer, to) => {
                let _ = to.send(self.import(review, newer)?);
            }
            A::Bin(source) => {
                source.bin()?;
                return Ok(old.clone());
            }
            A::Export(path, proof, escaped) => {
                if !proof.holds(PROVEN) {
                    return Err(UNPROVEN);
                }
                let _ = escaped.send(transfer::export(self.open()?, path)?);
                if old.lock == Lock::Open {
                    return Ok(old.clone());
                }
            }
            A::Open if self.kept.is_some() && old.lock == Lock::Open => return Ok(old.clone()),
            A::Open => match self.open() {
                Ok(_) => {}
                // Said where they are listed, not as something that failed.
                Err(said) if said == words(Fault::Lost) => {
                    return Ok(Passwords {
                        lock: Lock::Lost,
                        ..old.clone()
                    })
                }
                Err(said) => return Err(said),
            },
            A::Consider(sign_in, to) => {
                let kept = self.open()?;
                let offer = if kept.never.contains(&sign_in.site) {
                    None
                } else {
                    let mut matches = kept
                        .logins
                        .iter()
                        .filter(|l| l.site == sign_in.site && l.name == sign_in.name);
                    if matches.clone().any(|l| l.password == sign_in.password) {
                        None
                    } else if let (Some(one), None) = (matches.next(), matches.next()) {
                        Some(Offer::Change(one.id))
                    } else {
                        Some(Offer::Keep)
                    }
                };
                let _ = to.send(offer);
                if old.lock == Lock::Open {
                    return Ok(old.clone());
                }
            }
            A::Change(id, sign_in) => self.change(|kept| {
                let used = kept.next_use();
                let one = kept
                    .logins
                    .iter_mut()
                    .find(|l| l.id == id && l.site == sign_in.site && l.name == sign_in.name)
                    .ok_or(STALE)?;
                // Invalidate pending account choices and change offers for the old secret.
                kept.next = kept.next.checked_add(1).ok_or(STALE)?;
                one.id = kept.next;
                one.changed = now() * 1000;
                one.password = sign_in.password;
                one.used = used;
                Ok(())
            })?,
            A::Keep(sign_in) => self.change(|kept| {
                let used = kept.next_use();
                let SignIn {
                    site,
                    name,
                    password,
                } = sign_in;
                if kept
                    .logins
                    .iter()
                    .any(|l| l.site == site && l.name == name && l.password == password)
                {
                    return Ok(());
                }
                if kept.logins.len() >= MAX_KEPT {
                    return Err("There is no room for more passwords.");
                }
                kept.next = kept.next.checked_add(1).ok_or(STALE)?;
                kept.logins.push(One {
                    id: kept.next,
                    site,
                    name,
                    password,
                    changed: now() * 1000,
                    used,
                });
                Ok(())
            })?,
            A::Never(site) => self.change(|kept| {
                if !kept.never.contains(&site) && kept.never.len() < MAX_KEPT {
                    kept.never.push(site);
                }
                Ok(())
            })?,
            A::Allow(site) => self.change(|kept| {
                kept.never.retain(|s| *s != site);
                Ok(())
            })?,
            A::FlushOrder => {
                if self.order_changed {
                    self.file
                        .write(self.kept.as_ref().ok_or(STALE)?)
                        .map_err(words)?;
                    self.order_changed = false;
                }
                return Ok(old.clone());
            }
            A::Fill(id, to) => {
                let used = self.open()?.next_use();
                let one = self.one(id)?;
                let sign_in = SignIn {
                    site: one.site.clone(),
                    name: one.name.clone(),
                    password: one.password.clone(),
                };
                if to.send(Filling { sign_in }).is_ok() {
                    one.used = used;
                    self.order_changed = true;
                }
            }
            A::Show(id, proven, to) => {
                if !proven.holds(PROVEN) {
                    return Err(STALE);
                }
                let _ = to.send(self.one(id)?.password.clone());
                if old.lock == Lock::Open {
                    return Ok(old.clone());
                }
            }
            A::Remove(id) => {
                let one = self.one(id)?.clone();
                let sealed = self.file.seal_removed(&one).map_err(words)?;
                self.change(|kept| {
                    kept.logins.retain(|l| l.id != id);
                    Ok(())
                })?;
                self.removed = Some((one.plain(), sealed));
            }
            A::Restore(id) => {
                let (_, sealed) = self
                    .removed
                    .as_ref()
                    .filter(|(l, _)| l.id == id)
                    .ok_or(STALE)?;
                let back = self.file.open_removed(sealed).map_err(words)?;
                self.change(|kept| {
                    kept.logins.push(back);
                    Ok(())
                })?;
                self.removed = None;
            }
            A::Forget(proven) => {
                if !proven.holds(PROVEN) {
                    return Err(STALE);
                }
                let result = self.file.forget();
                self.order_changed = false;
                self.generation = Arc::new(());
                self.kept = None;
                self.removed = None;
                result.map_err(words)?;
            }
        }
        Ok(self.view(Lock::Open))
    }
    fn one(&mut self, id: u64) -> Result<&mut One> {
        let kept = self.open()?;
        kept.logins.iter_mut().find(|l| l.id == id).ok_or(STALE)
    }
}
