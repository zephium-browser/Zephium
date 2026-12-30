use super::*;
use zephium_core::spaces::MAX_PROFILE_SPACES;

pub(super) fn metadata(scope: Scope, intent: &Intent) -> Option<String> {
    match intent {
        Intent::RenameWorkspace(_) => Some(format!("name:{}", scope.workspace?)),
        Intent::RenameGroup(id, _) => Some(format!("group:{}:{id}", scope.workspace?)),
        _ => None,
    }
}

pub(super) fn record(
    db: &Connection,
    next: Revision,
    metadata: Option<String>,
    changes: &[Change],
) -> Result<()> {
    let mut save = db.prepare_cached("INSERT OR REPLACE INTO edit_revisions VALUES(?1,?2)")?;
    for key in metadata
        .into_iter()
        .chain(changes.iter().filter_map(|change| {
            Some(match change {
                Change::Space(id) => format!("space:{id}"),
                Change::App(id) => format!("app:{id}"),
                Change::Task(id) => format!("task:{id}"),
                Change::Workflow(id) => format!("workflow:{id}"),
                Change::Knowledge(id) | Change::Learned(id) => format!("knowledge:{id}"),
                _ => return None,
            })
        }))
    {
        save.execute(params![key, next])?;
    }
    Ok(())
}

pub(super) fn conflicts(
    db: &Connection,
    scope: Scope,
    base: Revision,
    intent: &Intent,
) -> Result<bool> {
    use Intent::*;
    if matches!(intent, Camera(_)) {
        return Ok(false);
    }
    let changed = |key: String| {
        db.prepare_cached("SELECT 1 FROM edit_revisions WHERE key=?1 AND changed>?2")?
            .exists(params![key, base])
    };
    let space = scope.space;
    if changed("base".into())?
        || (matches!(
            intent,
            SaveSpace(_) | RemoveSpace | UndoRemoveSpace | Today | CreateWorkspace(_)
        ) && changed(format!("space:{space}"))?)
    {
        return Ok(true);
    }
    if let Some(w) = scope.workspace
        && changed(format!("workspace:{w}"))?
    {
        return Ok(true);
    }
    if let Some(key) = metadata(scope, intent)
        && changed(key)?
    {
        return Ok(true);
    }
    let w = scope.workspace.map(|w| w.to_string());
    let card = |id: CardId| {
        db.prepare_cached("SELECT 1 FROM placements WHERE workspace=?1 AND card=?2 AND changed>?3")?
            .exists(params![w, id.to_string(), base])
    };
    let group = |id: GroupId| {
        db.prepare_cached(
            "SELECT 1 FROM placements WHERE workspace=?1 AND grouping=?2 AND changed>?3",
        )?
        .exists(params![w, id.to_string(), base])
    };
    match intent {
        RemoveSpace => db
            .prepare_cached("SELECT 1 FROM workspaces WHERE space_id=?1 AND changed>?2")?
            .exists(params![space.to_string(), base]),
        RemoveWorkspace | UndoRemoveWorkspace => db
            .prepare_cached("SELECT 1 FROM workspaces WHERE id=?1 AND changed>?2")?
            .exists(params![w, base]),
        Place { card: id, .. }
        | SetOpen(id, _)
        | PageChanged { card: id, .. }
        | SearchFinished { card: id, .. }
        | Remove(id)
        | UndoRemove(id) => card(*id),
        Open { origin, .. } => match origin {
            Origin::App(id) => changed(format!("app:{id}")),
            _ => origin.parent().map_or(Ok(false), card),
        },
        Connect { from, to, .. } => Ok(card(*from)? || card(*to)?),
        Move { cards, .. }
        | Split { cards, .. }
        | StartRun { cards, .. }
        | StartTalk { cards, .. } => {
            limit(cards.len() <= MAX_SELECTION)?;
            for id in cards {
                if card(*id)? {
                    return Ok(true);
                }
            }
            match intent {
                Move {
                    to: Destination::Existing(id),
                    ..
                } => changed(format!("workspace:{id}")),
                Move {
                    to: Destination::New { space, .. },
                    ..
                } => changed(format!("space:{space}")),
                StartRun {
                    owner: Owner::Workflow(id),
                    ..
                } => changed(format!("workflow:{id}")),
                _ => Ok(false),
            }
        }
        Merge { from, into } => {
            let Some(w) = &w else { return Ok(false) };
            Ok(group(*from)?
                || group(*into)?
                || changed(format!("group:{w}:{from}"))?
                || changed(format!("group:{w}:{into}"))?)
        }
        SaveApp(a) => changed(format!("app:{}", a.id)),
        RemoveApp(id) => changed(format!("app:{id}")),
        SaveWorkflow(a) => changed(format!("workflow:{}", a.id)),
        SaveTask(t) => changed(format!("task:{}", t.id)),
        Complete(id)
        | Observe { task: id, .. }
        | Reviewed(id)
        | PlaceTalk(id)
        | SetRun { run: id, .. } => changed(format!("task:{id}")),
        Correct(id, _) | Forget(id) => changed(format!("knowledge:{id}")),
        UndoOpen(revision) => db
            .prepare_cached(
                "SELECT 1 FROM opened_cards o JOIN placements p USING(workspace,card)
            WHERE o.workspace=?1 AND o.revision=?2 AND p.changed>?3",
            )?
            .exists(params![w, revision, base]),
        SaveSpace(_)
        | UndoRemoveSpace
        | Today
        | Enter
        | CreateWorkspace(_)
        | RenameWorkspace(_)
        | RenameGroup(..)
        | Camera(_)
        | ImportMedia { .. }
        | CreateObject(_)
        | Learn { .. } => Ok(false),
    }
}

