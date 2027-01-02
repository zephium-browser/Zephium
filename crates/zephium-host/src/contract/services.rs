use super::*;
use crate::{
    bookmarks::BookmarkAsk, downloads, extensions::ExtensionAsk, history::HistoryLine,
    memory::MemoryAsk, migration::MigrationLine, owner::Line, profiles::ProfileAsk, sites::SiteAsk,
};
use std::sync::Weak;
type Reply = owner::Result<owner::Receipt>;
type SendAsk<A> = Box<dyn Fn(A) -> Reply + Send + Sync>;

pub(super) struct Services {
    pub feeds: Feeds,
    settings: SendAsk<SettingChange>,
    zoom: Weak<crate::page_tools::Zoom>,
    sites: SendAsk<SiteAsk>,
    looks: SendAsk<crate::looks::LookAsk>,
    extensions: SendAsk<ExtensionAsk>,
    downloads: Weak<downloads::Library>,
    history: HistoryLine,
    bookmarks: Line<BookmarkAsk>,
    profiles: Line<ProfileAsk>,
    bringing: MigrationLine,
    memory: Line<MemoryAsk>,
    check: Option<tokio::sync::mpsc::WeakSender<oneshot::Sender<owner::Result<u64>>>>,
}
impl Services {
    pub fn new(profile: &Profile, feeds: Feeds) -> Self {
        Self {
            feeds,
            settings: Box::new(profile.settings.weak_ask()),
            zoom: Arc::downgrade(&profile.zoom),
            sites: Box::new(profile.controls.weak_ask()),
            looks: Box::new(profile.looks.weak_ask()),
            extensions: Box::new(profile.extensions.weak_ask()),
            downloads: Arc::downgrade(&profile.downloads),
            history: profile.history.line(),
            bookmarks: profile.bookmarks.line(),
            profiles: profile.profiles.line(),
            bringing: profile.migration.line(),
            memory: profile.memory.line(),
            check: profile.updates.check.clone(),
        }
    }
    /// Asked of an owner, not of the canvas.
    pub fn owns(ask: &Ask) -> bool {
        matches!(
            ask,
            Ask::Set(_)
                | Ask::ResetSiteZoom(_)
                | Ask::Site(_)
                | Ask::Look(_)
                | Ask::Extension(_)
                | Ask::Download(_)
                | Ask::CheckUpdates
                | Ask::History(_)
                | Ask::Bookmarks(_)
                | Ask::Profiles(_)
                | Ask::Bring(_)
                | Ask::Memory(_)
        )
    }
    // Submit in ticket order, but don't hold workspace edits behind a native picker.
    pub fn submit(&self, ask: &Ask) -> Option<Reply> {
        Some(match ask {
            Ask::Set(change) => (self.settings)(change.clone()),
            Ask::ResetSiteZoom(level) => {
                self.zoom.upgrade().ok_or(owner::CLOSED).and_then(|levels| {
                    levels.ask(crate::page_tools::ZoomChange::Reset(level.clone()))
                })
            }
            Ask::Site(change) => (self.sites)(change.clone()),
            Ask::Look(change) => (self.looks)(change.clone()),
            Ask::Extension(change) => (self.extensions)(change.clone()),
            Ask::Download(change) => self
                .downloads
                .upgrade()
                .ok_or(owner::CLOSED)
                .and_then(|d| d.ask(change.clone())),
            Ask::History(ask) => {
                if matches!(ask, crate::history::HistoryAsk::Clear) {
                    // Refused only when a read is waiting, which forgets too.
                    let _ = self.memory.ask(MemoryAsk::Forget);
                }
                self.history.ask(ask.clone())
            }
            Ask::Bookmarks(ask) => self.bookmarks.ask(ask.clone()),
            Ask::Profiles(ask) => self.profiles.ask(ask.clone()),
            Ask::Bring(ask) => self.bringing.ask(*ask),
            Ask::Memory(ask) => self.memory.ask(ask.clone()),
            Ask::CheckUpdates => {
                let (tx, rx) = oneshot::channel();
                self.check
                    .as_ref()
                    .and_then(|c| c.upgrade())
                    .ok_or("Updates aren’t available.")
                    .and_then(|c| c.try_send(tx).map(|_| rx).map_err(|_| owner::BUSY))
            }
            _ => return None,
        })
    }
}
pub(super) async fn settle(entry: Command, reply: Reply, revision: Revision) -> (Command, Outcome) {
    let result = match reply {
        Ok(rx) => rx.await.unwrap_or(Err(owner::CLOSED)),
        Err(error) => Err(error),
    };
    let outcome = match result {
        Ok(_) => Outcome::Done(Done {
            revision,
            run: None,
            workspace: None,
            card: None,
            preview: None,
            earlier: None,
            #[cfg(feature = "measure")]
            timing: None,
        }),
        Err(owner::BUSY) => Outcome::Refused(Refusal::Busy),
        Err(owner::STALE) => Outcome::Refused(Refusal::Stale),
        Err(owner::CLOSED) => Outcome::Failed(Error::Unavailable),
        Err(words) => Outcome::Refused(Refusal::Said(words)),
    };
    (entry, outcome)
}
impl Window {
    pub fn export_source(&self) -> Option<crate::data_export::Source> {
        (!self.private).then(|| crate::data_export::Source {
            store: self.export_store.clone(),
            window: self.queue.id,
            windows: self.queue.windows.subscribe(),
            profile: self.issued.canvas.scope.profile,
        })
    }
    /// Native passkey approval requires the foreground thread and an explicit action.
    pub fn credential(
        &self,
        main: &MainThread,
        ask: crate::credentials::CredentialAsk,
    ) -> owner::Result<()> {
        if self.private || !self.queue.changed.same_channel(&main.queue.changed) {
            return Err(owner::STALE);
        }
        self.credentials.upgrade().ok_or(owner::CLOSED)?.ask(ask)
    }
    /// What is asked of the person's passwords. Their replies are secrets, so
    /// like a page's answers they never pass through the queue or a feed.
    pub fn password(&self, ask: crate::passwords::PasswordAsk) -> owner::Result<owner::Receipt> {
        if self.private {
            return Err("A private window keeps no passwords.");
        }
        self.passwords.ask(ask)
    }
    /// Has the system check who is here. Only ever on a press: it shows its
    /// own question.
    pub fn prove(
        &self,
        why: &'static str,
    ) -> impl Future<Output = owner::Result<crate::passwords::Proven>> + use<> {
        let system = (!self.private).then(|| self.system.clone());
        async move { system.ok_or(owner::STALE)?.prove(why).await }
    }
}

