use super::*;
use crate::{downloads, extensions::ExtensionAsk, sites::SiteAsk};
use std::sync::Weak;
type Reply = owner::Result<owner::Receipt>;
type SendAsk<A> = Box<dyn Fn(A) -> Reply + Send + Sync>;

pub(super) struct Services {
    pub feeds: Feeds,
    settings: SendAsk<SettingChange>,
    sites: SendAsk<SiteAsk>,
    extensions: SendAsk<ExtensionAsk>,
    downloads: Weak<downloads::Library>,
    check: Option<tokio::sync::mpsc::WeakSender<oneshot::Sender<owner::Result<u64>>>>,
}
impl Services {
    pub fn new(profile: &Profile, feeds: Feeds) -> Self {
        Self {
            feeds,
            settings: Box::new(profile.settings.weak_ask()),
            sites: Box::new(profile.controls.weak_ask()),
            extensions: Box::new(profile.extensions.weak_ask()),
            downloads: Arc::downgrade(&profile.downloads),
            check: profile.updates.check.clone(),
        }
    }
    // Submit in ticket order, but don't hold workspace edits behind a native picker.
    pub fn submit(&self, ask: &Ask) -> Option<Reply> {
        Some(match ask {
            Ask::Set(change) => (self.settings)(change.clone()),
            Ask::Site(change) => (self.sites)(change.clone()),
            Ask::Extension(change) => (self.extensions)(change.clone()),
            Ask::Download(change) => self
                .downloads
                .upgrade()
                .ok_or(owner::CLOSED)
                .and_then(|d| d.ask(change.clone())),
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
        }),
        Err(owner::BUSY) => Outcome::Refused(Refusal::Busy),
        Err(owner::STALE) => Outcome::Refused(Refusal::Stale),
        Err(owner::CLOSED) => Outcome::Failed(Error::Unavailable),
        Err(_) => Outcome::Refused(Refusal::Invalid),
    };
    (entry, outcome)
}
impl Window {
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
}
