use crate::{
    auth::Token,
    files::{ControlFiles, GrantFile},
    grants::*,
    ports::{Access, Caller, ClientKind},
    registry::Registry,
    wire::Error,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
pub struct FileGrantIssuer {
    registry: Arc<Registry>,
    files: ControlFiles,
    program: PathBuf,
    identity: Option<crate::transport::Identity>,
    live: Mutex<HashMap<GrantId, Access>>,
    closed: std::sync::atomic::AtomicBool,
}
impl FileGrantIssuer {
    /// Match the listener even for a temporary profile or a different build.
    pub fn for_identity(mut self, identity: crate::transport::Identity) -> Self {
        self.identity = Some(identity);
        self
    }
    pub fn close(&self) {
        let mut live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        for (id, _) in live.drain() {
            self.registry.revoke(&id.0);
            let _ = self.files.delete_grant(&id.0);
        }
    }
    pub fn bundled(registry: Arc<Registry>, files: ControlFiles) -> Result<Self, GrantRefusal> {
        files
            .clear_session_grants()
            .map_err(|_| GrantRefusal::Store)?;
        let mut program = std::env::current_exe().map_err(|_| GrantRefusal::CliMissing)?;
        program.set_file_name(format!("zephium-cli{}", std::env::consts::EXE_SUFFIX));
        Ok(Self::new(registry, files, program))
    }
    pub fn new(registry: Arc<Registry>, files: ControlFiles, bundled_cli: PathBuf) -> Self {
        Self {
            registry,
            files,
            program: bundled_cli,
            identity: None,
            live: Default::default(),
            closed: Default::default(),
        }
    }
}
impl GrantIssuer for FileGrantIssuer {
    fn issue(&self, r: SessionGrantRequest) -> Result<ScopedMcpEndpoint, GrantRefusal> {
        if !self.program.is_absolute() || !self.program.is_file() {
            return Err(GrantRefusal::CliMissing);
        }
        if r.label.chars().count() > 80
            || [&r.profile, &r.space, &r.session]
                .into_iter()
                .any(|s| s.is_empty() || s.len() > 128)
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
            .profile(&r.profile)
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
            session: Some(r.session),
            space: Some(r.space),
            work: r.work,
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
        let mut env = vec![("ZEPHIUM_GRANT".into(), path.clone())];
        if let Some(identity) = &self.identity {
            env.push((
                "ZEPHIUM_CONTROL_CHANNEL".into(),
                identity.identifier().to_owned(),
            ));
        }
        Ok(ScopedMcpEndpoint {
            work: r.work,
            grant: id,
            program: self.program.clone(),
            args: vec!["mcp".into(), "--grant".into(), path.clone()],
            env,
        })
    }
    fn revoke(&self, id: &GrantId) {
        let mut live = self.live.lock().unwrap();
        if live.contains_key(id) {
            self.registry.revoke(&id.0);
            if self.files.delete_grant(&id.0).is_ok() {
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