impl Window {
    pub fn persistent(&self) -> bool {
        !self.private
            && !self.temporary
            && !cfg!(test)
            && crate::door::window_scope(self.queue.id, self.issued.window, true)
    }
    /// Whether a key or a sign-in of the person's own can be kept from here.
    pub fn keeps_secrets(&self) -> bool {
        self.persistent() && crate::launch::keeps_secrets()
    }

    pub fn account(
        &self,
        request: crate::settings::account::Request,
    ) -> impl Future<Output = owner::Result<crate::settings::account::Reply>> + Send + 'static + use<>
    {
        use crate::settings::account::{self, Reply};
        let store = self
            .keeps_secrets()
            .then(|| self.export_store.upgrade())
            .flatten();
        let private = self.private;
        let window = self.issued.window;
        // A service that answers without an account says what it offers.
        let local = matches!(request, account::Request::Models)
            .then(crate::cards::runs::local_service)
            .flatten();
        async move {
            if private {
                return Err(owner::STALE);
            }
            if let Some(origin) = local {
                return account::local_models(origin)
                    .await
                    .map(Reply::Models)
                    .ok_or("Couldn’t read the models.");
            }
            let Some(store) = store else {
                return Ok(Reply::Out);
            };
            let limits = matches!(request, account::Request::Limit(_));
            let failed = "Couldn’t reach your account. Try again.";
            let runtime = tokio::runtime::Handle::current();
            let result = tokio::task::spawn_blocking(move || {
                runtime.block_on(tokio::time::timeout(
                    std::time::Duration::from_secs(40),
                    account::request(store, window, request),
                ))
            })
            .await
            .map_err(|_| failed)?
            .map_err(|_| failed)?;
            match result {
                Ok(reply) => Ok(reply),
                Err(zephium_account::AccountError::SignedOut) => Ok(Reply::Out),
                Err(zephium_account::AccountError::RateLimited { retry_after }) => {
                    Ok(Reply::Wait(retry_after))
                }
                Err(zephium_account::AccountError::Offline) => {
                    Err("You’re offline. Reconnect and try again.")
                }
                Err(zephium_account::AccountError::InvalidCode) => {
                    Err("That code is wrong or expired. Try again.")
                }
                Err(zephium_account::AccountError::SignupClosed) => {
                    Err("New accounts aren’t available right now.")
                }
                Err(zephium_account::AccountError::Invalid) if limits => {
                    Err("Your plan doesn’t allow that much in a day.")
                }
                Err(zephium_account::AccountError::Invalid) => {
                    Err("Check the email address and try again.")
                }
                Err(
                    zephium_account::AccountError::AvatarInvalid
                    | zephium_account::AccountError::AvatarUnsupported
                    | zephium_account::AccountError::AvatarDimensions
                    | zephium_account::AccountError::AvatarProcessing
                    | zephium_account::AccountError::AvatarTooLarge,
                ) => Err("This picture can’t be used. Choose another one."),
                Err(zephium_account::AccountError::AvatarBusy { retry_after }) => {
                    Ok(Reply::Wait(retry_after))
                }
                Err(zephium_account::AccountError::Vault) => {
                    Err("Couldn’t access your saved sign-in.")
                }
                Err(_) => Err(failed),
            }
        }
    }

    /// The model servers that answer on this computer, for a window that may
    /// keep one.
    pub fn servers_here(
        &self,
    ) -> impl Future<Output = Vec<crate::settings::provider::Here>> + Send + 'static + use<> {
        let allowed = self.keeps_secrets();
        async move {
            if allowed {
                crate::settings::provider::here().await
            } else {
                Vec::new()
            }
        }
    }
    /// Keys of one's own for the services that answer.
    pub fn services(
        &self,
        ask: crate::settings::services::Ask,
    ) -> impl Future<Output = owner::Result<crate::settings::services::Reply>> + Send + 'static + use<>
    {
        let allowed = self.keeps_secrets();
        let profile = self.issued.canvas.scope.profile;
        async move {
            if !allowed {
                return Err("Use a regular profile to save a key.");
            }
            crate::settings::services::ask(profile, ask).await
        }
    }
    pub fn provider(
        &self,
        edit: crate::settings::provider::Edit,
    ) -> impl Future<Output = owner::Result<Option<String>>> + Send + 'static + use<> {
        let allowed = self.keeps_secrets();
        let profile = self.issued.canvas.scope.profile;
        async move {
            if !allowed {
                return Err("Use a regular profile to save a key.");
            }
            tokio::task::spawn_blocking(move || crate::settings::provider::edit(profile, edit))
                .await
                .map_err(|_| owner::CLOSED)?
        }
    }
}