impl Edit<'_> {
    pub(super) fn removal(&mut self, intent: Intent) -> Result<()> {
        let db = self.db;
        let space = self.scope.space.to_string();
        let all = matches!(intent, Intent::RemoveSpace | Intent::UndoRemoveSpace);
        let undo = matches!(
            intent,
            Intent::UndoRemoveWorkspace | Intent::UndoRemoveSpace
        );
        let mark: i64 = db.query_row("SELECT removed FROM spaces WHERE id=?1", [&space], |r| {
            r.get(0)
        })?;
        found((mark != 0) == (all && undo))?;
        if all && let Some(id) = self.scope.workspace {
            found(
                db.prepare_cached(
                    "SELECT 1 FROM workspaces WHERE space_id=?1 AND id=?2 AND removed=?3",
                )?
                .exists(params![space, id.to_string(), mark])?,
            )?;
        }
        let target = if all {
            let count: usize =
                db.query_row("SELECT count(*) FROM spaces WHERE removed=0", [], |r| {
                    r.get(0)
                })?;
            if undo {
                limit(count < MAX_PROFILE_SPACES)?;
            } else {
                require(count > 1)?;
            }
            db.execute(
                "UPDATE spaces SET removed=?2 WHERE id=?1",
                params![space, if undo { 0 } else { self.next }],
            )?;
            self.changes.push(Change::Space(self.scope.space));
            None
        } else {
            Some(self.current()?.to_string())
        };
        // A space restores only the workspaces removed by that same operation.
        // If a replacement Today exists, the restored day remains searchable as history.
        let mut update=db.prepare_cached("UPDATE workspaces AS w SET removed=?1,changed=?2,
            archived=archived OR (?1=0 AND EXISTS(SELECT 1 FROM live_workspaces a WHERE a.day=w.day AND a.space_id=w.space_id AND a.archived=0))
            WHERE space_id=?3 AND ((?4 IS NULL AND removed=?5) OR (?4=id AND (removed<>0)=?6))
            RETURNING id")?;
        for id in update.query_map(
            params![
                if undo { 0 } else { self.next },
                self.next,
                space,
                target,
                mark,
                undo
            ],
            |r| parse(r.get(0)?),
        )? {
            self.changes.push(Change::Workspace(id?));
        }
        found(!self.changes.is_empty())
    }
}
