use crate::{
    auth::Token,
    files::{ControlFiles, GrantFile},
    grants::*,
    ports::{Access, Caller, ClientKind, ClientRegistry},
    wire::Error,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
pub struct FileGrantIssuer {
    registry: Arc<dyn ClientRegistry>,
    files: ControlFiles,
    program: PathBuf,
    live: Mutex<HashMap<GrantId, Access>>,
    closed: std::sync::atomic::AtomicBool,
}
impl FileGrantIssuer {
    pub fn close(&self) {
        let mut live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        for (id, _) in live.drain() {
            let _ = self.registry.revoke(&id.0);
            let _ = self.files.delete_grant(&id.0);
        }
    }
    pub fn bundled(
        registry: Arc<dyn ClientRegistry>,
        files: ControlFiles,
    ) -> Result<Self, GrantRefusal> {
        files
            .clear_session_grants()
            .map_err(|_| GrantRefusal::Store)?;
        let mut program = std::env::current_exe().map_err(|_| GrantRefusal::CliMissing)?;
        program.set_file_name(format!("zephium-cli{}", std::env::consts::EXE_SUFFIX));
        Ok(Self::new(registry, files, program))
    }
    pub fn new(
        registry: Arc<dyn ClientRegistry>,
        files: ControlFiles,
        bundled_cli: PathBuf,
    ) -> Self {
        Self {
            registry,
            files,
            program: bundled_cli,
            live: Default::default(),
            closed: Default::default(),
        }
    }
}
fn permitted(task: Option<&str>, scopes: &ScopeSet) -> bool {
    let ceiling = ScopeSet::agent_session(task).with_browser_access(true);
    scopes
        .iter()
        .all(|(s, t)| ceiling.iter().any(|g| g == (s, t)))
}
impl GrantIssuer for FileGrantIssuer {
    fn issue(&self, r: SessionGrantRequest) -> Result<ScopedMcpEndpoint, GrantRefusal> {
        if !self.program.is_absolute() || !self.program.is_file() {
            return Err(GrantRefusal::CliMissing);
        }
        if r.label.chars().count() > 80
            || !permitted(r.task.as_deref(), &r.scopes)
            || [&r.profile, &r.space, &r.session]
                .into_iter()
                .any(|s| s.is_empty() || s.len() > 128)
            || r.task
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 128)
        {
            return Err(GrantRefusal::Store);
        }
        let mut live = self.live.lock().unwrap();
        if self.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(GrantRefusal::Disabled);
        }
        live.retain(|id, access| {
            access.borrow().is_some() && access.has_changed().is_ok()
                || self.files.delete_grant(&id.0).is_err()
        });
        if live.len() >= 64 {
            return Err(GrantRefusal::Capacity);
        }
        let profile = self
            .registry
            .regular_profile(&r.profile)
            .map_err(|_| GrantRefusal::Store)?;
        let id = GrantId(ulid::Ulid::new().to_string());
        let token = Token::generate().map_err(|_| GrantRefusal::Store)?;
        let digest = token.digest();
        let path = self
            .files
            .write_grant(&GrantFile {
                client: id.0.clone(),
                token,
            })
            .map_err(|_| GrantRefusal::Store)?;
        let path = path
            .to_str()
            .ok_or_else(|| {
                let _ = self.files.delete_grant(&id.0);
                GrantRefusal::Store
            })?
            .to_owned();
        let caller = Caller {
            client: id.0.clone(),
            kind: ClientKind::Session,
            label: r.label,
            profile,
            task: r.task.clone(),
            session: Some(r.session),
            space: Some(r.space),
            scopes: r.scopes,
            permission_tool: r.permission_tool,
        };
        let access = self.registry.register(caller, digest).map_err(|e| {
            let _ = self.files.delete_grant(&id.0);
            if e == Error::Busy {
                GrantRefusal::Capacity
            } else {
                GrantRefusal::Store
            }
        })?;
        live.insert(id.clone(), access);
        Ok(ScopedMcpEndpoint {
            grant: id,
            program: self.program.clone(),
            args: vec!["mcp".into(), "--grant".into(), path.clone()],
            env: vec![("ZEPHIUM_GRANT".into(), path)],
        })
    }
    fn update(&self, id: &GrantId, scopes: ScopeSet) -> Result<(), GrantRefusal> {
        let live = self.live.lock().unwrap();
        let access = live.get(id).ok_or(GrantRefusal::Store)?;
        if !access
            .borrow()
            .as_ref()
            .is_some_and(|c| permitted(c.task.as_deref(), &scopes))
        {
            return Err(GrantRefusal::Store);
        }
        self.registry
            .update_scopes(&id.0, scopes)
            .map_err(|_| GrantRefusal::Store)
    }
    fn revoke(&self, id: &GrantId) {
        let mut live = self.live.lock().unwrap();
        if live.contains_key(id) {
            let row = self.registry.revoke(&id.0);
            let file = self.files.delete_grant(&id.0);
            if row.is_ok() && file.is_ok() {
                live.remove(id);
            }
        }
    }
}
impl Drop for FileGrantIssuer {
    fn drop(&mut self) {
        self.close();
    }
}
