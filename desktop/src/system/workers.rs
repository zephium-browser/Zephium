use super::*;
use std::collections::HashMap;
use tokio::sync::{watch, Mutex as AsyncMutex, OnceCell};
use zephium_app::system::{
    coordinator::{self, WorkerProfile},
    github_sync::{self, Environment, GithubSync},
};
use zephium_ipc::ProfilesView;

type Profiles = Arc<[WorkerProfile]>;

pub(super) struct Workers {
    roster: Profiles,
    active: Option<watch::Sender<Profiles>>,
    observed: Option<watch::Receiver<Profiles>>,
    github: HashMap<ProfileId, Arc<GithubWorker>>,
    retiring: HashMap<ProfileId, watch::Sender<bool>>,
    environment: Environment,
    stopped: bool,
}

impl Default for Workers {
    fn default() -> Self {
        Self {
            roster: Arc::default(),
            active: None,
            observed: None,
            github: HashMap::new(),
            retiring: HashMap::new(),
            environment: Environment {
                focused: false,
                low_power: false,
                network_generation: 0,
            },
            stopped: false,
        }
    }
}

pub(super) struct GithubWorker {
    profile: ProfileId,
    sync: OnceCell<Arc<AsyncMutex<GithubSync>>>,
    signals: watch::Sender<Environment>,
    automation: watch::Sender<Environment>,
    closed: watch::Sender<bool>,
}
impl GithubWorker {
    fn start(app: &AppHandle, profile: ProfileId, env: Environment) -> Arc<Self> {
        let (signals, mut rx) = watch::channel(env);
        let (automation, changes) = watch::channel(env);
        let app = app.clone();
        let (closed, mut closing) = watch::channel(false);
        let worker = Arc::new(Self {
            profile,
            sync: OnceCell::new(),
            signals,
            automation,
            closed,
        });
        let owner = worker.clone();
        tauri::async_runtime::spawn(async move {
            let run = async {
                loop {
                    match owner.sync().await {
                        Ok(sync) => return github_sync::run(sync.clone(), rx).await,
                        Err(_) if rx.changed().await.is_err() => return,
                        Err(_) => {}
                    }
                }
            };
            tokio::select! {
                biased;
                _ = closing.wait_for(|v| *v) => (),
                _ = async {tokio::join!(run, super::automations::worker(app,profile,changes));} => (),
            }
        });
        worker
    }

    pub(super) async fn sync(&self) -> Result<&Arc<AsyncMutex<GithubSync>>, GithubErrorV1> {
        self.sync
            .get_or_try_init(|| async {
                let profile = self.profile;
                let db = crate::APP_STORE
                    .get()
                    .ok_or(GithubErrorV1::Unavailable)?
                    .clone();
                let sync = tauri::async_runtime::spawn_blocking(move || {
                    super::github::native(profile, db)
                })
                .await
                .map_err(|_| GithubErrorV1::Unavailable)?
                .map_err(|_| GithubErrorV1::Unavailable)?;
                Ok(Arc::new(AsyncMutex::new(sync)))
            })
            .await
    }

    pub(super) fn closing(&self) -> watch::Receiver<bool> {
        self.closed.subscribe()
    }
}

impl Workers {
    fn replace(&mut self, app: &AppHandle, profiles: Vec<WorkerProfile>) {
        if self.stopped || *self.roster == profiles {
            return;
        }
        self.roster = profiles.into();
        if let Some(tx) = &self.active {
            tx.send_replace(self.roster.clone());
            self.sync_github(app);
        }
    }
    fn sync_github(&mut self, app: &AppHandle) {
        self.retiring
            .retain(|_, exited| exited.receiver_count() != 0);
        self.github.retain(|p, w| {
            let active = self.roster.iter().any(|r| r.profile == *p);
            if !active {
                w.closed.send_replace(true);
                self.retiring.insert(*p, w.closed.clone());
            }
            active
        });
        for r in self.roster.iter() {
            self.github
                .entry(r.profile)
                .or_insert_with(|| GithubWorker::start(app, r.profile, self.environment));
        }
    }
}

pub(super) fn start(app: &AppHandle, state: &SystemState) {
    let (Some(store), Some(control)) = (store(), app.try_state::<Arc<ControlState>>()) else {
        return;
    };
    let mut workers = state.workers.lock().unwrap();
    if workers.stopped || workers.active.is_some() || workers.roster.is_empty() {
        return;
    }
    let (tx, rx) = watch::channel(workers.roster.clone());
    let (roster, observed) = coordinator::Roster::watched(rx);
    workers.active = Some(tx);
    workers.observed = Some(observed);
    workers.sync_github(app);
    let home = app.path().home_dir().ok();
    let app = app.clone();
    let (agents, needs) = (control.agents.clone(), control.needs.clone());
    tauri::async_runtime::spawn(async move {
        let _ = coordinator::run(
            store,
            agents,
            needs,
            roster,
            home,
            |p, t, title| crate::reminders::notify(&app, p, t, title),
            |profile, op| receipts::settle(&app, profile, op),
        )
        .await;
    });
}

pub(crate) fn profiles(
    app: &AppHandle,
    roster: &ProfilesView,
    areas: Vec<(ProfileId, SpaceId, String)>,
) {
    let state = app.state::<SystemState>();
    let profiles = persistent_profiles(roster, &areas);
    {
        let mut inner = state.inner.lock().unwrap();
        if inner
            .last_regular
            .as_ref()
            .is_some_and(|scope| !profiles.iter().any(|p| p.profile == scope.profile))
        {
            inner.last_regular = None;
        }
        if inner.badge.roster(&profiles) && inner.ready {
            state.changed.notify_one();
        }
    }
    state.workers.lock().unwrap().replace(app, profiles);
    if state.inner.lock().unwrap().ready {
        start(app, &state);
    }
}

