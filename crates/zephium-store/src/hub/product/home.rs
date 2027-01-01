use super::steps::Also;
use super::*;

pub(super) fn page(row: &Row<'_>, i: usize) -> Result<PageMetadata> {
    let url: String = row.get(i)?;
    require(valid_page(&url))?;
    Ok(PageMetadata {
        url,
        position: PagePosition {
            scroll: row.get::<_, i64>(i + 1)?.clamp(0, i32::MAX as i64) as i32,
            zoom_percent: zephium_core::zoom::percent(row.get(i + 2)?),
        },
        anonymous: row.get(i + 3)?,
        document: row
            .get::<_, Option<String>>(i + 4)?
            .as_deref()
            .map(decode)
            .transpose()?,
    })
}

pub(super) fn load(db: &Connection, space: SpaceId) -> Result<Home> {
    let mut home = db
        .query_row(
            "SELECT w.id,h.app,h.scroll FROM space_home h
        LEFT JOIN live_workspaces w ON w.id=h.workspace AND w.space_id=h.space AND w.archived=0
        WHERE h.space=?1",
            [space.to_string()],
            |r| {
                Ok(Home {
                    workspace: r.get::<_, Option<String>>(0)?.map(parse).transpose()?,
                    app: r.get::<_, Option<String>>(1)?.map(parse).transpose()?,
                    sidebar_scroll: r.get(2)?,
                    pages: vec![],
                })
            },
        )
        .optional()?
        .unwrap_or_default();
    home.pages = db
        .prepare_cached(
            "SELECT a.app,a.view_id,p.id,p.title,a.opened,a.muted,p.url,p.scroll,p.zoom,p.anonymous,p.local_pdf
        FROM app_pages a JOIN pages p ON p.id=a.page ORDER BY a.app",
        )?
        .query_map([], |r| {
            Ok(AppPage {
                app: parse(r.get(0)?)?,
                view: parse(r.get(1)?)?,
                page: parse(r.get(2)?)?,
                title: r.get(3)?,
                open: r.get(4)?,
                muted: r.get(5)?,
                saved: page(r, 6)?,
            })
        })?
        .collect::<Result<_>>()?;
    Ok(home)
}

pub(super) fn ensure_page(db: &Connection, a: &App) -> Result<()> {
    require(valid_url(&a.url))?;
    if contains(db, "SELECT 1 FROM app_pages WHERE app=?1", a.id)? {
        return Ok(());
    }
    let id = ItemId::generate().to_string();
    db.execute(
        "INSERT INTO pages(id,url,title) VALUES(?1,?2,?3)",
        params![id, a.url, a.title],
    )?;
    db.execute(
        "INSERT INTO app_pages(app,page,view_id,opened) VALUES(?1,?2,?3,0)",
        params![a.id.to_string(), id, CardId::generate().to_string()],
    )?;
    Ok(())
}

pub(super) fn remove(db: &Connection, id: ResourceId) -> Result<()> {
    let page: String = db.query_row(
        "SELECT page FROM app_pages WHERE app=?1",
        [id.to_string()],
        |r| r.get(0),
    )?;
    found(db.execute("DELETE FROM apps WHERE id=?1", [id.to_string()])? == 1)?;
    db.execute("DELETE FROM pages WHERE id=?1", [page])?;
    Ok(())
}

pub(super) fn release_addresses(db: &Connection) -> Result<()> {
    let mut tiles = db.prepare(
        "SELECT id,title,url,position FROM apps WHERE id NOT IN (SELECT app FROM app_pages)",
    )?;
    for a in tiles.query_map([], |r| {
        Ok(App {
            id: parse(r.get(0)?)?,
            title: r.get(1)?,
            url: r.get(2)?,
            order: r.get(3)?,
        })
    })? {
        ensure_page(db, &a?)?;
    }
    let mut names = db.prepare("SELECT id,name FROM workspaces WHERE day IS NULL AND name<>''")?;
    for row in names.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        if address(&name) {
            db.execute("UPDATE workspaces SET name='' WHERE id=?1", [id])?;
        }
    }
    Ok(())
}

