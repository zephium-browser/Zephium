//! A connection the person allowed lasts until they remove it. It is live
//! while this profile is open and its switch is on.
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
    files::{ControlFiles, Known},
    grants::FileGrantIssuer,
    ports::{ClientKind, PairApproval, Pairing, Profile as IdentityProfile},
    registry::Registry,
    server::Server,
    transport::{Identity, Listener, RegularProfile},
    wire::{Error, Pair},
};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_product::{
    connected::{Grant, WorkspaceControl},
    ResourceId, SpaceId,
};

type Failure = zephium_product::Error;
pub(super) struct Local {
    profile: IdentityProfile,
    /// A window that keeps nothing listens under a name of its own.
    temporary: bool,
    #[cfg(test)]
    test_dir: std::path::PathBuf,
    settings: crate::owner::Feed<Settings>,
    save: Arc<dyn Fn(SettingChange) -> crate::owner::Result<crate::owner::Receipt> + Send + Sync>,
    registry: Arc<Registry>,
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
        let registry = Arc::new(Registry::default());
        registry.add_profile(profile_id.clone());
        let local = Arc::new(Self {
            profile: profile_id,
            temporary: profile.dir.temporary,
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
        (self.enabled() || self.session_tools()).then(|| self.issuer.lock().ok()?.clone())?
    }
    /// Whether agents started on a canvas are given its workspace.
    pub(super) fn session_tools(&self) -> bool {
        self.settings
            .borrow()
            .value
            .enabled(Preference::SessionTools)
    }
    pub(super) fn enabled(&self) -> bool {
        self.settings.borrow().value.enabled(Preference::Outside)
    }
    /// The programs the person lets start with what they set up for them.
    pub(super) fn own_setups(&self) -> std::collections::HashSet<String> {
        match self.settings.borrow().value.value(Preference::OwnSetup) {
            PreferenceValue::Text(all) => all.lines().map(str::to_owned).collect(),
            _ => Default::default(),
        }
    }
    pub(super) fn listening(&self) -> bool {
        self.enabled()
            && self
                .files()
                .is_some_and(|files| files.discovery().is_ok_and(|d| d.pid == std::process::id()))
    }
    pub(super) fn failed(&self) -> bool {
        self.enabled() && self.failed.load(Ordering::Acquire)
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
        let clients = self.registry.list(&self.profile.id);
        self.control
            .grants()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|g| {
                let client = clients.iter().find(|c| c.client == g.client)?;
                if client.kind == ClientKind::Session {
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
                    sites: g.sites,
                })
            })
            .collect()
    }
    /// Lets a connected program work, or only look, from now on.
    pub(super) async fn let_work(&self, g: &Granted, work: bool) -> Result<(), Failure> {
        let mut grants = self.control.grants().map_err(|_| Failure::Unavailable)?;
        let at = grants
            .iter()
            .position(|v| v.client == g.client && v.space == g.space)
            .ok_or(Failure::Missing)?;
        let grant = Grant {
            change: work,
            ..grants.swap_remove(at)
        };
        // Taking it back ends what is under way first.
        self.control
            .revoke(&g.client, g.space)
            .map_err(|_| Failure::Unavailable)?;
        self.registry.let_work(&g.client, work);
        self.control
            .grant(grant)
            .await
            .map_err(|_| Failure::Unavailable)?;
        self.remember(&g.client);
        Ok(())
    }
    pub(super) async fn cut(self: &Arc<Self>, g: &Granted) -> Result<(), Failure> {
        let local = self.clone();
        let id = g.client.clone();
        let space = g.space;
        let paired = g.label.is_some();
        // A commit can hold the grant lock. Never wait for it on the UI thread.
        tokio::task::spawn_blocking(move || {
            local.registry.revoke(&id);
            let revoked = local.control.revoke(&id, space);
            // Forget the credential even if the writer could not clean up
            // the suspended work after access was removed.
            if paired
                && let Some(files) = local
                    .files
                    .lock()
                    .map_err(|_| Failure::Unavailable)?
                    .as_ref()
            {
                files.forget(&id).map_err(|_| Failure::Unavailable)?;
            }
            revoked.map_err(|_| Failure::Unavailable)
        })
        .await
        .map_err(|_| Failure::Unavailable)?
    }
    /// Those the person allowed earlier are connected again.
    async fn restore(&self, files: &ControlFiles) {
        for known in files.known(&self.profile.id) {
            let Some(space) = known.caller.space.as_deref().and_then(SpaceId::parse) else {
                continue;
            };
            let client = known.caller.client.clone();
            let grant = Grant {
                client: client.clone(),
                space,
                change: known.caller.work,
                pages: false,
                workflows: vec![],
                sites: known.sites,
            };
            match self.control.grant(grant).await {
                Ok(()) => {
                    if self.registry.register(known.caller, known.digest).is_err() {
                        let _ = self.control.revoke(&client, space);
                    }
                }
                // Its space is gone, and with it what it was let into.
                Err(Error::NotFound) => {
                    let _ = files.forget(&client);
                }
                Err(_) => {}
            }
        }
    }
    fn files(&self) -> Option<ControlFiles> {
        self.files.lock().ok()?.clone()
    }
    fn remember(&self, client: &str) {
        let grants = self.control.grants().unwrap_or_default();
        if let Some(files) = self.files()
            && let Some((caller, digest)) = self.registry.known(client)
            && let Some(grant) = grants.into_iter().find(|g| g.client == client)
        {
            let sites = grant.sites;
            if files
                .remember(Known {
                    caller,
                    digest,
                    sites,
                })
                .is_err()
            {
                eprintln!("A connection could not be kept for next time");
            }
        }
    }
    pub(super) fn site_allowed(&self, client: &str, _site: &str) {
        let session = self.registry.known(client);
        if session.is_some_and(|(caller, _)| caller.kind != ClientKind::Session) {
            self.remember(client);
        }
    }
    fn disconnect(&self) {
        if let Ok(mut files) = self.files.lock() {
            *files = None;
        }
        if let Ok(mut issuer) = self.issuer.lock()
            && let Some(server) = issuer.take()
        {
            server.close()
        }
        if let Ok(grants) = self.control.grants() {
            for g in grants {
                self.registry.revoke(&g.client);
                let _ = self.control.disconnect(&g.client, g.space);
            }
        }
    }
    async fn serve(self: Arc<Self>, mut stop: watch::Receiver<bool>) {
        let mut settings = self.settings.clone();
        let mut listener: Option<Listener> = None;
        loop {
            let wanted = |v: &Settings| {
                (
                    v.enabled(Preference::Outside),
                    v.enabled(Preference::SessionTools),
                )
            };
            let now = wanted(&settings.borrow_and_update().value);
            let on = now.0 || now.1;
            #[cfg(windows)]
            if !on && let Some(bound) = listener.take() {
                tokio::select! {
                    _ = stop.wait_for(|b| *b) => break,
                    result = bound.close() => if result.is_err() {
                        eprintln!("Could not confirm the local connection closed");
                    },
                }
                // A switch may have changed during shutdown. Any new bind
                // still has to claim the first instance, even after a timeout.
                continue;
            }
            self.failed.store(false, Ordering::Release);
            self.control.notify_access();
            let changed = async {
                tokio::select! {
                    _=stop.wait_for(|b|*b)=>true,
                    result=settings.wait_for(|v|wanted(&v.value)!=now)=>result.is_err(),
                }
            };
            tokio::pin!(changed);
            let ending = if on {
                tokio::select! {
                    biased;
                    end=&mut changed=>end,
                    _=self.listen(&mut listener, now.0)=>{
                        drop(listener.take());
                        self.disconnect();
                        self.failed.store(true,Ordering::Release);
                        self.control.notify_access();
                        changed.await
                    }
                }
            } else {
                changed.await
            };
            // Windows keeps the name and pending accept. Dropping the server
            // above ends every client before we revoke and restore grants.
            #[cfg(target_os = "macos")]
            drop(listener.take());
            self.disconnect();
            if ending {
                break;
            }
        }
    }
    async fn listen(
        self: &Arc<Self>,
        bound: &mut Option<Listener>,
        outside: bool,
    ) -> std::io::Result<()> {
        #[cfg(test)]
        let (id, path) = (
            Identity::parse(&format!("app.zephium.test-{}", self.profile.id))?,
            self.test_dir.join("control"),
        );
        #[cfg(not(test))]
        let id = Identity::parse(crate::launch::identifier())?;
        #[cfg(not(test))]
        let id = if self.temporary { id.temporary() } else { id };
        #[cfg(not(test))]
        let path = id.control_dir()?;
        // Nothing of a temporary window stays, not even who was connected.
        struct Gone(Option<std::path::PathBuf>);
        impl Drop for Gone {
            fn drop(&mut self) {
                if let Some(path) = self.0.take() {
                    let _ = std::fs::remove_dir_all(path);
                }
            }
        }
        let _gone = Gone((self.temporary && !cfg!(test)).then(|| path.clone()));
        #[cfg(all(windows, not(test)))]
        crate::ProfileDirectory::private(
            path.parent()
                .ok_or(std::io::ErrorKind::InvalidInput)?
                .to_owned(),
        )
        .map_err(std::io::Error::other)?;
        let files = ControlFiles::open(path, true)?;
        // With only our own sessions to serve, no program from outside is let back.
        if outside {
            self.restore(&files).await;
        }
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
        let listener = match bound {
            Some(listener) => listener,
            None => bound.insert(Listener::bind(id.clone()).await?),
        };
        server
            .run(
                listener,
                crate::launch::version()
                    .unwrap_or(env!("CARGO_PKG_VERSION"))
                    .into(),
                profiles,
                std::future::pending(),
                |files| {
                    let issuer = FileGrantIssuer::bundled(self.registry.clone(), files.clone())
                        .map_err(|_| std::io::ErrorKind::Other)?;
                    *self.files.lock().map_err(|_| std::io::ErrorKind::Other)? =
                        outside.then(|| files.clone());
                    *self.issuer.lock().map_err(|_| std::io::ErrorKind::Other)? =
                        Some(Arc::new(issuer.for_identity(id)));
                    self.control.notify_access();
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
        _pid: u32,
        client: &str,
        pair: &Pair,
        profile: Option<&IdentityProfile>,
    ) -> Result<PairApproval, Error> {
        if !self.enabled()
            || profile.is_some_and(|p| p.id != self.profile.id)
            || !reviewable(&pair.name)
        {
            return Err(Error::Declined);
        }
        let scope = self.visible.window_scope().ok_or(Error::Declined)?;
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
        // The name comes from the program. It may not talk to the person.
        let name = pair.name.replace(['“', '”', '"'], "");
        let detail = format!(
            "Look: see your notes, tasks and answers in {}, and which pages are open.\nWork: also search, open pages of its own, add answers, notes and tasks, ask your agent, see time by workspace and tidy up.\nIt asks you again before it reads a site as you, and before sending, paying or making other commitments. It stays connected until you remove it in Settings.",
            if space.name.is_empty() { "this space" } else { &space.name }
        );
        if !reviewable(&detail) || !reviewable(&name) {
            return Err(Error::Declined);
        }
        let (reply, rx) = oneshot::channel();
        self.events
            .try_send(Event::Outside(Permission {
                request: None,
                scope,
                run: ResourceId::generate(),
                detail,
                can_allow: true,
                who: Some(name),
                reply: Some(reply),
            }))
            .map_err(|_| Error::Busy)?;
        let choice = rx.await.map_err(|_| Error::Declined)?;
        if !choice.allow {
            let _ = choice.receipt.send(true);
            return Err(Error::Declined);
        }
        if !self.enabled() || !self.visible.active_scope(scope) {
            return Err(Error::Declined);
        }
        let change = choice.change;
        self.control
            .grant(Grant {
                client: client.into(),
                space: scope.space,
                change,
                pages: false,
                workflows: vec![],
                sites: vec![],
            })
            .await?;
        *self.pending.lock().map_err(|_| Error::Unavailable)? = Some((scope.space, choice.receipt));
        Ok(PairApproval {
            profile: self.profile.clone(),
            space: scope.space.to_string(),
            work: change,
        })
    }
    fn finished(&self, client: &str, registered: bool, replaced: Option<&str>) {
        let pending = self.pending.lock().ok().and_then(|mut p| p.take());
        let Some((space, receipt)) = pending else {
            return;
        };
        if registered {
            self.remember(client);
        } else {
            let _ = self.control.revoke(client, space);
        }
        if let Some(old) = replaced {
            for grant in self.control.grants().unwrap_or_default() {
                if grant.client == old {
                    let _ = self.control.revoke(old, grant.space);
                }
            }
            if let Some(files) = self.files() {
                let _ = files.forget(old);
            }
        }
        let _ = receipt.send(registered);
        self.control.notify_access();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tokio::io::BufReader;
    use zephium_control::{transport, wire};

    #[cfg(windows)]
    #[tokio::test]
    async fn ten_quick_switches_leave_only_workspace_sessions() {
        let (dir, _temp) = crate::ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (events, _rx) = async_channel::bounded(8);
        let (control, _requests) = profile.product().control();
        let (local, server) = Local::mount(&profile, control, Presentation::default(), events);
        tokio::time::timeout(std::time::Duration::from_secs(15), async {
            let mut changes = local.control.grant_changes();
            while local.issuer().is_none() {
                changes.changed().await.unwrap();
            }
            for _ in 0..10 {
                local.enable(true).await.unwrap();
                while !local.listening() {
                    assert!(!local.failed());
                    changes.changed().await.unwrap();
                }
                local.enable(false).await.unwrap();
                while local.files().is_some() || local.issuer().is_none() {
                    changes.changed().await.unwrap();
                }
            }
            assert!(!local.enabled() && !local.listening());
            assert!(local.session_tools() && local.issuer().is_some());
            let files = ControlFiles::open(local.test_dir.join("control"), false).unwrap();
            assert_eq!(files.discovery().unwrap().pid, std::process::id());
            profile.jobs.stopping.send_replace(true);
            server.await.unwrap();
        })
        .await
        .unwrap();
        drop(local);
        assert!(profile.close().await);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn another_holder_is_reported_as_failed() {
        let (dir, _temp) = crate::ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let id = Identity::parse(&format!("app.zephium.test-{}", profile.id())).unwrap();
        let _holder = Listener::bind(id).await.unwrap();
        let (events, _rx) = async_channel::bounded(8);
        let (control, _requests) = profile.product().control();
        let (local, server) = Local::mount(&profile, control, Presentation::default(), events);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut changes = local.control.grant_changes();
            local.enable(true).await.unwrap();
            while !local.failed() {
                changes.changed().await.unwrap();
            }
            assert!(!local.listening() && local.issuer().is_none());
            profile.jobs.stopping.send_replace(true);
            server.await.unwrap();
        })
        .await
        .unwrap();
        drop(local);
        assert!(profile.close().await);
    }

    #[tokio::test]
    async fn off_until_enabled_then_two_programs_that_are_known_again() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (window, writer) = crate::contract::Window::connect(&profile).await.unwrap();
        let canvas = window.current().canvas.clone();
        let pages = Presentation::default();
        pages.bind(canvas.bindings.clone());
        pages.active(true);

        let (events, rx) = async_channel::bounded(8);
        let (control, _requests) = profile.product().control();
        let (local, server) = Local::mount(&profile, control, pages.clone(), events);
        let exercise = async {
            let path = temp.path().join("control");
            let mut changes = local.control.grant_changes();
            assert!(!local.enabled() && !path.exists());
            local.enable(true).await.unwrap();
            while !local.listening() {
                assert!(!local.failed());
                changes.changed().await.unwrap();
            }
            let files = ControlFiles::open(path.clone(), false).unwrap();
            let discovery = files.discovery().unwrap();
            assert_eq!(discovery.profiles.len(), 1);
            assert!(local.listen(&mut None, true).await.is_err());
            let id = Identity::parse(&format!("app.zephium.test-{}", profile.id())).unwrap();
            let open = async |kind: &str, who: Value| {
                let discovery = files.discovery().unwrap();
                let stream = transport::connect(id.clone(), &discovery).await.unwrap();
                let (r, mut tx) = tokio::io::split(stream);
                let lines = wire::Lines::new(BufReader::new(r), wire::RESPONSE_BYTES);
                let mut hello = json!({"protocol":wire::PROTOCOL,
                    "client":{"name":kind,"version":"1","kind":kind}});
                for (key, value) in who.as_object().unwrap() {
                    hello[key] = value.clone();
                }
                let hello = json!({"jsonrpc":"2.0","id":1,"method":"hello","params":hello});
                wire::send(&mut tx, &hello, wire::REQUEST_BYTES)
                    .await
                    .unwrap();
                (tx, lines)
            };
            let look = json!({"jsonrpc":"2.0","id":2,"method":"call",
                "params":{"action":"look","params":{}}});
            let mut open_now = vec![];
            for kind in ["cli", "mcp"] {
                let who = json!({"pair":{"name":format!("A “{kind}”")}});
                let (mut tx, mut lines) = open(kind, who).await;
                let Event::Outside(mut prompt) = rx.recv().await.unwrap() else {
                    panic!()
                };
                // The name cannot close its own quotation.
                assert_eq!(prompt.who.as_deref(), Some(format!("A {kind}").as_str()));
                assert!(prompt.choose(true, kind == "cli").unwrap().await.unwrap());
                let hello = lines.next::<Value>().await.unwrap().unwrap();
                assert_eq!(hello["result"]["work"], json!(kind == "cli"));
                wire::send(&mut tx, &look, wire::REQUEST_BYTES)
                    .await
                    .unwrap();
                assert!(lines.next::<Value>().await.unwrap().unwrap()["result"].is_object());
                open_now.push((tx, lines));
            }
            let grants = local.grants();
            assert_eq!(grants.len(), 2);
            local
                .cut(grants.iter().find(|g| g.change).unwrap())
                .await
                .unwrap();
            let lost = open_now[0].1.next::<Value>().await.unwrap().unwrap();
            assert!(
                lost["method"] == "access" && lost["params"].is_null() || lost["error"].is_object()
            );
            local.let_work(&local.grants()[0], true).await.unwrap();
            local.enable(false).await.unwrap();
            while !local.grants().is_empty() || local.listening() {
                changes.changed().await.unwrap();
            }
            // The work permission update may already be in flight, but the
            // old client must see the connection end without sending a call.
            loop {
                match open_now[1].1.next::<Value>().await {
                    Ok(Some(message)) => assert_eq!(message["method"], "access"),
                    Ok(None) | Err(Error::Unavailable) => break,
                    Err(error) => panic!("unexpected reply on disconnect: {error:?}"),
                }
            }
            // It still listens for sessions started here, and for nobody else:
            // one known from before is not let back, nor is a new one asked in.
            while local.issuer().is_none() || files.discovery().is_err() {
                changes.changed().await.unwrap();
            }
            let key = ControlFiles::key(ClientKind::Mcp, "A “mcp”", &local.profile.id);
            let token = files.paired_token(&key).unwrap().unwrap();
            for who in [json!({"token":token}), json!({"pair":{"name":"Another"}})] {
                let (_tx, mut lines) = open("mcp", who).await;
                let hello = lines.next::<Value>().await.unwrap().unwrap();
                assert!(hello["error"].is_object());
            }
            assert!(rx.is_empty() && local.grants().is_empty());
            // Switched on again it knows the one that was not removed, and
            // what that one may do.
            local.enable(true).await.unwrap();
            while !local.listening() {
                changes.changed().await.unwrap();
            }
            let [known] = local.grants().try_into().ok().unwrap();
            assert!(known.change && !known.pages);
            let token = files.paired_token(&key).unwrap().unwrap();
            let (_tx, mut lines) = open("mcp", json!({"token":token})).await;
            let hello = lines.next::<Value>().await.unwrap().unwrap();
            assert_eq!(hello["result"]["work"], json!(true));
            assert!(rx.is_empty());
            profile.jobs.stopping.send_replace(true);
            server.await.unwrap();
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), exercise)
            .await
            .unwrap();
        assert!(writer.finish().await);
        drop(window);
        drop(local);
        assert!(profile.close().await);
    }
}
