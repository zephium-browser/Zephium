//! Stand-ins for the person and for the app, used by tests of other crates too.
use crate::{
    catalog::{Action, Name},
    ports::*,
    reply::Reply,
    wire::{Error, Pair},
};
use async_trait::async_trait;
use std::sync::Mutex;
use tokio::sync::{mpsc, oneshot};

pub fn pending(name: Name, access: Access) -> Execution {
    Execution::new(name, access)
}
pub fn disconnect(execution: &Execution) {
    execution.withdraw();
}

pub struct Decision {
    pub name: String,
    pub answer: oneshot::Sender<Result<PairApproval, Error>>,
}
pub struct FakePairing(pub mpsc::Sender<Decision>);
#[async_trait]
impl Pairing for FakePairing {
    async fn decide(
        &self,
        _: u32,
        _: &str,
        pair: &Pair,
        _: Option<&Profile>,
    ) -> Result<PairApproval, Error> {
        let (answer, rx) = oneshot::channel();
        self.0
            .try_send(Decision {
                name: pair.name.clone(),
                answer,
            })
            .map_err(|_| Error::Busy)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
}

type Held = oneshot::Sender<(Execution, Action)>;
#[derive(Default)]
pub struct FakeHost {
    pub commits: std::sync::atomic::AtomicUsize,
    pub reply: Mutex<Reply>,
    /// Hand the next command out instead of answering it.
    pub hold: Mutex<Option<Held>>,
    /// Answer only after this, with the change already made.
    pub settle: Mutex<Option<oneshot::Receiver<()>>>,
}
#[async_trait]
impl ActionHost for FakeHost {
    async fn execute(&self, execution: Execution, action: Action) -> Result<Reply, Error> {
        let hold = self.hold.lock().unwrap().take();
        if let Some(hold) = hold {
            let _ = hold.send((execution, action));
            return std::future::pending().await;
        }
        let reply = execution.step(|_| {
            self.commits
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(self.reply.lock().unwrap().clone())
        });
        let settle = self.settle.lock().unwrap().take();
        if let Some(settle) = settle {
            let _ = settle.await;
        }
        reply
    }
}

pub async fn connect(
    server: std::sync::Arc<crate::server::Server>,
    hello: crate::wire::Hello,
) -> Result<crate::client::Client, Error> {
    let (client, peer) = tokio::io::duplex(8192);
    tokio::spawn(async move {
        if let Some(connection) = server.admit(Box::new(peer), std::process::id()) {
            connection.await;
        }
    });
    crate::client::Client::handshake(Box::new(client), hello).await
}
