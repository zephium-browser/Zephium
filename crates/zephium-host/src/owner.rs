//! One serial, bounded mailbox per profile service. Publish before settling.
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Feed<T> = watch::Receiver<Arc<State<T>>>;
pub type Receipt = oneshot::Receiver<Result<u64>>;
pub const BUSY: &str = "Too many changes are waiting. Try again shortly.";
pub const CLOSED: &str = "This profile has closed.";
pub const STALE: &str = "This has changed. Check it and try again.";

pub struct State<T> {
    pub revision: u64,
    pub value: Arc<T>,
    pub error: Option<&'static str>,
}

type Job<A> = (A, oneshot::Sender<Result<u64>>);
pub struct Owner<A, T> {
    send: mpsc::Sender<Job<A>>,
    feed: Feed<T>,
    worker: tokio::task::JoinHandle<bool>,
}
/// What a window holds of an owner. It never keeps a closing profile's
/// queue open: once the owner drains, an ask is refused.
#[derive(Clone)]
pub(crate) struct Line<A>(mpsc::WeakSender<Job<A>>);
impl<A> Line<A> {
    pub(crate) fn ask(&self, ask: A) -> Result<Receipt> {
        give(&self.0.upgrade().ok_or(CLOSED)?, ask)
    }
}
fn give<A>(send: &mpsc::Sender<Job<A>>, ask: A) -> Result<Receipt> {
    let (tx, rx) = oneshot::channel();
    send.try_send((ask, tx)).map_err(|e| match e {
        mpsc::error::TrySendError::Full(_) => BUSY,
        mpsc::error::TrySendError::Closed(_) => CLOSED,
    })?;
    Ok(rx)
}
impl<A: Send + 'static, T: Send + Sync + 'static> Owner<A, T> {
    pub(crate) fn line(&self) -> Line<A> {
        Line(self.send.downgrade())
    }
    pub(crate) fn new(initial: T, apply: impl FnMut(A, &T) -> Result<T> + Send + 'static) -> Self {
        Self::with_final(initial, apply, None)
    }
    /// Run one last operation after all writers have disconnected.
    pub(crate) fn with_final(
        initial: T,
        mut apply: impl FnMut(A, &T) -> Result<T> + Send + 'static,
        last: Option<A>,
    ) -> Self {
        let (send, mut queue) = mpsc::channel::<Job<A>>(32);
        let (publish, feed) = watch::channel(Arc::new(State {
            revision: 0,
            value: Arc::new(initial),
            error: None,
        }));
        let worker = tokio::spawn(async move {
            while let Some((ask, settle)) = queue.recv().await {
                let old = publish.borrow().clone();
                let revision = old.revision + 1;
                let value = old.value.clone();
                let Ok((next, result)) = tokio::task::spawn_blocking(move || {
                    let result = apply(ask, &value);
                    (apply, result)
                })
                .await
                else {
                    let _ = settle.send(Err("The operation stopped unexpectedly."));
                    return false;
                };
                apply = next;
                let error = result.as_ref().err().copied();
                publish.send_replace(Arc::new(State {
                    revision,
                    value: result.map(Arc::new).unwrap_or_else(|_| old.value.clone()),
                    error,
                }));
                let _ = settle.send(error.map_or(Ok(revision), Err));
            }
            let Some(last) = last else { return true };
            let old = publish.borrow().value.clone();
            tokio::task::spawn_blocking(move || apply(last, &old).is_ok())
                .await
                .unwrap_or(false)
        });
        Self { send, feed, worker }
    }
    /// A private profile can observe a filtered value but has no write port.
    pub(crate) fn following(&self, project: fn(&T) -> T) -> Self {
        let mut source = self.feed();
        let snapshot = move |source: &mut Feed<T>| {
            let state = source.borrow_and_update();
            Arc::new(State {
                revision: state.revision,
                value: Arc::new(project(&state.value)),
                error: None,
            })
        };
        let (publish, feed) = watch::channel(snapshot(&mut source));
        let (send, mut stop) = mpsc::channel::<Job<A>>(1);
        let worker = tokio::spawn(async move {
            loop {
                tokio::select! {
                    ask = stop.recv() => {
                        let Some((_, reply)) = ask else { break };
                        let _ = reply.send(Err("Change this in the original window."));
                    }
                    result = source.changed() => {
                        if result.is_err() { break; }
                        publish.send_replace(snapshot(&mut source));
                    }
                }
            }
            true
        });
        Self { send, feed, worker }
    }
    pub fn feed(&self) -> Feed<T> {
        self.feed.clone()
    }
    pub fn latest(&self) -> Arc<State<T>> {
        self.feed.borrow().clone()
    }
    pub fn ask(&self, ask: A) -> Result<Receipt> {
        give(&self.send, ask)
    }
    /// A window can outlive shutdown. Its setting control must not hold the mailbox open.
    pub(crate) fn weak_ask(&self) -> impl Fn(A) -> Result<Receipt> + Send + Sync + use<A, T> {
        let send = self.send.downgrade();
        move |ask| {
            let (tx, rx) = oneshot::channel();
            send.upgrade()
                .ok_or(CLOSED)?
                .try_send((ask, tx))
                .map_err(|_| BUSY)?;
            Ok(rx)
        }
    }
    /// For a background worker that must go through this owner's serial queue.
    pub(crate) fn submitter(&self) -> impl Fn(A) -> Result<u64> + Send + Sync + use<A, T> {
        let send = self.send.clone();
        move |ask| {
            let (done, result) = oneshot::channel();
            send.blocking_send((ask, done)).map_err(|_| CLOSED)?;
            result.blocking_recv().map_err(|_| CLOSED)?
        }
    }

    /// Coalesce edge-triggered native notifications behind an in-flight read.
    pub(crate) fn notifications(
        &self,
        refresh: fn() -> A,
    ) -> (mpsc::Sender<()>, tokio::task::JoinHandle<()>) {
        let (notify, mut events) = mpsc::channel(1);
        let send = self.send.clone();
        let task = tokio::spawn(async move {
            while events.recv().await.is_some() {
                // A read that failed may have held the last change there
                // will be, such as a download ending: it is asked again.
                let mut after = [1, 5, 20].map(Duration::from_secs).into_iter();
                loop {
                    let (done, result) = oneshot::channel();
                    if send.send((refresh(), done)).await.is_err() {
                        return;
                    }
                    let Ok(told) = result.await else { return };
                    let Some(wait) = told.err().and_then(|_| after.next()) else {
                        break;
                    };
                    // A newer change is read at once, and none after the
                    // last is sent.
                    match tokio::time::timeout(wait, events.recv()).await {
                        Ok(None) => return,
                        Ok(Some(())) | Err(_) => {}
                    }
                }
            }
        });
        (notify, task)
    }
    pub(crate) async fn drain(self) -> bool {
        drop(self.send);
        self.worker.await.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_change_whose_reading_failed_is_read_again() {
        let mut reads = 0;
        let owner = Owner::new(0, move |(), _: &u32| {
            reads += 1;
            if reads == 1 {
                return Err(BUSY);
            }
            Ok(reads)
        });
        let mut feed = owner.feed();
        let (notify, task) = owner.notifications(|| ());
        notify.send(()).await.unwrap();
        let read = feed.wait_for(|state| *state.value > 0);
        let read = tokio::time::timeout(Duration::from_secs(8), read).await;
        assert!(read.is_ok(), "the change was never read");
        drop(notify);
        task.await.unwrap();
    }
}
