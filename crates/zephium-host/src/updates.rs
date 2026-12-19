//! One signed update at a time. Installation stays behind clean session shutdown.
use crate::{
    cards::Profile,
    owner,
    updater::{State, Updates},
};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tokio::sync::{mpsc, oneshot, watch};
use zephium_core::preferences::Preference;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Unavailable,
    Idle,
    Checking,
    Current,
    Available,
    Ready,
    Failed,
}
type Request = oneshot::Sender<owner::Result<u64>>;
pub(crate) struct Control {
    pub feed: watch::Receiver<Arc<Status>>,
    pub check: Option<mpsc::WeakSender<Request>>,
}
impl Default for Control {
    fn default() -> Self {
        Self {
            feed: watch::channel(Arc::new(Status::Unavailable)).1,
            check: None,
        }
    }
}

pub struct Session {
    checks: mpsc::Sender<Request>,
    task: tokio::task::JoinHandle<Option<Updates>>,
}
impl Session {
    pub async fn finish(self, clean: bool, deadline: Instant) -> bool {
        drop(self.checks);
        match self.task.await {
            Ok(Some(update)) => update.finish(clean, deadline).await,
            Ok(None) => true,
            Err(_) => false,
        }
    }
}
impl Profile {
    pub fn start_updates(&mut self, root: PathBuf, current: &'static str) -> Session {
        let (checks, mut requests) = mpsc::channel::<Request>(1);
        let (publish, feed) = watch::channel(Arc::new(Status::Idle));
        self.updates = Control {
            feed,
            check: Some(checks.downgrade()),
        };
        if self.settings.latest().value.enabled(Preference::Updates) {
            let _ = checks.try_send(oneshot::channel().0);
        }
        let task = tokio::spawn(async move {
            while let Some(request) = requests.recv().await {
                let active = Updates::start(current, root.clone());
                let mut state = active.state();
                publish.send_replace(Arc::new(Status::Checking));
                let _ = request.send(Ok(0));
                loop {
                    let status = match *state.borrow_and_update() {
                        State::Idle => Status::Checking,
                        State::Available => Status::Available,
                        State::Ready => Status::Ready,
                        State::Failed => Status::Failed,
                    };
                    publish.send_if_modified(|old| {
                        if **old == status {
                            return false;
                        }
                        *old = Arc::new(status);
                        true
                    });
                    tokio::select! {
                        result=state.changed()=>{
                            if result.is_err(){
                                if status==Status::Ready {return Some(active)}
                                if status==Status::Checking {publish.send_replace(Arc::new(Status::Current));}
                                else if status!=Status::Failed {publish.send_replace(Arc::new(Status::Failed));}
                                break;
                            }
                        }
                        next=requests.recv()=>{
                            let Some(next)=next else {return Some(active)};
                            let _=next.send(Err(owner::BUSY));
                        }
                    }
                }
            }
            None
        });
        Session { checks, task }
    }
}