fn persistent_profiles(
    roster: &ProfilesView,
    areas: &[(ProfileId, SpaceId, String)],
) -> Vec<WorkerProfile> {
    roster
        .profiles
        .iter()
        .filter(|p| p.kind != ProfileKindView::Incognito)
        .filter_map(|p| {
            let profile = ProfileId::parse(&p.id)?;
            Some(WorkerProfile {
                profile,
                areas: areas
                    .iter()
                    .filter(|(p, _, _)| *p == profile)
                    .map(|(_, id, n)| (*id, n.clone()))
                    .collect(),
            })
        })
        .collect()
}

pub(super) fn update_areas(
    app: &AppHandle,
    state: &SystemState,
    profile: ProfileId,
    spaces: &[SpaceView],
) {
    let mut workers = state.workers.lock().unwrap();
    let Some(index) = workers.roster.iter().position(|r| r.profile == profile) else {
        return;
    };
    let old = &workers.roster[index].areas;
    if old.len() == spaces.len()
        && old
            .iter()
            .zip(spaces)
            .all(|((id, name), s)| Some(*id) == SpaceId::parse(&s.id) && *name == s.name)
    {
        return;
    }
    let mut roster = workers.roster.to_vec();
    roster[index].areas = spaces
        .iter()
        .filter_map(|s| Some((SpaceId::parse(&s.id)?, s.name.clone())))
        .collect();
    workers.replace(app, roster);
}

pub(crate) fn retire(app: &AppHandle, profile: ProfileId) -> bool {
    let state = app.state::<SystemState>();
    let (observed, retiring) = {
        let mut workers = state.workers.lock().unwrap();
        let mut roster = workers.roster.to_vec();
        roster.retain(|r| r.profile != profile);
        workers.replace(app, roster);
        let observed = workers
            .observed
            .clone()
            .zip(workers.active.as_ref().map(watch::Sender::subscribe));
        (observed, workers.retiring.get(&profile).cloned())
    };
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            if let Some(retiring) = retiring {
                retiring.closed().await;
            }
            if let Some((mut observed, desired)) = observed {
                return observed
                    .wait_for(|r| {
                        Arc::ptr_eq(r, &desired.borrow()) && !r.iter().any(|p| p.profile == profile)
                    })
                    .await
                    .is_ok();
            }
            true
        })
        .await
        .unwrap_or(false)
    })
}

pub(crate) fn shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<SystemState>() {
        let mut workers = state.workers.lock().unwrap();
        workers.stopped = true;
        workers.active.take();
        for (_, w) in workers.github.drain() {
            w.closed.send_replace(true);
        }
    }
}

pub(super) fn worker(
    app: &AppHandle,
    profile: ProfileId,
) -> Result<Arc<GithubWorker>, GithubErrorV1> {
    app.state::<SystemState>()
        .workers
        .lock()
        .unwrap()
        .github
        .get(&profile)
        .cloned()
        .ok_or(GithubErrorV1::Unavailable)
}

pub(crate) fn environment(app: &AppHandle, change: impl FnOnce(&mut Environment)) {
    if let Some(state) = app.try_state::<SystemState>() {
        let mut workers = state.workers.lock().unwrap();
        let old = workers.environment;
        change(&mut workers.environment);
        if old != workers.environment {
            for w in workers.github.values() {
                w.signals.send_replace(workers.environment);
                if old.low_power != workers.environment.low_power
                    || old.network_generation != workers.environment.network_generation
                {
                    w.automation.send_replace(workers.environment);
                }
            }
        }
    }
}

pub(super) fn automation_changed(app: &AppHandle, profile: ProfileId) {
    if let Ok(w) = worker(app, profile) {
        w.automation.send_modify(|_| {});
    }
}

pub(super) fn changed(app: &AppHandle, profile: ProfileId) {
    if let Ok(w) = worker(app, profile) {
        w.signals.send_modify(|_| {});
        w.automation.send_modify(|_| {});
    }
}

pub(super) fn rescan(app: &AppHandle, include_github: bool) {
    for worker in app
        .state::<SystemState>()
        .workers
        .lock()
        .unwrap()
        .github
        .values()
    {
        if include_github {
            worker.signals.send_modify(|_| {});
        }
        worker.automation.send_modify(|_| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_ipc::{ProfileAvatarStyleView, ProfileAvatarView, ProfileEntryView};

    #[test]
    fn background_profiles_keep_only_their_own_areas_while_a_private_window_is_focused() {
        let entry = |id: ProfileId, kind| ProfileEntryView {
            id: id.to_string(),
            name: "Profile".into(),
            kind,
            avatar: ProfileAvatarView {
                style: ProfileAvatarStyleView::Initials,
                color: 0,
                symbol: 0,
                revision: 0,
            },
        };
        let (p, q, private) = (ProfileId::from(1), ProfileId::from(2), ProfileId::from(3));
        let mut roster = ProfilesView {
            profiles: vec![
                entry(p, ProfileKindView::Default),
                entry(q, ProfileKindView::Named),
                entry(private, ProfileKindView::Incognito),
            ],
            current: Some(p.to_string()),
            private: true,
            private_tabs: Some(1),
        };
        let areas = [
            (p, 1.into(), "A".into()),
            (q, 2.into(), "B".into()),
            (private, 3.into(), "Private".into()),
        ];
        let profiles = persistent_profiles(&roster, &areas);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].areas, [(1.into(), "A".into())]);
        assert_eq!(profiles[1].areas, [(2.into(), "B".into())]);
        roster.profiles.drain(..2);
        assert!(persistent_profiles(&roster, &areas).is_empty());
    }
}
