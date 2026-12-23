use super::*;
use std::path::PathBuf;
use tokio::sync::broadcast;
pub use zephium_product::outside::{
    Apart, Busy, CopyError, CopyEvents, CopyState, Place, Preview, Seen, StoredCopy,
};

type Reply<T> = oneshot::Sender<Result<T, CopyError>>;
pub(super) enum Request {
    List(Reply<Vec<StoredCopy>>),
    Apart(Session, Reply<Apart>),
    Preview(Session, Reply<Preview>),
    Discard(Session, Reply<Preview>),
    Join(Session, Seen, Reply<Apart>),
    Undo(Session, Reply<()>),
    Remove(Session, Seen, Reply<()>),
}

impl Request {
    pub(super) async fn handle(self, sessions: &Sessions, visible: &runs::Presentation) {
        match self {
            Self::List(tx) => {
                let _ = tx.send(sessions.copies().await);
            }
            Self::Apart(key, tx) => {
                let _ = tx.send(sessions.apart(key).await);
            }
            Self::Preview(key, tx) => {
                let _ = tx.send(sessions.preview_joining(key).await);
            }
            Self::Discard(key, tx) => {
                let _ = tx.send(sessions.preview_discard(key).await);
            }
            Self::Join(key, seen, tx) => {
                if !tx.is_closed() && visible.active_scope(key.scope) {
                    let _ = tx.send(sessions.join(key, seen).await);
                } else {
                    let _ = tx.send(Err(CopyError::Invalid));
                }
            }
            Self::Undo(key, tx) => {
                if !tx.is_closed() && visible.active_scope(key.scope) {
                    let _ = tx.send(sessions.take_back_join(key).await);
                } else {
                    let _ = tx.send(Err(CopyError::Invalid));
                }
            }
            Self::Remove(key, seen, tx) => {
                if !tx.is_closed() && visible.active_scope(key.scope) {
                    let _ = tx.send(sessions.throw_away(key, seen).await);
                } else {
                    let _ = tx.send(Err(CopyError::Invalid));
                }
            }
        }
    }
}

impl Outside {
    pub fn copy_events(&self) -> broadcast::Receiver<(Session, CopyState)> {
        self.copies.subscribe()
    }
    pub fn cancel_copy(&self, key: Session) {
        self.copies.cancel(key)
    }
    async fn copy<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Result<T, CopyError> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .send(Command::Copy(Box::new(request(tx))))
            .await
            .map_err(|_| CopyError::Storage)?;
        rx.await.map_err(|_| CopyError::Storage)?
    }
    pub async fn copies(&self) -> Result<Vec<StoredCopy>, CopyError> {
        self.copy(Request::List).await
    }
    pub async fn apart(&self, key: Session) -> Result<Apart, CopyError> {
        self.copy(|tx| Request::Apart(key, tx)).await
    }
    pub async fn preview_joining(&self, key: Session) -> Result<Preview, CopyError> {
        self.copy(|tx| Request::Preview(key, tx)).await
    }
    pub async fn preview_discard(&self, key: Session) -> Result<Preview, CopyError> {
        self.copy(|tx| Request::Discard(key, tx)).await
    }
    pub async fn join(&self, key: Session, seen: Seen) -> Result<Apart, CopyError> {
        self.copy(|tx| Request::Join(key, seen, tx)).await
    }
    pub async fn take_back_join(&self, key: Session) -> Result<(), CopyError> {
        self.copy(|tx| Request::Undo(key, tx)).await
    }
    pub async fn throw_away(&self, key: Session, seen: Seen) -> Result<(), CopyError> {
        self.copy(|tx| Request::Remove(key, seen, tx)).await
    }
    pub async fn busy(&self, folder: PathBuf) -> Result<Vec<Busy>, Error> {
        self.call(|tx| Command::Busy(folder, tx)).await
    }
    pub async fn start_after(
        &self,
        after: Session,
        scope: Scope,
        provider: agent::Provider,
        place: Place,
        words: String,
    ) -> Result<Session, Error> {
        self.call(|tx| Command::Wait(Box::new((after, scope, provider, place, words)), tx))
            .await
    }
    pub async fn cancel_waiting(&self, key: Session) -> Result<(), Error> {
        self.call(|tx| Command::CancelWait(key, tx)).await
    }
}
