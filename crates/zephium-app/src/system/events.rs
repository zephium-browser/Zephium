use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock,
    },
    time::Duration,
};
use tokio::sync::broadcast;
use zephium_core::{ids::ProfileId, tasks::SystemEvent};
use zephium_ipc::system::SystemTopicV1 as Topic;

pub static EVENTS: LazyLock<Events> = LazyLock::new(Events::default);

#[derive(Clone)]
pub enum Notice {
    Domain(SystemEvent),
    Tasks,
}

#[derive(Clone)]
pub struct Events {
    tx: broadcast::Sender<(ProfileId, Notice)>,
    lagged: Arc<AtomicU64>,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            tx: broadcast::channel(256).0,
            lagged: Default::default(),
        }
    }
}

impl Events {
    pub fn publish(&self, profile: ProfileId, event: SystemEvent) {
        let _ = self.tx.send((profile, Notice::Domain(event)));
    }

    pub(super) fn tasks_changed(&self, profile: ProfileId) {
        let _ = self.tx.send((profile, Notice::Tasks));
    }

    pub fn subscribe(&self) -> Subscription {
        Subscription {
            rx: Some(self.tx.subscribe()),
            lagged: self.lagged.clone(),
        }
    }

    pub fn lagged(&self) -> u64 {
        self.lagged.load(Ordering::Relaxed)
    }
}

pub struct Subscription {
    rx: Option<broadcast::Receiver<(ProfileId, Notice)>>,
    lagged: Arc<AtomicU64>,
}

impl Subscription {
    pub async fn recv(&mut self) -> Option<(ProfileId, SystemEvent)> {
        loop {
            let (profile, notice) = self.notice().await?;
            if let Notice::Domain(event) = notice {
                return Some((profile, event));
            }
        }
    }

    pub async fn notice(&mut self) -> Option<(ProfileId, Notice)> {
        match self.rx.as_mut()?.recv().await {
            Ok(event) => Some(event),
            Err(broadcast::error::RecvError::Lagged(_)) => {
                self.rx = None;
                self.lagged.fetch_add(1, Ordering::Relaxed);
                None
            }
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }

    pub async fn coalesce(mut self, mut notify: impl FnMut(ProfileId, Vec<Topic>)) {
        let mut pending = BTreeMap::new();
        while let Some((profile, event)) = self.notice().await {
            add(&mut pending, profile, event);
            let deadline = tokio::time::sleep(Duration::from_millis(100));
            tokio::pin!(deadline);
            loop {
                tokio::select! {biased;
                    _=&mut deadline=>break,
                    event=self.notice()=>match event{Some((p,e))=>add(&mut pending,p,e),None=>return},
                }
            }
            for (p, topics) in std::mem::take(&mut pending) {
                notify(p, topics);
            }
        }
    }
}

fn add(pending: &mut BTreeMap<ProfileId, Vec<Topic>>, profile: ProfileId, notice: Notice) {
    let event = match notice {
        Notice::Domain(e) => e,
        Notice::Tasks => {
            let list = pending.entry(profile).or_default();
            for t in [Topic::Tasks, Topic::Inbox] {
                if !list.contains(&t) {
                    list.push(t);
                }
            }
            return;
        }
    };
    let topics: &[_] = match event {
        SystemEvent::TaskCreated { .. }
        | SystemEvent::TaskStateChanged { .. }
        | SystemEvent::AgentFinished { .. } => &[Topic::Tasks, Topic::Inbox],
        SystemEvent::TaskDue { .. } => &[Topic::Tasks],
        SystemEvent::InboxCreated { .. } | SystemEvent::InboxAnswered { .. } => &[Topic::Inbox],
        SystemEvent::GithubUpdate { .. } => &[Topic::Github, Topic::Tasks, Topic::Inbox],
    };
    let list = pending.entry(profile).or_default();
    for t in topics {
        if !list.contains(t) {
            list.push(*t);
        }
    }
}