fn address(s: &str) -> bool {
    !s.contains(char::is_whitespace)
        && !zephium_core::navigation::is_query(s)
        && zephium_core::navigation::classify(s).is_some()
}

// One predicate for both the outline and the threshold for a name.
pub(super) const KEPT: &str = "(c.kind ->> '$.Note' IS NOT NULL OR c.kind ->> '$.File' IS NOT NULL
    OR p.kept=1)";
/// The search a workspace began with. What was asked says better what it is
/// about than the first page that was opened for it.
pub(super) const BEGAN: &str = "(c.kind ->> '$.Search' IS NOT NULL AND c.id=(
    SELECT f.card FROM placements f WHERE f.workspace=p.workspace AND f.removed=0
    ORDER BY f.ordinal,f.card LIMIT 1))";
/// What was asked in the chat, and what came of it. A workspace is called after
/// it only where nothing else lies in it.
pub(super) const TALKED: &str = "EXISTS (SELECT 1 FROM cards s JOIN runs r
    ON r.id=s.kind ->> '$.AgentSession'
    WHERE s.id=coalesce(c.origin ->> '$.Agent',c.id) AND r.context ->> '$.aside' IS NOT NULL)";
/// Work that goes on or waits. What has ended is told by the bell, and stands
/// here only once its answer was kept. What a coding agent did stays, whoever
/// started it.
pub(super) const RUN: &str = "EXISTS (SELECT 1 FROM runs r WHERE r.id=c.kind ->> '$.AgentSession'
    AND r.state IN ('running','waiting','needs_you') AND r.context ->> '$.aside' IS NULL
    AND NOT EXISTS (SELECT 1 FROM cards page WHERE page.id=c.origin ->> '$.Card'
        AND page.kind ->> '$.Page' IS NOT NULL))
    OR EXISTS (SELECT 1 FROM agent_sessions a WHERE a.id=c.kind ->> '$.AgentSession')
    OR EXISTS (SELECT 1 FROM agent_log l WHERE l.id=c.kind ->> '$.AgentSession')
    OR EXISTS (SELECT 1 FROM outside_runs o WHERE o.id=c.kind ->> '$.AgentSession')";

pub(super) fn outline(db: &Connection, w: WorkspaceId) -> Result<Vec<CardId>> {
    db.prepare_cached(&format!(
        "SELECT c.id FROM placements p JOIN cards c ON p.card=c.id
        WHERE p.workspace=?1 AND p.removed=0 AND ({KEPT} OR {RUN}) ORDER BY p.ordinal,c.id"
    ))?
    .query_map([w.to_string()], |r| parse(r.get(0)?))?
    .collect()
}

pub(super) fn talks(db: &Connection, w: WorkspaceId) -> Result<Vec<ResourceId>> {
    db.prepare_cached(
        "SELECT r.id FROM placements p JOIN cards c ON c.id=p.card
        JOIN runs r ON r.id=c.kind ->> '$.AgentSession'
        WHERE p.workspace=?1 AND p.removed=0 AND r.context ->> '$.aside' IS NOT NULL",
    )?
    .query_map([w.to_string()], |r| parse(r.get(0)?))?
    .collect()
}

