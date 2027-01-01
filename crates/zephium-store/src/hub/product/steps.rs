//! How a canvas changed, in small steps: what was there before, what is there
//! since, when, and by whom. The database writes them, see `steps.sql`, so no
//! edit can forget to. Taking one back is a step as well, and puts a thing
//! back only where it still is as that step left it.
//!
//! Not among them are the words of notes, what is open, where the view stands
//! and how large the app measured something.

use super::*;
use rusqlite::types::Value;
use std::collections::{BTreeMap, BTreeSet};

fn who(by: Author) -> String {
    match by {
        Author::Person => "person".into(),
        Author::Chat => "chat".into(),
        Author::App => "app".into(),
        Author::Run(id) => format!("run:{id}"),
    }
}

/// What an edit changed elsewhere than on a canvas.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum Also {
    AppOrder(ResourceId, usize),
    RemovedApp {
        app: App,
        title: String,
        url: String,
        scroll: i64,
        zoom: f64,
        open: bool,
        muted: bool,
    },
    WorkspaceOrder(WorkspaceId, usize),
    MadeApp(ResourceId, CardId),
    /// A workspace made of what was in others. Without that it isn't there.
    Gathered(WorkspaceId),
}

impl Also {
    fn gathered(also: &Option<Self>) -> Option<WorkspaceId> {
        match also {
            Some(Self::Gathered(made)) => Some(*made),
            _ => None,
        }
    }
}

/// What `removed` is for a workspace whose making was taken back.
const NEVER_MADE: i64 = -1;

const PERSON: &str = "who IN ('person','chat')";

/// What `removed` is for a card that is there, see `steps.sql`.
const IS_THERE: Value = Value::Integer(0);
/// And for one that was closed, and can be found among those.
const CLOSED: Value = Value::Integer(1);
const MOVED: Value = Value::Integer(2);
const AN_APP: Value = Value::Integer(3);
const NOT_YET: Value = Value::Integer(4);

/// One thing that changed: in which workspace, what of it, and from what to
/// what.
struct Put {
    workspace: WorkspaceId,
    thing: String,
    field: String,
    from: Value,
    to: Value,
}

impl CanvasEdit {
    /// Whether what it does to a canvas is a step. What the app measures or
    /// reads by itself is none, and neither are words.
    fn is_step(&self) -> bool {
        !matches!(
            self,
            Self::TypedNote(..)
                | Self::FileNote(_, _, false)
                | Self::Note { note: Some(_), .. }
                | Self::Grow(..)
                | Self::SidebarScroll(_)
                | Self::FinishSearch { .. }
                | Self::RemovePrivate(_)
                | Self::Undo
                | Self::Redo
                | Self::AsItWas(..)
                | Self::Used(_)
                | Self::Intent(
                    Intent::PageChanged { .. }
                        | Intent::SearchFinished { .. }
                        | Intent::Camera(_)
                        | Intent::Enter
                        | Intent::SetOpen(..)
                )
        )
    }
}

