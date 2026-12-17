use super::*;
use std::path::Path;
use zephium_core::{
    areas::{AreaDisposal, AreaField, AreaSettings},
    ids::SpaceId,
    ports::store::{SystemStoreCall as Call, SystemStoreReply as Reply},
};

impl ProfileSystem<'_> {
    pub fn adopt(&self, areas: Vec<SpaceId>) -> Result<(), ResourceError> {
        let first = *areas.first().ok_or(ResourceError::Invalid)?;
        self.applied(Call::Adopt { first, areas })
    }

    pub fn dispose(&self, area: SpaceId, disposal: AreaDisposal) -> Result<(), ResourceError> {
        if self.try_dispose(area, disposal)?.is_empty() {
            Ok(())
        } else {
            Err(ResourceError::Conflict)
        }
    }

    pub(crate) fn try_dispose(
        &self,
        area: SpaceId,
        disposal: AreaDisposal,
    ) -> Result<Vec<(SpaceId, String)>, ResourceError> {
        match self.system(Call::DisposeArea { area, disposal })? {
            Reply::Applied => {
                super::coordinator::wake();
                Ok(vec![])
            }
            Reply::AreaSessions(sessions) => Ok(sessions),
            _ => Err(ResourceError::Unavailable),
        }
    }

    fn applied(&self, call: Call) -> Result<(), ResourceError> {
        match self.system(call)? {
            Reply::Applied => {
                super::coordinator::wake();
                Ok(())
            }
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn area(&self, space: SpaceId) -> Result<AreaSettings, ResourceError> {
        match self.system(Call::GetArea { space })? {
            Reply::Area(settings) => Ok(settings),
            _ => Err(ResourceError::Unavailable),
        }
    }

    pub fn update_area(
        &self,
        space: SpaceId,
        expected_revision: u64,
        mut set: Vec<AreaField>,
    ) -> Result<AreaSettings, ResourceError> {
        if !AreaField::valid_set(&set) {
            return Err(ResourceError::Invalid);
        }
        for field in &mut set {
            if let AreaField::Connections(c) = field {
                for f in &mut c.folders {
                    let path = crate::agent_sessions::admission::folder(Path::new(&f.path))
                        .map_err(|_| ResourceError::Invalid)?;
                    f.path = path
                        .into_os_string()
                        .into_string()
                        .map_err(|_| ResourceError::Invalid)?;
                }
            }
        }
        match self.system(Call::UpdateArea {
            space,
            expected_revision,
            set,
        })? {
            Reply::Area(settings) => {
                super::coordinator::wake();
                Ok(settings)
            }
            _ => Err(ResourceError::Unavailable),
        }
    }
}

impl ProfileSystem<'_> {
    pub fn allows_control(
        &self,
        caller: &zephium_control::ports::Caller,
        action: &zephium_control::catalog::Action,
        target: &zephium_control::ports::Target,
    ) -> bool {
        use zephium_control::{catalog::Action, ports::ClientKind};
        use zephium_core::{areas::Allowance, ids::ResourceId, resources::ResourceContent};
        if caller.kind != ClientKind::Session
            || caller.profile.id != self.profile.to_string()
            || caller.session.is_none()
        {
            return false;
        }
        let Some(task) = caller.task.as_deref().and_then(ResourceId::parse) else {
            return false;
        };
        let Some(space) = caller.space.as_deref().and_then(SpaceId::parse) else {
            return false;
        };
        if !caller
            .scopes
            .allows(zephium_control::Scope::Act, Some(&task.to_string()))
            || target.space.as_deref() != caller.space.as_deref()
        {
            return false;
        }
        let allowance = match action {
            Action::TabsNavigate(_) => Allowance::OpenPages,
            Action::TabsOpen(p) if !p.background => Allowance::OpenPages,
            Action::TabsClose(_) => Allowance::ClosePages,
            Action::AgentsStart(_) if target.task.as_deref() == caller.task.as_deref() => {
                Allowance::StartHelperAgents
            }
            _ => return false,
        };
        if action
            .authorize(caller, target.task.as_deref(), target.session.as_deref())
            .is_err()
        {
            return false;
        }
        let Ok(record) = self.record(&task.to_string()) else {
            return false;
        };
        !record.trashed
            && matches!(record.draft.content,ResourceContent::Task{area:Some(a),..} if a==space)
            && self
                .area(space)
                .is_ok_and(|a| a.rules.allow.contains(&allowance))
    }

    pub fn area_counts(
        &self,
        area: SpaceId,
    ) -> Result<zephium_ipc::system::AreaCountsV1, ResourceError> {
        self.scoped_counts(area, None).map(|(counts, _)| counts)
    }

    pub(crate) fn scoped_counts(
        &self,
        area: SpaceId,
        task: Option<&str>,
    ) -> Result<(zephium_ipc::system::AreaCountsV1, u32), ResourceError> {
        use zephium_core::resources::*;
        let mut counts = zephium_ipc::system::AreaCountsV1::default();
        let mut running = 0;
        if !self.tasks_enabled() {
            return Ok((counts, running));
        }
        let day = today();
        let mut count = |row: &TaskRow| {
            counts.open += u32::from(!row.status.closed());
            counts.needs_you += u32::from(row.status == TaskState::NeedsYou);
            counts.today += u32::from(
                !row.status.closed() && row.day_due() == Some(day) && row.owner != TaskOwner::Agent,
            );
            running += u32::from(row.status == TaskState::Running);
        };
        if let Some(id) = task {
            match self.detail(id) {
                Ok(d) if d.row.area == Some(area) => count(&d.row),
                Ok(_) | Err(ResourceError::NotFound) => (),
                Err(e) => return Err(e),
            }
            return Ok((counts, running));
        }
        let mut after = None;
        loop {
            let ResourceResponse::TaskPage(page) = self.resource(ResourceCall::ListTasks {
                query: TaskQuery {
                    view: TaskView::Search,
                    today: day,
                    area: Some(area),
                    project: None,
                    search: String::new(),
                    limit: 100,
                    after,
                },
            })?
            else {
                return Err(ResourceError::Unavailable);
            };
            for row in page.sections.iter().flat_map(|s| &s.rows) {
                count(row);
            }
            if page.next.is_none() {
                return Ok((counts, running));
            }
            after = page.next;
        }
    }
    pub fn area_call(
        &self,
        call: zephium_ipc::system::AreaCallV1,
        spaces: &[zephium_ipc::SpaceView],
        pick: impl FnOnce(
            SpaceId,
        ) -> Result<
            zephium_core::areas::FolderConnection,
            zephium_ipc::system::AreaErrorV1,
        >,
    ) -> zephium_ipc::system::AreaReplyV1 {
        use zephium_ipc::system::{AreaCallV1 as C, AreaErrorV1 as E, AreaReplyV1 as R, AreaV1};
        fn error(e: ResourceError) -> E {
            match e {
                ResourceError::Invalid => E::Invalid,
                ResourceError::Conflict => E::Conflict,
                ResourceError::Capacity => E::Capacity,
                ResourceError::Private => E::Private,
                ResourceError::NotFound => E::NotFound,
                _ => E::Unavailable,
            }
        }
        let view = |settings: AreaSettings| {
            let space = spaces
                .iter()
                .find(|s| s.id == settings.space.to_string())
                .ok_or(E::NotFound)?
                .clone();
            Ok(AreaV1 {
                counts: self.area_counts(settings.space).map_err(error)?,
                settings,
                space,
            })
        };
        let result = (|| {
            if !call.validate() {
                return Err(E::Invalid);
            }
            match call {
                C::List => {
                    let Reply::Areas(settings) = self.system(Call::ListAreas).map_err(error)?
                    else {
                        return Err(E::Unavailable);
                    };
                    let items = spaces
                        .iter()
                        .map(|space| {
                            settings
                                .iter()
                                .find(|a| a.space.to_string() == space.id)
                                .cloned()
                                .ok_or(E::NotFound)
                                .and_then(view)
                        })
                        .collect::<Result<_, _>>()?;
                    Ok(R::Areas { items })
                }
                C::Get { space } => Ok(R::Area {
                    area: view(self.area(space).map_err(error)?)?,
                }),
                C::Update {
                    space,
                    expected_revision,
                    set,
                } => {
                    if !spaces.iter().any(|s| s.id == space.to_string()) {
                        return Err(E::NotFound);
                    }
                    Ok(R::Applied {
                        area: view(
                            self.update_area(
                                space,
                                expected_revision.parse().map_err(|_| E::Invalid)?,
                                set,
                            )
                            .map_err(error)?,
                        )?,
                    })
                }
                C::DeskCount { space } | C::Projects { space, .. } => {
                    if !spaces.iter().any(|s| s.id == space.to_string()) {
                        return Err(E::NotFound);
                    }
                    let query = match call {
                        C::Projects { after, limit, .. } => {
                            if !self.tasks_enabled() {
                                return Ok(R::Projects {
                                    items: vec![],
                                    next: None,
                                });
                            }
                            Call::AreaProjects {
                                space,
                                after,
                                limit,
                            }
                        }
                        _ => Call::DeskCount { space },
                    };
                    match self.system(query).map_err(error)? {
                        Reply::DeskCount(count) => Ok(R::DeskCount { count }),
                        Reply::AreaProjects { items, next } => Ok(R::Projects { items, next }),
                        _ => Err(E::Unavailable),
                    }
                }
                C::PickFolder { space } => {
                    self.area(space).map_err(error)?;
                    if !spaces.iter().any(|s| s.id == space.to_string()) {
                        return Err(E::NotFound);
                    }
                    Ok(R::Folder {
                        folder: pick(space)?,
                    })
                }
            }
        })();
        result.unwrap_or_else(|error| R::Error { error })
    }
}