/// The days before today that hold something. More than a year of them is
/// found by looking for it.
pub(super) fn days(db: &Connection, space: SpaceId, today: Date) -> Result<Vec<PastDay>> {
    const MOST: usize = 4;
    let mut days = db
        .prepare_cached(
            "SELECT w.id,w.day FROM live_workspaces w
            WHERE w.space_id=?1 AND w.day<?2 AND w.archived=0 AND EXISTS(
                SELECT 1 FROM placements p WHERE p.workspace=w.id AND p.removed=0)
            ORDER BY w.day DESC LIMIT 400",
        )?
        .query_map([space.to_string(), today.to_string()], |r| {
            Ok(PastDay {
                workspace: parse(r.get(0)?)?,
                day: parse(r.get(1)?)?,
                about: Vec::new(),
                done: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    let Some(first) = days.last().map(|day| day.day.to_string()) else {
        return Ok(days);
    };
    let at: std::collections::HashMap<_, _> = days
        .iter()
        .enumerate()
        .map(|(i, day)| (day.day.to_string(), i))
        .collect();
    // Longer than a look: five minutes.
    let mut been = db.prepare_cached(
        "SELECT date(h.hour*3600,'unixepoch','localtime') d,w.name,w.id FROM workspace_hours h
        JOIN live_workspaces w ON w.id=h.workspace
        WHERE w.space_id=?1 AND w.day IS NULL AND w.name<>''
          AND h.hour>=unixepoch(?2,'utc')/3600
        GROUP BY d,w.id HAVING sum(h.spent)>=300000 ORDER BY d,sum(h.spent) DESC",
    )?;
    let mut been = been.query([space.to_string(), first.clone()])?;
    while let Some(row) = been.next()? {
        if let Some(i) = at.get(&row.get::<_, String>(0)?)
            && days[*i].about.len() < MOST - 1
        {
            days[*i].about.push(Took {
                name: row.get(1)?,
                of: TookPlace::Workspace(parse(row.get(2)?)?),
                page: None,
                said: None,
                began: None,
                things: 0,
            });
        }
    }
    // A subject goes by its name, or else by its first search or page.
    let mut most = db.prepare_cached(&format!(
        "SELECT coalesce(nullif(trim(max(g.name)),''),(
                SELECT trim(f.title) FROM placements q JOIN cards f ON f.id=q.card
                WHERE q.workspace=p.workspace AND q.grouping=p.grouping AND q.removed=0
                  AND trim(f.title)<>''
                ORDER BY f.kind ->> '$.Search' IS NULL,q.ordinal,f.id LIMIT 1)),
            p.grouping,count(*)
        FROM placements p JOIN cards c ON c.id=p.card
        JOIN card_groups g ON g.workspace=p.workspace AND g.id=p.grouping
        WHERE p.workspace=?1 AND p.removed=0
          AND (c.kind ->> '$.Search' IS NOT NULL OR {KEPT}
            OR c.kind ->> '$.AgentSession' IS NOT NULL AND NOT {TALKED})
        GROUP BY p.grouping ORDER BY count(*) DESC,min(p.ordinal) LIMIT {MOST}"
    ))?;
    let mut page = db.prepare_cached(
        "SELECT u.url,nullif(trim(c.title),'') FROM placements p JOIN cards c ON c.id=p.card
        JOIN pages u ON u.id=c.kind ->> '$.Page'
        WHERE p.workspace=?1 AND p.grouping=?2 AND p.removed=0 AND u.anonymous=0
        ORDER BY c.id DESC LIMIT 1",
    )?;
    let mut came = db.prepare_cached(
        "SELECT substr(r.result ->> '$.summary',1,240) FROM placements p JOIN cards c ON c.id=p.card
        JOIN runs r ON r.id=c.kind ->> '$.AgentSession'
        WHERE p.workspace=?1 AND p.grouping=?2 AND p.removed=0
          AND r.result ->> '$.summary'<>''
        ORDER BY c.id DESC LIMIT 1",
    )?;
    let mut began = db.prepare_cached(
        "SELECT c.id FROM placements p JOIN cards c ON c.id=p.card
        WHERE p.workspace=?1 AND p.grouping=?2 AND p.removed=0
          AND (c.kind ->> '$.Search' IS NOT NULL OR c.kind ->> '$.AgentSession' IS NOT NULL)
        ORDER BY c.id LIMIT 1",
    )?;
    for day in &mut days {
        let here = day.workspace.to_string();
        let rows = most
            .query_map([&here], |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<Vec<(_, String, _)>>>()?;
        for (name, row, things) in rows {
            let Some(name) = name else { continue };
            let known = |own: &Took| own.name.to_lowercase() == name.to_lowercase();
            if day.about.len() == MOST || day.about.iter().any(known) {
                continue;
            }
            let page: Option<(String, Option<String>)> = page
                .query_row([&here, &row], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let came: Option<String> = came.query_row([&here, &row], |r| r.get(0)).optional()?;
            let (page, title) = page.map_or((None, None), |(url, title)| (Some(url), title));
            day.about.push(Took {
                said: came.or(title).filter(|said| *said != name),
                name,
                page,
                began: began
                    .query_row([&here, &row], |r| parse(r.get(0)?))
                    .optional()?,
                of: TookPlace::Row(parse(row)?),
                things,
            });
        }
    }
    let mut done = db.prepare_cached(
        "SELECT date(CAST(task_completed_at AS INTEGER)/1000,'unixepoch','localtime'),title
        FROM user_resources
        WHERE kind='task' AND task_unreadable=0 AND trashed=0 AND completed=1
          AND CAST(task_completed_at AS INTEGER)>=unixepoch(?1,'utc')*1000
        ORDER BY priority_rank,CAST(task_completed_at AS INTEGER)",
    )?;
    let mut done = done.query([first])?;
    while let Some(row) = done.next()? {
        if let Some(i) = at.get(&row.get::<_, String>(0)?)
            && days[*i].done.len() < MOST
        {
            days[*i].done.push(row.get(1)?);
        }
    }
    Ok(days)
}

/// A name from what was asked or kept, once there are two things to keep.
pub(super) fn name(db: &Connection, w: WorkspaceId) -> Result<()> {
    if !unnamed(db, w)? {
        return Ok(());
    }
    let kept = db
        .prepare_cached(&format!(
            "SELECT c.title,u.url,{BEGAN},c.kind FROM placements p JOIN cards c ON c.id=p.card
        LEFT JOIN pages u ON u.id=c.kind ->> '$.Page'
        WHERE p.workspace=?1 AND p.removed=0 AND ({KEPT} OR {BEGAN})
        ORDER BY {BEGAN} DESC,p.ordinal,c.id"
        ))?
        .query_map([w.to_string()], |r| {
            let kind = decode(r.get_ref(3)?.as_str()?)?;
            Ok((canvas::named(&kind, r.get(0)?), r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<Vec<(String, Option<String>, bool)>>>()?;
    let mut titles = kept.iter().map(|(t, url, _)| own_title(t, url.as_deref()));
    if kept.iter().filter(|(.., began)| !began).count() > 1
        && let Some(label) = titles.find(|t| speaks(t))
    {
        take(db, w, label)?;
    }
    Ok(())
}

/// A name an agent chose for the work it does here. It knows what the work is
/// about, so it needs no second thing, but a person's name always stays.
pub(super) fn suggest(db: &Connection, w: WorkspaceId, label: &str) -> Result<()> {
    if speaks(label) && unnamed(db, w)? {
        take(db, w, label)?;
    }
    Ok(())
}

fn unnamed(db: &Connection, w: WorkspaceId) -> Result<bool> {
    contains(
        db,
        "SELECT 1 FROM workspaces WHERE id=?1 AND day IS NULL AND name=''",
        w,
    )
}

/// A page is called without the name of its site.
pub(super) fn own_title<'a>(title: &'a str, url: Option<&str>) -> &'a str {
    let url = url.and_then(|url| url::Url::parse(url).ok());
    match url.as_ref().and_then(url::Url::host_str) {
        Some(host) => zephium_core::item::title_without_site(title, host),
        None => title,
    }
}

pub(super) fn hint(kind: CardKind, title: &str) -> String {
    // A note that isn't written yet gives no name.
    if matches!(kind, CardKind::Note(_)) && title == "Note" {
        return "New workspace".into();
    }
    if speaks(title) {
        return zephium_core::work::context::truncate(title.trim(), 1024).0;
    }
    match kind {
        CardKind::Page(_) => "Page",
        CardKind::Note(_) => "Note",
        CardKind::File(_) => "File",
        CardKind::Image(_) => "Picture",
        CardKind::Search(_) => "Search",
        CardKind::Answer(_) => "Answer",
        CardKind::AgentSession(_) => "Agent",
        _ => "Workspace",
    }
    .into()
}

fn speaks(label: &str) -> bool {
    let label = label.trim();
    !label.is_empty() && label != "Untitled" && !address(label) && !label.contains("://")
}

fn take(db: &Connection, w: WorkspaceId, label: &str) -> Result<()> {
    let (title, _) = zephium_core::work::context::truncate(label.trim(), 1024);
    db.execute(
        "UPDATE workspaces SET name=?2 WHERE id=?1 AND name=''",
        params![w.to_string(), title],
    )?;
    Ok(())
}

/// Between two cards in the order of a workspace lies room for many more, so
/// that one put there moves no other.
pub(super) const APART: i64 = 1 << 32;

/// The first place for `count` cards after `parent`, or at the end, and how
/// far apart they come to be.
pub(super) fn reserve(
    db: &Connection,
    w: WorkspaceId,
    parent: Option<CardId>,
    count: usize,
) -> Result<(i64, i64)> {
    let key = w.to_string();
    let Some(parent) = parent else {
        let last: i64 = db
            .prepare_cached("SELECT coalesce(max(ordinal),0) FROM placements WHERE workspace=?1")?
            .query_row([&key], |r| r.get(0))?;
        return Ok((last + APART, APART));
    };
    let parent = parent.to_string();
    let count = i64::try_from(count).unwrap_or(i64::MAX - 1) + 1;
    let between = || -> Result<(i64, i64)> {
        let after: i64 = db
            .prepare_cached(
                "SELECT ordinal FROM placements WHERE workspace=?1 AND card=?2 AND removed=0",
            )?
            .query_row([&key, &parent], |r| r.get(0))?;
        let next: Option<i64> = db
            .prepare_cached(
                "SELECT min(ordinal) FROM placements WHERE workspace=?1 AND ordinal>?2",
            )?
            .query_row(params![key, after], |r| r.get(0))?;
        let room = next.map_or(APART, |next| (next - after) / count);
        Ok((after + room, room))
    };
    let free = between()?;
    if free.1 > 0 {
        return Ok(free);
    }
    // So many came between these two that all of them are set apart anew.
    db.execute(
        "UPDATE placements SET ordinal=n*?2 FROM (
            SELECT card c,row_number() OVER(ORDER BY ordinal,card) n FROM placements
            WHERE workspace=?1)
         WHERE workspace=?1 AND card=c",
        params![key, APART],
    )?;
    between()
}

impl Edit<'_> {
    pub(super) fn hide_app(&mut self, only: Option<ResourceId>) -> Result<()> {
        let space = self.scope.space.to_string();
        let app: Option<ResourceId> = self
            .db
            .query_row(
                "SELECT app FROM space_home WHERE space=?1 AND app IS NOT NULL",
                [&space],
                |r| parse(r.get(0)?),
            )
            .optional()?;
        if let Some(app) = app.filter(|a| only.is_none_or(|id| id == *a)) {
            self.db
                .execute("UPDATE space_home SET app=NULL WHERE space=?1", [space])?;
            self.changes.push(Change::App(app));
        }
        Ok(())
    }

    pub(super) fn app(&mut self, w: WorkspaceId, action: AppAction) -> Result<()> {
        let db = self.db;
        let space = self.scope.space.to_string();
        match action {
            AppAction::Make(card) => {
                let c = canvas::card(db, w, card)?.ok_or(DbError::QueryReturnedNoRows)?;
                let CardKind::Page(page) = c.kind else {
                    return Err(DbError::InvalidQuery);
                };
                let (url, title): (String, String) = db.query_row(
                    "SELECT url,title FROM pages WHERE id=?1 AND anonymous=0",
                    [page.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let title = if title.trim().is_empty() {
                    &c.title
                } else {
                    &title
                };
                let app = ResourceId::generate();
                self.apply(Intent::SaveApp(App {
                    id: app,
                    url,
                    title: zephium_core::work::context::truncate(title, 1024).0,
                    order: db.query_row(
                        "SELECT coalesce(max(position),-1)+1 FROM apps",
                        [],
                        |r| r.get(0),
                    )?,
                }))?;
                db.execute(
                    "UPDATE pages SET (scroll,zoom)=(SELECT scroll,zoom FROM pages WHERE id=?1)
                    WHERE id=(SELECT page FROM app_pages WHERE app=?2)",
                    params![page.to_string(), app.to_string()],
                )?;
                found(db.execute("UPDATE placements SET removed=3,changed=?3 WHERE card=?1 AND workspace=?2 AND removed=0",
                    params![card.to_string(),w.to_string(),self.next])?==1)?;
                self.changes.push(Change::Card(w, card));
                self.changes.push(Change::Groups(w));
                self.touch(w)?;
                self.remember(w, Some(&Also::MadeApp(app, card)))?;
                self.app(w, AppAction::Show(app))?;
            }
            AppAction::Keep(app, destination, bounds) => {
                let (url,title,scroll,zoom):(String,String,i64,f64)=db.query_row(
                    "SELECT p.url,p.title,p.scroll,p.zoom FROM app_pages a JOIN pages p ON p.id=a.page
                    WHERE a.app=?1 AND p.anonymous=0",[app.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
                let ws = canvas::workspace(db, destination, Some(self.scope.space))?;
                self.scope.workspace = Some(ws.id);
                self.workspace = Some(ws.id);
                self.open(
                    Open::Batch(vec![(Open::Page { url, title }, bounds)]),
                    Origin::Field,
                )?;
                db.execute(
                    "UPDATE pages SET scroll=?2,zoom=?3 WHERE id=(SELECT c.kind ->> '$.Page'
                    FROM opened_cards o JOIN cards c ON c.id=o.card WHERE o.revision=?1)",
                    params![self.next, scroll, zoom],
                )?;
                // It is taken back where they were, too.
                self.remember(w, None)?;
            }
            AppAction::Home(id) => {
                found(db.execute("UPDATE pages SET url=(SELECT url FROM apps WHERE id=?1),title=(SELECT title FROM apps WHERE id=?1),scroll=0
                    WHERE id=(SELECT page FROM app_pages WHERE app=?1)",[id.to_string()])?==1)?;
                self.app(w, AppAction::Show(id))?;
            }
            AppAction::Show(id) => {
                found(
                    db.execute(
                        "UPDATE app_pages SET opened=1 WHERE app=?1",
                        [id.to_string()],
                    )? == 1,
                )?;
                db.execute(
                    "INSERT INTO space_home(space,workspace,app) VALUES(?1,?2,?3)
                    ON CONFLICT(space) DO UPDATE SET workspace=excluded.workspace,app=excluded.app",
                    params![space, w.to_string(), id.to_string()],
                )?;
                self.changes.push(Change::App(id));
            }
            AppAction::Hide(id) => self.hide_app(Some(id))?,
            AppAction::Close(id) => {
                found(
                    db.execute(
                        "UPDATE app_pages SET opened=0 WHERE app=?1",
                        [id.to_string()],
                    )? == 1,
                )?;
                db.execute(
                    "UPDATE space_home SET app=NULL WHERE app=?1",
                    [id.to_string()],
                )?;
                self.changes.push(Change::App(id));
            }
            AppAction::Mute(id, muted) => {
                found(
                    db.execute(
                        "UPDATE app_pages SET muted=?2 WHERE app=?1",
                        params![id.to_string(), muted],
                    )? == 1,
                )?;
                self.changes.push(Change::App(id));
            }
            AppAction::Reorder(id, to) => {
                let mut ids = db
                    .prepare_cached("SELECT id FROM apps ORDER BY position,id")?
                    .query_map([], |r| parse(r.get(0)?))?
                    .collect::<Result<Vec<ResourceId>>>()?;
                let old = ids
                    .iter()
                    .position(|v| *v == id)
                    .ok_or(DbError::QueryReturnedNoRows)?;
                ids.remove(old);
                ids.insert(to.min(ids.len()), id);
                let mut update =
                    db.prepare_cached("UPDATE apps SET position=?2 WHERE id=?1 AND position<>?2")?;
                for (i, key) in ids.into_iter().enumerate() {
                    if update.execute(params![key.to_string(), i])? != 0 {
                        self.changes.push(Change::App(key));
                    }
                }
            }
            AppAction::Remove(id) => {
                let step = db.query_row(
                    "SELECT a.title,a.url,a.position,p.title,p.url,p.scroll,p.zoom,v.opened,v.muted
                     FROM apps a JOIN app_pages v ON v.app=a.id JOIN pages p ON p.id=v.page
                     WHERE a.id=?1 AND p.anonymous=0",
                    [id.to_string()],
                    |r| {
                        Ok(Also::RemovedApp {
                            app: App {
                                id,
                                title: r.get(0)?,
                                url: r.get(1)?,
                                order: r.get(2)?,
                            },
                            title: r.get(3)?,
                            url: r.get(4)?,
                            scroll: r.get(5)?,
                            zoom: r.get(6)?,
                            open: r.get(7)?,
                            muted: r.get(8)?,
                        })
                    },
                )?;
                self.remember(w, Some(&step))?;
                self.apply(Intent::RemoveApp(id))?;
            }
        }
        Ok(())
    }

    pub(super) fn undo_app(&mut self, w: WorkspaceId, app: ResourceId, card: CardId) -> Result<()> {
        let db = self.db;
        found(db.execute("UPDATE placements SET removed=0,changed=?3 WHERE workspace=?1 AND card=?2 AND removed=3",
            params![w.to_string(),card.to_string(),self.next])?==1)?;
        if contains(db, "SELECT 1 FROM apps WHERE id=?1", app)? {
            self.apply(Intent::RemoveApp(app))?;
        }
        self.changes.push(Change::Card(w, card));
        self.changes.push(Change::Groups(w));
        self.touch(w)
    }

    pub(super) fn keep_answer(&mut self, w: WorkspaceId, card: CardId, kept: bool) -> Result<()> {
        found(self.db.execute("UPDATE placements SET kept=?3 WHERE workspace=?1 AND card=?2 AND removed=0 AND kept<>?3
            AND EXISTS(SELECT 1 FROM cards WHERE id=?2 AND kind ->> '$.Answer' IS NOT NULL)",
            params![w.to_string(),card.to_string(),kept])?==1)?;
        name(self.db, w)?;
        self.changes.push(Change::Groups(w));
        self.touch(w)
    }

    pub(super) fn reorder_rows(
        &mut self,
        w: WorkspaceId,
        ids: &[CardId],
        after: Option<CardId>,
    ) -> Result<()> {
        let db = self.db;
        limit(ids.len() <= MAX_SELECTION)?;
        let selected: std::collections::BTreeSet<_> = ids.iter().copied().collect();
        require(!ids.is_empty() && selected.len() == ids.len())?;
        let rows = outline(db, w)?;
        require(after.is_none_or(|id| !selected.contains(&id) && rows.contains(&id)))?;
        require(rows.iter().filter(|id| selected.contains(id)).count() == ids.len())?;
        let (first, between) = match after {
            Some(_) => reserve(db, w, after, ids.len())?,
            None => {
                let before: i64 = db
                    .prepare_cached("SELECT min(ordinal) FROM placements WHERE workspace=?1")?
                    .query_row([w.to_string()], |r| r.get(0))?;
                (before - APART * ids.len() as i64, APART)
            }
        };
        let mut place = db.prepare_cached(
            "UPDATE placements SET ordinal=?3 WHERE workspace=?1 AND card=?2 AND removed=0",
        )?;
        for (n, id) in ids.iter().enumerate() {
            let at = first + between * n as i64;
            place.execute(params![w.to_string(), id.to_string(), at])?;
        }
        self.changes.push(Change::Groups(w));
        self.touch(w)
    }
}