impl Edit<'_> {
    /// Whatever changes on a canvas from here on belongs to one step.
    fn begin_step(&self, by: Author, kind: &str, titles: bool) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT OR REPLACE INTO step_now(one,workspace,revision,at,who,kind,titles)
             VALUES(1,?1,?2,?3,?4,?5,?6)",
            )?
            .execute(params![
                self.scope.workspace.map(|w| w.to_string()),
                self.next,
                self.now,
                who(by),
                kind,
                titles
            ])?;
        Ok(())
    }

    fn end_step(&self) -> Result<()> {
        self.db.execute("DELETE FROM step_now", [])?;
        // Whoever did something in a row was at it.
        self.db
            .prepare_cached(
                "INSERT INTO rows_used SELECT s.workspace,p.grouping,max(s.at) FROM steps s
                JOIN step_changes c ON c.step=s.id
                JOIN placements p ON p.workspace=s.workspace AND p.card=c.thing
                WHERE s.revision=?1 AND s.who<>'app' GROUP BY s.workspace,p.grouping
                ON CONFLICT DO UPDATE SET at=max(at,excluded.at)",
            )?
            .execute([self.next])?;
        Ok(())
    }

    /// Somebody looks at this card. An hour more or less says nothing.
    pub(super) fn looks_at(&self, w: WorkspaceId, card: CardId) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO rows_used SELECT workspace,grouping,?3 FROM placements
                WHERE workspace=?1 AND card=?2
                ON CONFLICT DO UPDATE SET at=excluded.at WHERE excluded.at>at+3600000",
            )?
            .execute(params![w.to_string(), card.to_string(), self.now])?;
        Ok(())
    }

    /// Does one edit, and keeps what it changed as a step.
    pub(super) fn stepwise(&mut self, edit: CanvasEdit) -> Result<()> {
        if !edit.is_step() {
            return self.window(edit);
        }
        let titles = matches!(edit, CanvasEdit::RenameRow(..));
        let kind = match edit {
            CanvasEdit::BringBack(_) | CanvasEdit::Reopen(..) => "undid",
            _ => "did",
        };
        let by = self.author(&edit)?;
        self.begin_step(by, kind, titles)?;
        self.window(edit)?;
        self.end_step()
    }

    /// Who does it. A card that came from a run is the run's doing, whoever
    /// hands it in.
    fn author(&self, edit: &CanvasEdit) -> Result<Author> {
        let from = match edit {
            // Nobody did these. The app names a workspace by what came first,
            // begins a day, and puts the work itself where it was asked for.
            CanvasEdit::SuggestName(_)
            | CanvasEdit::Intent(
                Intent::Today
                | Intent::StartRun { .. }
                | Intent::StartTalk { .. }
                | Intent::PlaceTalk(_),
            ) => return Ok(Author::App),
            CanvasEdit::NoteBy(card, _) => *card,
            CanvasEdit::Intent(Intent::Open {
                origin: Origin::Agent(card),
                ..
            }) => *card,
            _ => return Ok(self.by),
        };
        let run: Option<String> = self
            .db
            .prepare_cached("SELECT kind ->> '$.AgentSession' FROM cards WHERE id=?1")?
            .query_row([from.to_string()], |r| r.get(0))
            .optional()?
            .flatten();
        Ok(run
            .and_then(|id| ResourceId::parse(&id))
            .map_or(self.by, Author::Run))
    }

    /// Keeps what this edit changed elsewhere than on a canvas, and that `w`
    /// is where it is taken back.
    pub(super) fn remember(&self, w: WorkspaceId, also: Option<&Also>) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO steps(workspace,revision,at,who,kind,also)
             SELECT ?1,revision,at,who,kind,?2 FROM step_now WHERE true
             ON CONFLICT(workspace,revision) DO UPDATE SET also=coalesce(excluded.also,also)",
            )?
            .execute(params![w.to_string(), also.map(json).transpose()?])?;
        Ok(())
    }

    /// Takes back the last thing the person did here, by hand or through the
    /// chat. What somebody else changed since stays, and a step of which
    /// nothing stands any more is passed over.
    pub(super) fn undo(&mut self, w: WorkspaceId) -> Result<()> {
        loop {
            let last: Option<(Revision, Option<String>)> = self
                .db
                .prepare_cached(&format!(
                    "SELECT revision,also FROM steps
                     WHERE workspace=?1 AND {PERSON} AND kind='did' AND undone=0
                     ORDER BY revision DESC LIMIT 1"
                ))?
                .query_row([w.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((revision, also)) = last else {
                return Ok(());
            };
            self.begin_step(Author::Person, "undid", true)?;
            let also = also.map(|also| decode(&also)).transpose()?;
            let made = Also::gathered(&also);
            let elsewhere = match also.filter(|_| made.is_none()) {
                Some(also) => self.undo_also(w, also)?,
                None => false,
            };
            let played = self.play(revision, true)?;
            if let Some(made) = made {
                self.unmake(made, true)?;
            }
            self.end_step()?;
            self.mark(revision, self.next)?;
            if played || elsewhere {
                return Ok(());
            }
        }
    }

    /// Does again what was taken back last, unless the person did something
    /// else since.
    pub(super) fn redo(&mut self, w: WorkspaceId) -> Result<()> {
        loop {
            let last: Option<(Revision, Option<String>)> = self
                .db
                .prepare_cached(&format!(
                    "SELECT revision,also FROM steps
                     WHERE workspace=?1 AND {PERSON} AND kind='did'
                     AND undone>coalesce((SELECT max(revision) FROM steps
                        WHERE workspace=?1 AND {PERSON} AND kind='did'),0)
                     ORDER BY undone DESC LIMIT 1"
                ))?
                .query_row([w.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            // An app or the order of the workspaces doesn't come again, and
            // nothing before it does without it.
            let Some((revision, also)) = last else {
                return Ok(());
            };
            let also = also.map(|also| decode(&also)).transpose()?;
            let made = Also::gathered(&also);
            if also.is_some() && made.is_none() {
                return Ok(());
            }
            self.begin_step(Author::Person, "redid", true)?;
            if let Some(made) = made {
                self.unmake(made, false)?;
            }
            let played = self.play(revision, false)?;
            self.end_step()?;
            self.mark(revision, 0)?;
            if played {
                return Ok(());
            }
        }
    }

    /// Takes the workspace away that a step had made, once nothing is left in
    /// it, or brings it back. It was not removed: that is another thing to
    /// take back.
    fn unmake(&mut self, made: WorkspaceId, undone: bool) -> Result<()> {
        let to = if undone { NEVER_MADE } else { 0 };
        let changed = self.db.execute(
            "UPDATE workspaces SET removed=?2,changed=?3 WHERE id=?1 AND removed=?4
             AND NOT EXISTS(SELECT 1 FROM placements WHERE workspace=?1 AND removed=0)",
            params![made.to_string(), to, self.next, NEVER_MADE - to],
        )?;
        if changed == 1 {
            self.changes.push(Change::Workspace(made));
        }
        Ok(())
    }

    fn mark(&self, revision: Revision, undone: Revision) -> Result<()> {
        self.db.execute(
            "UPDATE steps SET undone=?2 WHERE revision=?1",
            params![revision, undone],
        )?;
        Ok(())
    }

    /// What cannot be taken back any more is passed over, and nothing of it
    /// stays half done.
    fn undo_also(&mut self, w: WorkspaceId, also: Also) -> Result<bool> {
        self.db.execute_batch("SAVEPOINT undo_also")?;
        let scope = self.scope;
        let told = self.changes.len();
        let done = self.try_also(w, also);
        self.scope = scope;
        if done.is_err() {
            self.changes.truncate(told);
            self.db.execute_batch("ROLLBACK TO undo_also")?;
        }
        self.db.execute_batch("RELEASE undo_also")?;
        match done {
            Ok(()) => Ok(true),
            Err(DbError::QueryReturnedNoRows) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn try_also(&mut self, w: WorkspaceId, also: Also) -> Result<()> {
        match also {
            Also::WorkspaceOrder(workspace, to) => {
                self.scope.workspace = None;
                self.window(CanvasEdit::Reorder { workspace, to })
            }
            Also::AppOrder(app, at) => self.app(w, AppAction::Reorder(app, at)),
            Also::MadeApp(app, card) => self.undo_app(w, app, card),
            Also::Gathered(_) => Ok(()),
            Also::RemovedApp {
                app,
                title,
                url,
                scroll,
                zoom,
                open,
                muted,
            } => {
                require(valid_url(&url) && text(&title, 4096))?;
                let db = self.db;
                found(!contains(db, "SELECT 1 FROM apps WHERE id=?1", app.id)?)?;
                let id = app.id.to_string();
                // Give the restored tile fresh page and view handles. Late events
                // from the removed view must not reach it.
                self.apply(Intent::SaveApp(app))?;
                db.execute(
                    "UPDATE pages SET title=?2,url=?3,scroll=?4,zoom=?5
                     WHERE id=(SELECT page FROM app_pages WHERE app=?1)",
                    params![id, title, url, scroll, zoom],
                )?;
                db.execute(
                    "UPDATE app_pages SET opened=?2,muted=?3 WHERE app=?1",
                    params![id, open, muted],
                )?;
                Ok(())
            }
        }
    }

    /// Plays every change of one edit, back or on again, in each workspace it
    /// touched. Says whether anything still stood to be changed.
    fn play(&mut self, revision: Revision, back: bool) -> Result<bool> {
        let changes = self
            .db
            .prepare_cached(
                "SELECT s.workspace,c.thing,c.field,c.before,c.after
                 FROM steps s JOIN step_changes c ON c.step=s.id WHERE s.revision=?1
                 ORDER BY s.id,c.thing,c.field",
            )?
            .query_map([revision], |r| {
                let (before, after) = (r.get(3)?, r.get(4)?);
                let (from, to) = match back {
                    true => (after, before),
                    false => (before, after),
                };
                Ok(Put {
                    workspace: parse(r.get(0)?)?,
                    thing: r.get(1)?,
                    field: r.get(2)?,
                    from,
                    to,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        self.put_all(changes)
    }

    /// Puts each of them from what it is to what it shall be.
    fn put_all(&mut self, mut changes: Vec<Put>) -> Result<bool> {
        // A card that moved is in one place or in the other. Where it went on
        // from either, it stays.
        let mut homes: BTreeMap<String, Vec<&Put>> = BTreeMap::new();
        for change in changes.iter().filter(|change| change.field == "removed") {
            homes.entry(change.thing.clone()).or_default().push(change);
        }
        homes.retain(|_, all| all.len() > 1);
        let mut went_on = BTreeSet::new();
        for (card, all) in &homes {
            for change in all {
                if !self.stands(change)? {
                    went_on.insert(card.clone());
                }
            }
        }
        let moved: BTreeSet<String> = homes.into_keys().collect();
        changes.retain(|change| !went_on.contains(&change.thing));
        // It goes before it comes.
        changes.sort_by_key(|change| change.field != "removed" || change.to == IS_THERE);

        let mut touched = BTreeSet::new();
        let (mut left, mut came) = (Vec::new(), Vec::new());
        for change in &changes {
            if !self.put(change)? {
                continue;
            }
            touched.insert(change.workspace);
            if change.field == "removed" && moved.contains(&change.thing) {
                match change.to == IS_THERE {
                    true => came.push((&change.thing, change.workspace)),
                    false => left.push((&change.thing, change.workspace)),
                }
            }
        }
        let ways = left.iter().filter_map(|(card, from)| {
            let to = came.iter().find(|(came, _)| came == card)?.1;
            Some((*from, to))
        });
        for (from, to) in ways.collect::<BTreeSet<_>>() {
            self.bring_tasks(from, to)?;
        }
        for w in &touched {
            self.fits(*w)?;
            self.changes.push(Change::Groups(*w));
            self.touch(*w)?;
        }
        Ok(!touched.is_empty())
    }

    /// Whether the card is there, or not, as that change left it.
    fn stands(&self, change: &Put) -> Result<bool> {
        self.db
            .prepare_cached(
                "SELECT 1 FROM placements WHERE workspace=?1 AND card=?2 AND removed IS ?3",
            )?
            .exists(params![
                change.workspace.to_string(),
                change.thing,
                change.from
            ])
    }

    /// No workspace holds more than one may.
    fn fits(&self, w: WorkspaceId) -> Result<()> {
        let held: usize = self.db.query_row(
            "SELECT count(*) FROM placements WHERE workspace=?1 AND removed=0",
            [w.to_string()],
            |r| r.get(0),
        )?;
        limit(held <= MAX_SELECTION)
    }

    fn put(&mut self, change: &Put) -> Result<bool> {
        let Put {
            workspace,
            thing,
            field,
            from,
            to,
        } = change;
        let key = workspace.to_string();
        let placed = match field.as_str() {
            "row" => "grouping=?4,changed=?5 WHERE grouping IS ?3",
            "x" => "bounds=json_set(bounds,'$.x',?4),changed=?5 WHERE bounds ->> '$.x' IS ?3",
            "y" => "bounds=json_set(bounds,'$.y',?4),changed=?5 WHERE bounds ->> '$.y' IS ?3",
            "width" => {
                "bounds=json_set(bounds,'$.width',?4),changed=?5 WHERE bounds ->> '$.width' IS ?3"
            }
            "height" => {
                "bounds=json_set(bounds,'$.height',?4),changed=?5 WHERE bounds ->> '$.height' IS ?3"
            }
            "hand" => "personal=?4,changed=?5 WHERE personal IS ?3",
            "removed" => "removed=?4,changed=?5 WHERE removed IS ?3",
            "order" => "ordinal=?4,changed=?5 WHERE ordinal IS ?3",
            "kept" => "kept=?4,changed=?5 WHERE kept IS ?3",
            "line" => return self.put_line(*workspace, thing, *to != IS_THERE),
            "row_name" => return Ok(self
                .db
                .prepare_cached(
                    "UPDATE card_groups SET name=?4 WHERE workspace=?1 AND id=?2 AND name IS ?3",
                )?
                .execute(params![key, thing, from, to])?
                > 0),
            "name" => {
                return Ok(self
                    .db
                    .prepare_cached("UPDATE workspaces SET name=?3 WHERE id=?1 AND name IS ?2")?
                    .execute(params![key, from, to])?
                    > 0)
            }
            "title" => {
                let given = self
                    .db
                    .prepare_cached("UPDATE cards SET title=?3 WHERE id=?1 AND title IS ?2")?
                    .execute(params![thing, from, to])?
                    > 0;
                if given {
                    self.refresh(parse(thing.clone())?)?;
                }
                return Ok(given);
            }
            // One of a later version is left alone.
            _ => return Ok(false),
        };
        let card: CardId = parse(thing.clone())?;
        let put = self
            .db
            .prepare_cached(&format!(
                "UPDATE placements SET {placed} AND workspace=?1 AND card=?2"
            ))?
            .execute(params![key, thing, from, to, self.next])?;
        if put > 0 {
            self.changes.push(Change::Card(*workspace, card));
        }
        Ok(put > 0)
    }

    fn put_line(&mut self, w: WorkspaceId, thing: &str, ties: bool) -> Result<bool> {
        let (source, target) = thing.split_once('>').ok_or(DbError::InvalidQuery)?;
        let put = self
            .db
            .prepare_cached(match ties {
                true => "INSERT OR IGNORE INTO connections VALUES(?1,?2)",
                false => "DELETE FROM connections WHERE source=?1 AND target=?2",
            })?
            .execute(params![source, target])?;
        if put > 0 {
            self.changes
                .push(Change::Card(w, parse(source.to_owned())?));
        }
        Ok(put > 0)
    }

    /// Brings back what was closed of these.
    pub(super) fn bring_back(&mut self, w: WorkspaceId, ids: &[CardId]) -> Result<()> {
        limit(ids.len() <= MAX_SELECTION)?;
        let back = ids.iter().map(|id| Put {
            workspace: w,
            thing: id.to_string(),
            field: "removed".into(),
            from: CLOSED,
            to: IS_THERE,
        });
        self.put_all(back.collect()).map(|_| ())
    }

    /// Makes the canvas what it was then. The words of its notes stay as they
    /// are, what went to another workspace stays there, and so does whoever is
    /// at work.
    pub(super) fn go_back_to(&mut self, w: WorkspaceId, at: i64) -> Result<()> {
        let stays = [MOVED, AN_APP];
        let mut all = Vec::new();
        for then in since(self.db, w, "s.at>?2", &at)? {
            let is_home = then.field == "removed";
            if is_home && (stays.contains(&then.now) || stays.contains(&then.then)) {
                continue;
            }
            if is_home && at_work(self.db, &then.thing)? {
                continue;
            }
            all.push(then);
        }
        self.put_back(w, all)
    }

    /// Takes back what a run did here, where it still is as the run left it.
    pub(super) fn take_back_run(&mut self, w: WorkspaceId, run: ResourceId) -> Result<()> {
        let all = since(
            self.db,
            w,
            "s.who=?2 AND s.kind='did'",
            &who(Author::Run(run)),
        )?;
        self.put_back(w, all)
    }

    fn put_back(&mut self, w: WorkspaceId, all: Vec<Then>) -> Result<()> {
        let all = all.into_iter().filter(|then| then.now != then.then);
        let all = all.map(
            |Then {
                 thing,
                 field,
                 then,
                 now,
             }| {
                // What came since is not lost. It is found among what was closed.
                let to = match field == "removed" && then == NOT_YET {
                    true => CLOSED,
                    false => then,
                };
                Put {
                    workspace: w,
                    thing,
                    field,
                    from: now,
                    to,
                }
            },
        );
        self.put_all(all.collect()).map(|_| ())
    }
}

/// Who comes back after so long begins anew, and what was there before is what
/// they left.
const AWAY: i64 = 3 * 3_600_000;

/// The ends of every time somebody was at it, without the last.
fn left(db: &Connection, w: WorkspaceId) -> Result<Vec<i64>> {
    db.prepare_cached(
        "SELECT at FROM (SELECT at,lead(at) OVER (ORDER BY at) next FROM steps WHERE workspace=?1)
         WHERE next-at>?2 ORDER BY at",
    )?
    .query_map(params![w.to_string(), AWAY], |r| r.get(0))?
    .collect()
}

/// The canvas as it was at a time, or when they left it last. Nothing of it
/// changes.
pub(super) fn as_it_was(edit: &mut Edit<'_>, w: WorkspaceId, at: Option<i64>) -> Result<Earlier> {
    let left = left(edit.db, w)?;
    let at = at.or(left.last().copied());
    let at = at.ok_or(DbError::QueryReturnedNoRows)?;
    let told = edit.changes.len();
    edit.db.execute_batch("SAVEPOINT as_it_was")?;
    let was = since(edit.db, w, "s.at>?2", &at)
        .and_then(|all| {
            let put = all.into_iter().map(
                |Then {
                     thing,
                     field,
                     then,
                     now,
                 }| Put {
                    workspace: w,
                    thing,
                    field,
                    from: now,
                    to: then,
                },
            );
            edit.put_all(put.collect())
        })
        .and_then(|_| canvas::load_canvas(edit.db, w));
    edit.changes.truncate(told);
    edit.db
        .execute_batch("ROLLBACK TO as_it_was; RELEASE as_it_was")?;
    Ok(Earlier {
        canvas: was?,
        at,
        left,
    })
}

/// So long every step is kept for itself.
const SINGLE: i64 = 90 * 24 * 3_600_000;

/// Makes one step of everything that was done on one old day in one workspace,
/// so that the canvas can still be seen as it was when that day ended. Says
/// when there is more of it to do, which is now while old days are left.
pub(super) fn fold(db: &Connection, now: i64) -> Result<Option<i64>> {
    let oldest = || -> Result<Option<(String, i64, i64)>> {
        db.prepare_cached(
            "SELECT workspace,1000*CAST(strftime('%s',at/1000,'unixepoch','localtime','start of day','utc') AS INTEGER),
                1000*CAST(strftime('%s',at/1000,'unixepoch','localtime','start of day','+1 day','utc') AS INTEGER)
             FROM steps WHERE who<>'day' ORDER BY at LIMIT 1",
        )?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()
    };
    // A day is over before it is old.
    let due = |end: i64| (end + SINGLE).max(now);
    let Some((workspace, from, to)) = oldest()? else {
        return Ok(None);
    };
    if due(to) > now {
        return Ok(Some(due(to)));
    }
    let w: WorkspaceId = parse(workspace)?;
    let ends: (i64, Revision, Revision, i64) = db.query_row(
        "SELECT id,revision,(SELECT min(revision) FROM steps WHERE workspace=?1 AND at>=?2 AND at<?3),
            (SELECT max(at) FROM steps WHERE workspace=?1 AND at>=?2 AND at<?3)
         FROM steps WHERE workspace=?1 AND at>=?2 AND at<?3 ORDER BY revision DESC LIMIT 1",
        params![w.to_string(), from, to],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let (kept, last, first, at) = ends;
    let all = since(
        db,
        w,
        "s.at>=?2 ->> 0 AND s.at<?2 ->> 1",
        &json(&[from, to])?,
    )?;
    db.execute(
        "DELETE FROM step_changes WHERE step IN
         (SELECT id FROM steps WHERE workspace=?1 AND at>=?2 AND at<?3)",
        params![w.to_string(), from, to],
    )?;
    db.execute(
        "DELETE FROM steps WHERE workspace=?1 AND at>=?2 AND at<?3 AND id<>?4",
        params![w.to_string(), from, to, kept],
    )?;
    db.execute(
        "UPDATE steps SET at=?2,who='day',kind='did',undone=0,also=NULL WHERE id=?1",
        params![kept, at],
    )?;
    for change in all.iter().filter(|change| change.then != change.now) {
        db.prepare_cached("INSERT INTO step_changes VALUES(?1,?2,?3,?4,?5)")?
            .execute(params![
                kept,
                change.thing,
                change.field,
                change.then,
                change.now
            ])?;
    }
    // What was closed on that day is still found by the step it was closed in.
    db.execute(
        "UPDATE placements SET changed=?4 WHERE workspace=?1 AND changed>=?2 AND changed<?3",
        params![w.to_string(), first, last, last],
    )?;
    Ok(oldest()?.map(|(_, _, to)| due(to)))
}

/// A run that is still going stays where it is.
fn at_work(db: &Connection, card: &str) -> Result<bool> {
    db.prepare_cached(
        "SELECT 1 FROM cards c JOIN runs r ON r.id=c.kind ->> '$.AgentSession'
         WHERE c.id=?1 AND r.state IN ('running','needs_you','waiting')",
    )?
    .exists([card])
}

/// Nothing of these cards stays in any step: not that they were there, not
/// what they were tied to. Names are made of what was read, so the earlier
/// ones go with them. What is taken can be put back, see `remember_again`.
pub(super) fn forget(db: &Connection, cards: &[CardId]) -> Result<Vec<ClosedStep>> {
    if cards.is_empty() {
        return Ok(Vec::new());
    }
    let cards = json(&cards)?;
    db.execute_batch("CREATE TEMP TABLE forgotten(step INTEGER,thing TEXT,field TEXT,PRIMARY KEY(step,thing,field)) WITHOUT ROWID")?;
    let taken = take(db, &cards);
    db.execute_batch("DROP TABLE forgotten")?;
    taken
}

fn take(db: &Connection, cards: &str) -> Result<Vec<ClosedStep>> {
    db.execute(
        "INSERT INTO forgotten SELECT step,thing,field FROM step_changes
         WHERE thing IN (SELECT value FROM json_each(?1))",
        [cards],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO forgotten SELECT step,thing,field FROM step_changes
         WHERE field IN ('title','name','row_name') OR field='line'
         AND (substr(thing,1,instr(thing,'>')-1) IN (SELECT value FROM json_each(?1))
            OR substr(thing,instr(thing,'>')+1) IN (SELECT value FROM json_each(?1)))",
        [cards],
    )?;
    let taken = db
        .prepare(
            "SELECT s.workspace,s.revision,s.at,json_object(
                'who',s.who,'kind',s.kind,'undone',s.undone,'also',s.also,
                'rows',json_group_array(json_array(c.thing,c.field,c.before,c.after)))
             FROM forgotten f JOIN steps s ON s.id=f.step
             JOIN step_changes c ON c.step=f.step AND c.thing=f.thing AND c.field=f.field
             GROUP BY s.id",
        )?
        .query_map([], |r| {
            Ok(ClosedStep {
                workspace: parse(r.get(0)?)?,
                revision: r.get(1)?,
                at: r.get(2)?,
                step: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    db.execute_batch(
        "DELETE FROM step_changes WHERE (step,thing,field) IN (SELECT step,thing,field FROM forgotten);
         DELETE FROM steps WHERE also IS NULL AND id IN (SELECT step FROM forgotten)
         AND NOT EXISTS(SELECT 1 FROM step_changes WHERE step=steps.id);",
    )?;
    Ok(taken)
}

/// That a page was closed before it came here.
pub(super) fn closed_then(
    db: &Connection,
    w: WorkspaceId,
    card: CardId,
    revision: Revision,
    at: i64,
) -> Result<()> {
    let rows = [(card.to_string(), "removed", 0, 1)];
    let step = json(&serde_json::json!({
        "who": who(Author::App), "kind": "did", "undone": 0, "rows": rows,
    }))?;
    remember_again(
        db,
        &ClosedStep {
            workspace: w,
            revision,
            step,
            at,
        },
    )
}

/// Puts back what `forget` took.
pub(super) fn remember_again(db: &Connection, taken: &ClosedStep) -> Result<()> {
    let key = taken.workspace.to_string();
    db.execute(
        "INSERT INTO steps(workspace,revision,at,who,kind,undone,also)
         VALUES(?1,?2,?3,?4 ->> '$.who',?4 ->> '$.kind',?4 ->> '$.undone',?4 ->> '$.also')
         ON CONFLICT DO NOTHING",
        params![key, taken.revision, taken.at, taken.step],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO step_changes
         SELECT s.id,j.value ->> 0,j.value ->> 1,j.value ->> 2,j.value ->> 3
         FROM steps s JOIN json_each(?3,'$.rows') j WHERE s.workspace=?1 AND s.revision=?2",
        params![key, taken.revision, taken.step],
    )?;
    Ok(())
}

/// What something was at a time, and what it is now.
struct Then {
    thing: String,
    field: String,
    then: Value,
    now: Value,
}

/// Everything of a canvas that these steps changed, as they found it and as
/// they left it.
fn since(
    db: &Connection,
    w: WorkspaceId,
    which: &str,
    with: &dyn rusqlite::ToSql,
) -> Result<Vec<Then>> {
    db.prepare_cached(&format!(
        "WITH since AS MATERIALIZED (
            SELECT s.revision,c.thing,c.field,c.before,c.after FROM steps s
            JOIN step_changes c ON c.step=s.id WHERE s.workspace=?1 AND {which}),
         first AS (SELECT thing,field,before,min(revision) FROM since GROUP BY thing,field),
         last AS (SELECT thing,field,after,max(revision) FROM since GROUP BY thing,field)
         SELECT f.thing,f.field,f.before,l.after FROM first f JOIN last l USING(thing,field)
         ORDER BY f.thing,f.field"
    ))?
    .query_map(params![w.to_string(), with], |r| {
        Ok(Then {
            thing: r.get(0)?,
            field: r.get(1)?,
            then: r.get(2)?,
            now: r.get(3)?,
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests;
