//! A registration lasts until access is cut, listening stops or this profile closes.
use super::{reviewable, Event, Granted, Permission, Profile};
use crate::door::Product;
use crate::{
    door::presentation::Presentation,
    settings::{SettingChange, Settings},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tokio::{
    sync::{oneshot, watch},
    task::JoinHandle,
};
use zephium_control::{
    catalog::types::Profile as IdentityProfile,
    files::ControlFiles,
    grants::FileGrantIssuer,
    ports::{ClientRegistry, PairApproval, Pairing},
    registry::MemoryRegistry,
    server::Server,
    transport::{Identity, RegularProfile},
    wire::{Error, Pair},
    ScopeSet,
};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_product::{
    connected::{Grant, WorkspaceControl},
    ResourceId, SpaceId,
};

type Failure = zephium_product::Error;
pub(super) struct Local {
    profile: IdentityProfile,
    #[cfg(test)]
    test_dir: std::path::PathBuf,
    settings: crate::owner::Feed<Settings>,
    save: Arc<dyn Fn(SettingChange) -> crate::owner::Result<crate::owner::Receipt> + Send + Sync>,
    registry: Arc<MemoryRegistry>,
    control: WorkspaceControl,
    product: Product,
    visible: Presentation,
    events: async_channel::Sender<Event>,
    files: Mutex<Option<ControlFiles>>,
    issuer: Mutex<Option<Arc<FileGrantIssuer>>>,
    pending: Mutex<Option<(SpaceId, oneshot::Sender<bool>)>>,
    failed: AtomicBool,
}

impl Local {
    pub(super) fn mount(
        profile: &Profile,
        control: WorkspaceControl,
        visible: Presentation,
        events: async_channel::Sender<Event>,
    ) -> (Arc<Self>, JoinHandle<()>) {
        let id = profile.id();
        let name = profile
            .profiles
            .latest()
            .value
            .profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let profile_id = IdentityProfile {
            id: id.to_string(),
            name,
        };
        let registry = Arc::new(MemoryRegistry::default());
        registry.add_profile(profile_id.clone());
        let local = Arc::new(Self {
            profile: profile_id,
            #[cfg(test)]
            test_dir: profile.dir.path.clone(),
            registry,
            settings: profile.settings.feed(),
            save: Arc::new(profile.settings.weak_ask()),
            control,
            product: profile.product(),
            visible,
            events,
            files: Mutex::default(),
            issuer: Mutex::default(),
            pending: Mutex::default(),
            failed: AtomicBool::new(false),
        });
        let server = tokio::spawn(local.clone().serve(profile.jobs.stopping.subscribe()));
        (local, server)
    }
    pub(super) fn issuer(&self) -> Option<Arc<FileGrantIssuer>> {
        self.enabled().then(|| self.issuer.lock().ok()?.clone())?
    }
    pub(super) fn enabled(&self) -> bool {
        self.settings.borrow().value.enabled(Preference::Outside)
    }
    pub(super) fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    pub(super) async fn enable(&self, on: bool) -> Result<(), Failure> {
        (self.save)(SettingChange::Set(
            Preference::Outside,
            PreferenceValue::Switch(on),
        ))
        .map_err(|_| Failure::Unavailable)?
        .await
        .map_err(|_| Failure::Unavailable)?
        .map_err(|_| Failure::Unavailable)?;
        Ok(())
    }
    pub(super) fn grants(&self) -> Vec<Granted> {
        let clients = self.registry.list(&self.profile.id).unwrap_or_default();
        self.control
            .grants()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|g| {
                let client = clients.iter().find(|c| c.id == g.client)?;
                if client.kind == zephium_control::ports::ClientKind::Session {
                    return None;
                }
                Some(Granted {
                    id: ResourceId::parse(&g.client)?,
                    space: g.space,
                    label: Some(client.label.clone()),
                    client: g.client,
                    pages: g.pages,
                    change: g.change,
                    workflows: g.workflows,
                })
            })
            .collect()
    }
    pub(super) async fn cut(self: &Arc<Self>, g: &Granted) -> Result<(), Failure> {
        let local = self.clone();
        let id = g.client.clone();
        let space = g.space;
        let paired = g.label.is_some();
        // A commit can hold the grant lock. Never wait for it on the UI thread.
        tokio::task::spawn_blocking(move || {
            local
                .registry
                .revoke(&id)
                .map_err(|_| Failure::Unavailable)?;
            local
                .control
                .revoke(id.clone(), space)
                .map_err(|_| Failure::Unavailable)?;
            if paired
                && let Some(files) = local
                    .files
                    .lock()
                    .map_err(|_| Failure::Unavailable)?
                    .as_ref()
            {
                files.delete_token(&id).map_err(|_| Failure::Unavailable)?;
            }
            Ok(())
        })
        .await
        .map_err(|_| Failure::Unavailable)?
    }
    fn disconnect(&self) {
        if let Ok(mut issuer) = self.issuer.lock()
            && let Some(server) = issuer.take()
        {
            server.close()
        }
        if let Ok(grants) = self.control.grants() {
            for g in grants {
                let _ = self.registry.revoke(&g.client);
                let _ = self.control.revoke(g.client.clone(), g.space);
                if let Ok(files) = self.files.lock()
                    && let Some(files) = files.as_ref()
                {
                    let _ = files.delete_token(&g.client);
                }
            }
        }
    }
    async fn serve(self: Arc<Self>, mut stop: watch::Receiver<bool>) {
        let mut settings = self.settings.clone();
        loop {
            let on = settings
                .borrow_and_update()
                .value
                .enabled(Preference::Outside);
            self.failed.store(false, Ordering::Release);
            self.control.notify_access();
            let changed = async {
                tokio::select! {
                    _=stop.wait_for(|b|*b)=>true,
                    result=settings.wait_for(|v|v.value.enabled(Preference::Outside)!=on)=>result.is_err(),
                }
            };
            tokio::pin!(changed);
            let ending = if on {
                tokio::select! {
                    biased;
                    end=&mut changed=>end,
                    _=self.listen()=>{
                        self.disconnect();
                        self.failed.store(true,Ordering::Release);
                        self.control.notify_access();
                        changed.await
                    }
                }
            } else {
                changed.await
            };
            self.disconnect();
            if ending {
                break;
            }
        }
    }
    async fn listen(self: &Arc<Self>) -> std::io::Result<()> {
        #[cfg(test)]
        let (id, path) = (
            Identity::parse(&format!("app.zephium.test-{}", self.profile.id))?,
            self.test_dir.join("control"),
        );
        #[cfg(not(test))]
        let id = Identity::parse(crate::launch::identifier())?;
        #[cfg(not(test))]
        let path = id.control_dir()?;
        #[cfg(all(windows, not(test)))]
        crate::ProfileDirectory::private(
            path.parent()
                .ok_or(std::io::ErrorKind::InvalidInput)?
                .to_owned(),
        )
        .map_err(std::io::Error::other)?;
        let files = ControlFiles::open(path, true)?;
        let server = Server::new(
            self.registry.clone(),
            Arc::new(self.control.clone()),
            self.clone(),
            files,
        );
        let (_owner, profiles) = watch::channel(vec![RegularProfile {
            id: self.profile.id.clone(),
            name: self.profile.name.clone(),
            default: true,
        }]);
        server
            .run_with(
                id,
                crate::launch::version()
                    .unwrap_or(env!("CARGO_PKG_VERSION"))
                    .into(),
                profiles,
                std::future::pending(),
                |files| {
                    let issuer = FileGrantIssuer::bundled(self.registry.clone(), files.clone())
                        .map_err(|_| std::io::ErrorKind::Other)?;
                    *self.files.lock().map_err(|_| std::io::ErrorKind::Other)? =
                        Some(files.clone());
                    *self.issuer.lock().map_err(|_| std::io::ErrorKind::Other)? =
                        Some(Arc::new(issuer));
                    Ok(())
                },
            )
            .await
    }
}
#[async_trait::async_trait]
impl Pairing for Local {
    async fn decide(
        &self,
        pid: u32,
        client: &str,
        pair: &Pair,
        profile: Option<&IdentityProfile>,
    ) -> Result<PairApproval, Error> {
        if !self.enabled()
            || profile.is_some_and(|p| p.id != self.profile.id)
            || !reviewable(&pair.name)
        {
            return Err(Error::ConfirmDeclined);
        }
        let scope = self.visible.window_scope().ok_or(Error::ConfirmDeclined)?;
        let snapshot = self
            .product
            .snapshot(scope)
            .await
            .map_err(|_| Error::Unavailable)?;
        let space = snapshot
            .spaces
            .iter()
            .find(|s| s.id == scope.space)
            .ok_or(Error::Scope)?;
        let detail = format!(
            "“{}” (local process {pid}) wants to read notes, tasks, answers and shared knowledge in “{}”. Allowing changes also lets it read open pages and add work in this space.",
            pair.name, space.name
        );
        if !reviewable(&detail) {
            return Err(Error::ConfirmDeclined);
        }
        let (reply, rx) = oneshot::channel();
        self.events
            .try_send(Event::Outside(Permission {
                scope,
                run: ResourceId::generate(),
                detail,
                can_allow: true,
                pairing: true,
                reply: Some(reply),
            }))
            .map_err(|_| Error::Busy)?;
        let choice = rx.await.map_err(|_| Error::ConfirmDeclined)?;
        if !choice.allow {
            let _ = choice.receipt.send(true);
            return Err(Error::ConfirmDeclined);
        }
        if !self.enabled() || !self.visible.active_scope(scope) {
            return Err(Error::ConfirmDeclined);
        }
        let change = choice.change;
        self.control
            .grant(Grant {
                client: client.into(),
                space: scope.space,
                change,
                pages: change,
                workflows: vec![],
            })
            .await?;
        *self.pending.lock().map_err(|_| Error::Unavailable)? = Some((scope.space, choice.receipt));
        Ok(PairApproval {
            profile: self.profile.clone(),
            scopes: ScopeSet::workspace(change),
        })
    }
    fn finished(&self, client: &str, registered: bool) {
        if let Ok(mut pending) = self.pending.lock()
            && let Some((space, receipt)) = pending.take()
        {
            if !registered {
                let _ = self.control.revoke(client.into(), space);
            }
            let _ = receipt.send(registered);
            self.control.notify_access();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tokio::io::BufReader;
    use zephium_control::{transport, wire};

    #[tokio::test]
    async fn off_until_enabled_single_listener_and_two_independent_clients() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (window, writer) = crate::contract::Window::connect(&profile).await.unwrap();
        let canvas = window.current().canvas.clone();
        let pages = Presentation::default();
        pages.bind(canvas.bindings.clone());

        let (events, rx) = async_channel::bounded(8);
        let (control, _requests) = profile.product().control();
        let (local, server) = Local::mount(&profile, control, pages.clone(), events);
        let exercise = async {
            let path = temp.path().join("control");
            tokio::task::yield_now().await;
            assert!(!local.enabled() && !path.exists());
            local.enable(true).await.unwrap();
            let discovery = loop {
                if let Ok(files) = ControlFiles::open(path.clone(), false)
                    && let Ok(d) = files.discovery()
                {
                    break d;
                }
                assert!(!local.failed());
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            };
            assert_eq!(discovery.profiles.len(), 1);
            assert!(local.listen().await.is_err());
            let id = Identity::parse(&format!("app.zephium.test-{}", profile.id())).unwrap();
            let pair = async |kind: &str| {
                let stream = transport::connect(id.clone(), &discovery).await.unwrap();
                let (r, mut tx) = tokio::io::split(stream);
                let mut lines = wire::Lines::new(BufReader::new(r), wire::RESPONSE_BYTES);
                let hello = json!({
                    "jsonrpc":"2.0","id":1,"method":"hello",
                    "params":{
                        "protocol":wire::PROTOCOL,
                        "client":{"name":kind,"version":"1","kind":kind},
                        "pair":{"kind":kind,"name":kind}
                    }
                });
                wire::send(&mut tx, &hello, wire::REQUEST_BYTES)
                    .await
                    .unwrap();
                let Event::Outside(mut prompt) = rx.recv().await.unwrap() else {
                    panic!()
                };
                assert!(prompt.pairing);
                pages.active(true);
                assert!(prompt.choose(true, kind == "cli").unwrap().await.unwrap());
                assert_eq!(
                    lines.next::<Value>().await.unwrap().unwrap()["result"]["workspace"],
                    true
                );
                (tx, lines)
            };
            let (mut a, mut first) = pair("cli").await;
            let (mut b, mut second) = pair("mcp").await;
            let grants = local.grants();
            assert_eq!(grants.len(), 2);
            let call = json!({
                "jsonrpc":"2.0","id":2,"method":"call",
                "params":{"action":"workspace.inspect","params":{"request":{"op":"spaces"}}}
            });
            let watch = json!({
                "jsonrpc":"2.0","id":3,"method":"call",
                "params":{"action":"workspace.watch","params":{
                    "space":canvas.scope.space,"workspace":canvas.scope.workspace,"after":i64::MAX
                }}
            });
            wire::send(&mut a, &watch, wire::REQUEST_BYTES)
                .await
                .unwrap();
            wire::send(&mut b, &call, wire::REQUEST_BYTES)
                .await
                .unwrap();
            assert_eq!(
                second.next::<Value>().await.unwrap().unwrap()["result"]["rows"][0]["id"],
                json!(canvas.scope.space)
            );
            local
                .cut(grants.iter().find(|g| g.change).unwrap())
                .await
                .unwrap();
            let lost = first.next::<Value>().await.unwrap().unwrap();
            assert!(
                lost["method"] == "access" && lost["params"].is_null() || lost["error"].is_object()
            );
            assert_eq!(local.grants().len(), 1);
            local.enable(false).await.unwrap();
            while !local.grants().is_empty() || path.join("endpoint.json").exists() {
                tokio::task::yield_now().await;
            }
            profile.jobs.stopping.send_replace(true);
            server.await.unwrap();
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), exercise)
            .await
            .unwrap();
        assert!(writer.finish().await);
        drop(window);
        drop(local);
        assert!(profile.close().await);
    }
}
