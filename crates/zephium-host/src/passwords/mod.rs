//! The passwords a person keeps. They are offered once, after a sign-in that
//! worked; filled only when the person asks, on the site they were kept for;
//! and shown only after the system has checked who is there. A password never
//! enters the list, a log or a question.
pub mod clipboard;
mod person;
mod sealed;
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
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lock {
    /// Not read yet, so it is not known whether there are any.
    #[default]
    Unread,
    Open,
    /// They are there and cannot be opened on this computer.
    Lost,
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
    Change,
}

/// A password on its way into a page. Nobody reads it on the way.
pub struct Filling {
    pub(crate) sign_in: SignIn,
}

pub enum PasswordAsk {
    /// Reads them. Nothing is opened before something needs it.
    Open,
    /// Whether a sign-in that worked is worth a question.
    Consider(SignIn, oneshot::Sender<Option<Offer>>),
    Keep(SignIn),
    Never(SignInSite),
    /// The person may be asked about this site again.
    Allow(SignInSite),
    FlushOrder,
    Fill(u64, oneshot::Sender<Filling>),
    /// Shown or copied, once the system knows who asks.
    Show(u64, Proven, oneshot::Sender<Secret>),
    Remove(u64),
    Restore,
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
        }
    }
}

pub type PasswordOwner = Owner<PasswordAsk, Passwords>;

/// Where the keys are and who answers for the person. Only the real app, which
/// names itself to the system when it starts, uses the system's. A throwaway
/// profile, a test or a tool gets made-up ones and can never reach them.
#[derive(Clone)]
pub(crate) struct System {
    pub keys: Arc<dyn Keys>,
    pub person: Arc<dyn Person>,
}
impl System {
    pub fn new(throwaway: bool) -> Self {
        if throwaway || cfg!(test) || zephium_credentials::running_identity().is_none() {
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
    file: sealed::File,
    kept: Option<Kept>,
    removed: Option<One>,
    order_changed: bool,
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
    let file = sealed::File::new(root, profile, keys);
    // With no file there is nothing to open, and the list is known to be empty.
    let lock = if file.exists() {
        Lock::Unread
    } else {
        Lock::Open
    };
    let mut service = Service {
        file,
        kept: None,
        removed: None,
        order_changed: false,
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
            removed: self.removed.as_ref().map(One::plain),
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
            self.order_changed = false;
        } else {
            self.kept = Some(before);
        }
        done
    }
    fn apply(&mut self, ask: PasswordAsk, old: &Passwords) -> Result<Passwords> {
        use PasswordAsk as A;
        match ask {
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
                    let same = |l: &&One| l.site == sign_in.site && l.name == sign_in.name;
                    match kept.logins.iter().find(same) {
                        Some(l) if *l.password == *sign_in.password => None,
                        Some(_) => Some(Offer::Change),
                        None => Some(Offer::Keep),
                    }
                };
                let _ = to.send(offer);
            }
            A::Keep(sign_in) => self.change(|kept| {
                let used = kept.next_use();
                let SignIn {
                    site,
                    name,
                    password,
                } = sign_in;
                let same = |l: &&mut One| l.site == site && l.name == name;
                if let Some(one) = kept.logins.iter_mut().find(same) {
                    one.password = password;
                    one.used = used;
                    return Ok(());
                }
                if kept.logins.len() >= MAX_KEPT {
                    return Err("There is no room for more passwords.");
                }
                kept.next += 1;
                kept.logins.push(One {
                    id: kept.next,
                    site,
                    name,
                    password,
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
            }
            A::Remove(id) => {
                let one = self.one(id)?.clone();
                self.change(|kept| {
                    kept.logins.retain(|l| l.id != id);
                    Ok(())
                })?;
                self.removed = Some(one);
            }
            A::Restore => {
                let one = self.removed.take().ok_or(STALE)?;
                let back = one.clone();
                if let Err(said) = self.change(|kept| {
                    let there = |l: &One| l.site == back.site && l.name == back.name;
                    if kept.logins.iter().any(there) {
                        return Err("A newer password for this site is kept.");
                    }
                    kept.logins.push(back);
                    Ok(())
                }) {
                    self.removed = Some(one);
                    return Err(said);
                }
            }
            A::Forget(proven) => {
                if !proven.holds(PROVEN) {
                    return Err(STALE);
                }
                let result = self.file.forget();
                self.order_changed = false;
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
