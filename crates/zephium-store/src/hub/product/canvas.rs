use super::*;
use std::collections::HashSet;
use zephium_core::spaces::MAX_PROFILE_SPACES;

#[cfg(target_os = "macos")]
fn search_day(ms: i64) -> Option<String> {
    use objc2_foundation::{NSDate, NSDateFormatter, NSString};
    thread_local! {
        static FORMAT: objc2::rc::Retained<NSDateFormatter> = {
            let formatter = NSDateFormatter::new();
            formatter.setLocalizedDateFormatFromTemplate(&NSString::from_str("MMMMd"));
            formatter
        };
    }
    let date = NSDate::dateWithTimeIntervalSince1970(ms as f64 / 1000.);
    Some(FORMAT.with(|format| format.stringFromDate(&date).to_string()))
}

#[cfg(windows)]
fn search_day(ms: i64) -> Option<String> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{FILETIME, SYSTEMTIME},
            Globalization::{GetDateFormatEx, GetLocaleInfoEx, LOCALE_SMONTHDAY},
            System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
    };
    let ticks = u64::try_from(ms.checked_add(11_644_473_600_000)?)
        .ok()?
        .checked_mul(10_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut pattern = [0u16; 128];
    let mut text = [0u16; 128];
    // SAFETY: the buffers live through both calls. The locale format
    // includes its terminator on success. Null selects the user's locale.
    let len = unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        if GetLocaleInfoEx(PCWSTR::null(), LOCALE_SMONTHDAY, Some(&mut pattern)) == 0 {
            return None;
        }
        GetDateFormatEx(
            PCWSTR::null(),
            Default::default(),
            Some(&local),
            PCWSTR(pattern.as_ptr()),
            Some(&mut text),
            PCWSTR::null(),
        )
    };
    String::from_utf16(text.get(..usize::try_from(len - 1).ok()?)?).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn search_day(_: i64) -> Option<String> {
    None
}

fn workspace_row(r: &Row<'_>) -> Result<Workspace> {
    let hint = r
        .get::<_, Option<String>>(8)?
        .map(|s| -> Result<_> {
            let (kind, title, created, url): (CardKind, String, Option<i64>, Option<String>) =
                decode(&s)?;
            if let Some(ms) = created {
                return Ok(search_day(ms).map_or_else(
                    || "Searches".into(),
                    |day| format!("Searches, {day}").into(),
                ));
            }
            let title = named(&kind, title);
            Ok(home::hint(kind, home::own_title(&title, url.as_deref())).into())
        })
        .transpose()?;
    let page = r.get::<_, Option<String>>(9)?;
    let site = page
        .as_deref()
        .and_then(|v| url::Url::parse(v).ok())
        .and_then(|url| {
            url.host_str()
                .map(|name| name.strip_prefix("www.").unwrap_or(name).to_owned())
        });
    Ok(Workspace {
        site,
        page,
        pages: decode::<Vec<String>>(r.get_ref(10)?.as_str()?)?
            .into_iter()
            .map(Into::into)
            .collect(),
        found: r.get::<_, Option<String>>(11)?.map(parse).transpose()?,
        hint,
        id: parse(r.get(0)?)?,
        space: parse(r.get(1)?)?,
        name: r.get(2)?,
        day: r.get::<_, Option<String>>(3)?.map(parse).transpose()?,
        camera: decode(r.get_ref(4)?.as_str()?)?,
        opened_ms: r.get(5)?,
        seen: r.get(6)?,
        changed: r.get(7)?,
    })
}
fn workspaces() -> String {
    format!(
        "SELECT w.id,w.space_id,w.name,w.day,w.camera,nullif(w.opened_ms,0),w.seen,w.changed,
        CASE WHEN w.day IS NULL AND w.name='' THEN (
            SELECT json_array(json(c.kind),c.title,
                CASE WHEN c.kind ->> '$.Search' IS NOT NULL AND EXISTS (
                    SELECT 1 FROM placements other JOIN cards result ON result.id=other.card
                    WHERE other.workspace=w.id AND other.removed=0
                      AND result.kind ->> '$.Search' IS NOT NULL
                      AND trim(result.title)<>trim(c.title) COLLATE NOCASE
                ) AND NOT EXISTS (
                    SELECT 1 FROM placements p JOIN cards c ON c.id=p.card
                    WHERE p.workspace=w.id AND p.removed=0 AND {0}
                ) THEN w.created_ms END,u.url)
            FROM placements p JOIN cards c ON c.id=p.card
            LEFT JOIN pages u ON u.id=c.kind ->> '$.Page'
            WHERE p.workspace=w.id AND p.removed=0
            ORDER BY {1} DESC,({0}) DESC,{2},p.ordinal,c.id LIMIT 1
        ) END, (SELECT u.url FROM placements p JOIN cards c ON c.id=p.card
           JOIN pages u ON u.id=c.kind ->> '$.Page'
           WHERE p.workspace=w.id AND p.removed=0 AND p.kept=1 AND u.anonymous=0
           ORDER BY p.ordinal,c.id LIMIT 1),
        (SELECT json_group_array(title) FROM (
           SELECT trim(c.title) title FROM placements p JOIN cards c ON c.id=p.card
           JOIN pages u ON u.id=c.kind ->> '$.Page'
           WHERE p.workspace=w.id AND p.removed=0 AND p.kept=1 AND u.anonymous=0
             AND trim(c.title)<>''
           ORDER BY p.ordinal,c.id LIMIT 4)),
        (SELECT f.card FROM placements p JOIN found_pictures f ON f.card=p.card AND f.nth=0
           JOIN cards c ON c.id=p.card
           WHERE p.workspace=w.id AND p.removed=0
           ORDER BY trim(c.title)<>'' AND instr(lower(w.name),lower(trim(c.title)))>0 DESC,
             p.ordinal,f.card LIMIT 1)
        FROM live_workspaces w",
        home::KEPT,
        home::BEGAN,
        home::TALKED
    )
}

pub(super) fn workspace(
    db: &Connection,
    id: WorkspaceId,
    space: Option<SpaceId>,
) -> Result<Workspace> {
    let w = db.query_row(
        &format!("{} WHERE w.id=?1", workspaces()),
        [id.to_string()],
        workspace_row,
    )?;
    found(space.is_none_or(|s| s == w.space))?;
    Ok(w)
}

pub(super) fn find(db: &Connection, q: &str) -> Result<Vec<Workspace>> {
    require(bounded(q, 2048))?;
    db.prepare_cached(&format!(
        "{} WHERE instr(lower(name),lower(?1)) OR instr(day,?1)
        OR EXISTS(SELECT 1 FROM placements p JOIN cards c ON p.card=c.id
          LEFT JOIN pages u ON u.id=json_extract(c.kind,'$.Page')
          WHERE p.workspace=w.id AND p.removed=0 AND
          (instr(lower(c.title),lower(?1)) OR instr(lower(u.url),lower(?1))))
        ORDER BY opened_ms DESC,day DESC,id LIMIT 200",
        workspaces()
    ))?
    .query_map([q], workspace_row)?
    .collect()
}

pub(super) fn snapshot(db: &Connection, scope: Scope, today: Date) -> Result<Snapshot> {
    let spaces = db
        .prepare_cached(
            "SELECT id,name,look,position,context FROM spaces WHERE removed=0 ORDER BY position,id",
        )?
        .query_map([], |r| {
            Ok(Space {
                id: parse(r.get(0)?)?,
                name: r.get(1)?,
                look: decode(r.get_ref(2)?.as_str()?)?,
                order: r.get(3)?,
                context: r.get(4)?,
            })
        })?
        .collect::<Result<_>>()?;
    let apps = db
        .prepare_cached("SELECT id,title,url,position FROM apps ORDER BY position,id")?
        .query_map([], |r| {
            Ok(App {
                id: parse(r.get(0)?)?,
                title: r.get(1)?,
                url: r.get(2)?,
                order: r.get(3)?,
            })
        })?
        .collect::<Result<_>>()?;
    let active = db
        .prepare_cached(&format!(
            "{} WHERE archived=0 AND space_id=?2 AND (day=?1 OR day IS NULL)
        ORDER BY day IS NULL,sort_order,id",
            workspaces()
        ))?
        .query_map(
            params![today.to_string(), scope.space.to_string()],
            workspace_row,
        )?
        .collect::<Result<_>>()?;
    let canvas = scope.workspace.map(|id| load_canvas(db, id)).transpose()?;
    Ok(Snapshot {
        profile: scope.profile,
        revision: revision(db, scope.profile)?,
        spaces,
        active,
        removed_space: db
            .prepare_cached(
                "SELECT id,removed,name FROM spaces WHERE removed>0 ORDER BY removed DESC LIMIT 1",
            )?
            .query_row([], |r| Ok((parse(r.get(0)?)?, r.get(1)?, r.get(2)?)))
            .optional()?,
        removed_workspace: db
            .prepare_cached(
                "SELECT id FROM workspaces
                 WHERE space_id=?1 AND day IS NULL AND removed>0 AND archived=0
                 ORDER BY removed DESC LIMIT 1",
            )?
            .query_row([scope.space.to_string()], |r| parse(r.get(0)?))
            .optional()?,
        apps,
        home: Box::new(home::load(db, scope.space)?),
        canvas,
    })
}

/// Names of notes were once kept with the signs of their first line.
pub(super) fn named(kind: &CardKind, title: String) -> String {
    match kind {
        CardKind::Note(_) => zephium_core::notes::name(&title),
        _ => title,
    }
}

const CARDS: &str =
    "SELECT c.id,c.kind,c.title,c.origin,p.grouping,p.bounds,p.personal,p.opened,p.changed
    FROM placements p JOIN cards c ON c.id=p.card WHERE p.workspace=?1 AND p.removed=0";

fn card_row(r: &Row<'_>) -> Result<Card> {
    let kind = decode(r.get_ref(1)?.as_str()?)?;
    Ok(Card {
        id: parse(r.get(0)?)?,
        title: named(&kind, r.get(2)?),
        kind,
        origin: decode(r.get_ref(3)?.as_str()?)?,
        group: parse(r.get(4)?)?,
        bounds: decode(r.get_ref(5)?.as_str()?)?,
        placed_by: if r.get(6)? {
            PlacedBy::Person
        } else {
            PlacedBy::System
        },
        open: r.get(7)?,
        changed: r.get(8)?,
    })
}

pub(super) fn card(db: &Connection, w: WorkspaceId, id: CardId) -> Result<Option<Card>> {
    db.prepare_cached(&format!("{CARDS} AND p.card=?2"))?
        .query_row(params![w.to_string(), id.to_string()], card_row)
        .optional()
}

pub(super) fn load_canvas(db: &Connection, id: WorkspaceId) -> Result<Canvas> {
    let workspace = workspace(db, id, None)?;
    let key = id.to_string();
    let mut pages = std::collections::BTreeMap::new();
    let mut outline = Vec::new();
    let mut cards = Vec::new();
    let mut stmt = db.prepare_cached(&format!(
        "SELECT c.id,c.kind,c.title,c.origin,p.grouping,p.bounds,p.personal,p.opened,p.changed,
        u.url,u.scroll,u.zoom,u.anonymous,u.local_pdf,({} OR {})
        FROM placements p JOIN cards c ON c.id=p.card
        LEFT JOIN pages u ON u.id=c.kind ->> '$.Page'
        WHERE p.workspace=?1 AND p.removed=0 ORDER BY p.ordinal,c.id",
        home::KEPT,
        home::RUN
    ))?;
    let mut rows = stmt.query([&key])?;
    while let Some(row) = rows.next()? {
        let c = card_row(row)?;
        if matches!(c.kind, CardKind::Page(_)) {
            pages.insert(c.id, home::page(row, 9)?);
        }
        if row.get(14)? {
            outline.push(c.id);
        }
        cards.push(c);
    }
    cards.sort_unstable_by_key(|c| (c.bounds.y, c.bounds.x, c.id));
    let groups=db.prepare_cached("SELECT id,name FROM card_groups g WHERE workspace=?1 AND EXISTS
        (SELECT 1 FROM placements WHERE workspace=g.workspace AND grouping=g.id AND removed=0) ORDER BY id")?
        .query_map([&key],|r|Ok(Group{id:parse(r.get(0)?)?,name:r.get(1)?}))?.collect::<Result<_>>()?;
    let used = db
        .prepare_cached("SELECT row,at FROM rows_used WHERE workspace=?1")?
        .query_map([&key], |r| Ok((parse(r.get(0)?)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    let connections=db.prepare_cached("SELECT source,target FROM placements a CROSS JOIN connections ON a.card=source
        CROSS JOIN placements b ON b.card=target WHERE a.workspace=?1 AND b.workspace=?1 AND a.removed=0 AND b.removed=0")?
        .query_map([&key],|r|Ok((parse(r.get(0)?)?,parse(r.get(1)?)?)))?.collect::<Result<_>>()?;
    let removed_since_open=db.prepare_cached("SELECT card FROM placements WHERE workspace=?1 AND removed<>0 AND changed>?2 ORDER BY changed,card")?
        .query_map(params![key,workspace.seen],|r|parse(r.get(0)?))?.collect::<Result<_>>()?;
    let tasks_changed_since_open = db
        .prepare_cached(
            "SELECT id FROM runs WHERE changed>?2 AND json_extract(context,'$.workspace')=?1
             AND context ->> '$.aside' IS NULL
         UNION ALL SELECT id FROM user_resources WHERE kind='task' AND task_changed>?2
             AND json_extract(task_context,'$.workspace')=?1 AND trashed=0 ORDER BY id",
        )?
        .query_map(params![key, workspace.seen], |r| parse(r.get(0)?))?
        .collect::<Result<_>>()?;
    Ok(Canvas {
        pages,
        outline,
        tasks_changed_since_open,
        workspace,
        cards,
        groups,
        used,
        connections,
        removed_since_open,
    })
}

pub(super) fn group(db: &Connection, w: WorkspaceId, id: GroupId, name: &str) -> Result<()> {
    db.execute(
        "INSERT INTO card_groups VALUES(?1,?2,?3) ON CONFLICT DO NOTHING",
        params![w.to_string(), id.to_string(), name],
    )?;
    Ok(())
}

pub(super) fn insert(db: &Connection, w: WorkspaceId, c: &Card) -> Result<()> {
    let key = c.id.to_string();
    db.execute(
        "INSERT INTO cards(id,kind,title,origin) VALUES(?1,?2,?3,?4)",
        params![key, json(&c.kind)?, c.title, json(&c.origin)?],
    )?;
    db.execute("INSERT INTO placements(workspace,card,grouping,bounds,personal,opened,changed) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![w.to_string(),key,c.group.to_string(),json(&c.bounds)?,c.placed_by==PlacedBy::Person,c.open,c.changed])?;
    Ok(())
}

/// How large a page lies on a canvas until somebody changes it.
pub(super) const PAGE: (u16, u16) = (1040, 760);
/// Between the cards of one group.
const BESIDE: i32 = 32;

/// Where the next card of a group begins: beside the others, or under
/// everything that is there.
pub(super) fn corner(db: &Connection, w: WorkspaceId, group: GroupId) -> Result<(i32, i32)> {
    db.query_row(
        "SELECT coalesce(max(json_extract(bounds,'$.x')+json_extract(bounds,'$.width')) FILTER (WHERE grouping=?2)+?3,0),
            coalesce(min(json_extract(bounds,'$.y')) FILTER (WHERE grouping=?2),max(json_extract(bounds,'$.y')+json_extract(bounds,'$.height'))+48,0)
            FROM placements WHERE workspace=?1 AND removed=0",
        params![w.to_string(), group.to_string(), BESIDE],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

/// A pause as long as this ends what somebody does in one go.
const GO: i64 = 30 * 60 * 1000;

/// The subject that pages opened by their address go into. What is opened in
/// one go is one subject: page after page, with no search, question or long
/// pause between them. A subject that began with one of those is only gone on
/// with by another page of a site it has already.
fn goes_on(db: &Connection, w: WorkspaceId, now: i64, content: &Open) -> Result<Option<GroupId>> {
    fn sites(content: &Open) -> Option<Vec<String>> {
        match content {
            Open::Page { url, .. } => Some(vec![site(url)?]),
            Open::Batch(all) => {
                let sites = all.iter().map(|(one, at)| match at {
                    None => sites(one),
                    Some(_) => None,
                });
                Some(sites.collect::<Option<Vec<_>>>()?.concat())
            }
            _ => None,
        }
    }
    fn site(url: &str) -> Option<String> {
        let url = url::Url::parse(url).ok()?;
        let host = url.host_str()?;
        Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
    }
    let Some(sites) = sites(content) else {
        return Ok(None);
    };
    let last: Option<(CardId, GroupId)> = db
        .prepare_cached(
            "SELECT card,grouping FROM placements WHERE workspace=?1 AND removed=0
             ORDER BY card DESC LIMIT 1",
        )?
        .query_row([w.to_string()], |r| {
            Ok((parse(r.get(0)?)?, parse(r.get(1)?)?))
        })
        .optional()?;
    let made = |card: CardId| {
        let bytes = card.bytes();
        bytes[..6].iter().fold(0, |ms, b| ms << 8 | i64::from(*b))
    };
    let last = last.filter(|(card, _)| (0..=GO).contains(&(now - made(*card))));
    let Some((_, group)) = last else {
        return Ok(None);
    };
    let mut read = db.prepare_cached(
        "SELECT u.url,c.origin='\"Field\"',p.kept FROM placements p JOIN cards c ON c.id=p.card
         LEFT JOIN pages u ON u.id=json_extract(c.kind,'$.Page')
         WHERE p.workspace=?1 AND p.grouping=?2 AND p.removed=0 ORDER BY p.card",
    )?;
    let of = read
        .query_map([w.to_string(), group.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<Vec<(Option<String>, bool, bool)>>>()?;
    let by_address = matches!(of.first(), Some((Some(_), true, _)));
    let own = of.iter().filter(|(.., kept)| *kept);
    let own: Vec<_> = own.filter_map(|(url, ..)| site(url.as_deref()?)).collect();
    let known = |site: &String| own.contains(site);
    Ok((by_address || sites.iter().any(known)).then_some(group))
}

/// Cards that come together lie beside each other, and more than four in rows
/// that a wide window can show.
pub(super) struct Rows {
    left: i32,
    at: (i32, i32),
    high: i32,
    across: usize,
    placed: usize,
}

impl Rows {
    pub fn new(corner: (i32, i32), count: usize) -> Self {
        Self {
            left: corner.0,
            at: corner,
            high: 0,
            across: match count {
                ..=4 => 4,
                5..=8 => count.div_ceil(2),
                _ => ((count as f64 * 1.6).sqrt().ceil() as usize).max(4),
            },
            placed: 0,
        }
    }

    pub fn next(&mut self, (width, height): (u16, u16)) -> Bounds {
        if self.placed > 0 && self.placed.is_multiple_of(self.across) {
            self.at = (self.left, self.at.1.saturating_add(self.high + BESIDE));
            self.high = 0;
        }
        self.placed += 1;
        let (x, y) = self.at;
        self.past(Bounds {
            x,
            y,
            width,
            height,
        })
    }

    /// The next card goes to the right of this one.
    pub fn past(&mut self, bounds: Bounds) -> Bounds {
        let right = bounds.x.saturating_add(i32::from(bounds.width) + BESIDE);
        self.at.0 = self.at.0.max(right);
        self.high = self.high.max(i32::from(bounds.height));
        bounds
    }
}

pub(super) fn check_cards(db: &Connection, w: WorkspaceId, ids: &[CardId]) -> Result<()> {
    limit(ids.len() <= MAX_SELECTION)?;
    let mut seen = HashSet::new();
    let mut exists =
        db.prepare_cached("SELECT 1 FROM placements WHERE workspace=?1 AND card=?2 AND removed=0")?;
    for id in ids {
        require(seen.insert(*id))?;
        found(exists.exists(params![w.to_string(), id.to_string()])?)?;
    }
    Ok(())
}

pub(super) fn create(
    db: &Connection,
    space: SpaceId,
    name: &str,
    day: Option<Date>,
    now: i64,
) -> Result<WorkspaceId> {
    found(contains(
        db,
        "SELECT 1 FROM spaces WHERE id=?1 AND removed=0",
        space,
    )?)?;
    require(day.is_some() || name.is_empty() || bounded(name, 1024))?;
    if day.is_none()
        && name.is_empty()
        && let Some(id) = db
            .prepare_cached(
                "SELECT w.id FROM live_workspaces w WHERE w.space_id=?1 AND w.archived=0
            AND w.day IS NULL AND w.name=''
            AND NOT EXISTS (SELECT 1 FROM placements p WHERE p.workspace=w.id AND p.removed=0)
            ORDER BY w.opened_ms DESC,w.id LIMIT 1",
            )?
            .query_row([space.to_string()], |r| parse(r.get(0)?))
            .optional()?
    {
        return Ok(id);
    }
    let id = WorkspaceId::generate();
    db.execute(
        "INSERT INTO workspaces(id,space_id,name,day,created_ms) VALUES(?1,?2,?3,?4,?5)",
        params![
            id.to_string(),
            space.to_string(),
            name,
            day.map(|d| d.to_string()),
            now
        ],
    )?;
    if day.is_none() {
        // What was begun last stands first, until the person puts it elsewhere.
        db.execute("UPDATE workspaces SET sort_order=(SELECT coalesce(min(sort_order),0)-1 FROM workspaces WHERE space_id=?2) WHERE id=?1",params![id.to_string(),space.to_string()])?;
    }
    Ok(id)
}

impl Edit<'_> {
    pub(super) fn touch(&mut self, w: WorkspaceId) -> Result<()> {
        self.db.execute(
            "UPDATE workspaces SET changed=?2 WHERE id=?1",
            params![w.to_string(), self.next],
        )?;
        self.changes.push(Change::Workspace(w));
        Ok(())
    }

    fn today(&mut self) -> Result<()> {
        let db = self.db;
        let day = self.today.to_string();
        let existing = db
            .query_row(
                "SELECT id FROM live_workspaces WHERE archived=0 AND day=?1 AND space_id=?2",
                params![day, self.scope.space.to_string()],
                |r| parse(r.get(0)?),
            )
            .optional()?;
        if let Some(id) = existing {
            self.workspace = Some(id);
            return Ok(());
        }
        let prior: Option<(String, SpaceId)> = db
            .query_row(
                "SELECT id,space_id FROM live_workspaces WHERE archived=0 AND day<?1 AND space_id=?2 ORDER BY day DESC LIMIT 1",
                params![day,self.scope.space.to_string()],
                |r| Ok((r.get(0)?, parse(r.get(1)?)?)),
            )
            .optional()?;
        let space = prior.as_ref().map_or(self.scope.space, |(_, space)| *space);
        let w = create(db, space, "", Some(self.today), self.now)?;
        self.workspace = Some(w);
        if let Some((old, _)) = prior {
            // Historical canvases keep their own geometry. Only live references carry over.
            let key = w.to_string();
            let ids=db.prepare_cached(
                "SELECT id,context FROM task_index WHERE state IN ('running','needs_you','waiting')
                 AND json_extract(context,'$.workspace')=?1")?
                .query_map([&old],|r|Ok((parse(r.get(0)?)?,decode::<TaskContext>(r.get_ref(1)?.as_str()?)?)))?
                .collect::<Result<Vec<(ResourceId,TaskContext)>>>()?;
            let mut carried = HashSet::new();
            for (id, ctx) in ids {
                for card in ctx.cards {
                    if !carried.insert(card) {
                        continue;
                    }
                    db.execute("INSERT OR IGNORE INTO card_groups SELECT ?2,id,name FROM card_groups WHERE workspace=?1 AND id=
                        (SELECT grouping FROM placements WHERE workspace=?1 AND card=?3 AND removed=0)",params![old,key,card.to_string()])?;
                    db.execute(
                        "INSERT INTO placements SELECT ?2,card,grouping,bounds,personal,opened,0,?4,ordinal,kept
                        FROM placements WHERE workspace=?1 AND card=?3 AND removed=0",
                        params![old, key, card.to_string(), self.next],
                    )?;
                }
                self.rehome(id, w)?;
            }
        }
        self.touch(w)
    }

    pub(super) fn open(&mut self, content: Open, origin: Origin) -> Result<()> {
        self.open_sized(content, origin, (NOTE_WIDE, 220))
    }

    pub(super) fn open_sized(
        &mut self,
        content: Open,
        origin: Origin,
        note: (u16, u16),
    ) -> Result<()> {
        let db = self.db;
        let w = self.current()?;
        let key = w.to_string();
        let group_id = if let Some(source) = origin.parent() {
            let (g,k):(GroupId,CardKind)=db.query_row("SELECT grouping,kind FROM placements JOIN cards ON id=card WHERE workspace=?1 AND card=?2 AND removed=0",
                params![key,source.to_string()],|r|Ok((parse(r.get(0)?)?,decode(r.get_ref(1)?.as_str()?)?)))?;
            require(origin.accepts(&k))?;
            g
        } else {
            require(!matches!(origin, Origin::App(_)))?;
            let goes_on = match origin {
                Origin::Field => goes_on(db, w, self.now, &content)?,
                _ => None,
            };
            goes_on.unwrap_or_else(GroupId::generate)
        };
        let batch = match content {
            Open::Batch(batch) => batch,
            one => vec![(one, None)],
        };
        require(!batch.is_empty())?;
        limit(batch.len() <= MAX_SELECTION)?;
        let mut rows = Rows::new(corner(db, w, group_id)?, batch.len());
        let (first, between) = home::reserve(db, w, origin.parent(), batch.len())?;
        for (at, (content, position)) in batch.into_iter().enumerate() {
            let ordinal = first + between * at as i64;
            let (kind, title) = match content {
                Open::Batch(_) => return Err(DbError::InvalidQuery),
                Open::Page { .. } | Open::Extension { .. } => {
                    let (url, title, own) = match content {
                        Open::Extension { url, title } => {
                            require(zephium_core::navigation::extension_page(&url).is_some())?;
                            (url, title, true)
                        }
                        Open::Page { url, title } => {
                            require(valid_url(&url))?;
                            (url, title, false)
                        }
                        _ => return Err(DbError::InvalidQuery),
                    };
                    require(text(&title, 4096))?;
                    let id = ItemId::generate();
                    db.execute(
                        "INSERT INTO pages(id,url,title,anonymous) VALUES(?1,?2,?3,?4)",
                        params![
                            id.to_string(),
                            url,
                            title,
                            !own && matches!(
                                origin,
                                Origin::Agent(_) | Origin::Card(_) | Origin::External
                            )
                        ],
                    )?;
                    (
                        CardKind::Page(id),
                        if title.is_empty() {
                            url::Url::parse(&url)
                                .ok()
                                .and_then(|u| u.host_str().map(str::to_owned))
                                .unwrap_or(url)
                        } else {
                            title
                        },
                    )
                }
                Open::Picture { url, title, bytes } => {
                    use zephium_core::resources::{MediaOrigin, ResourceContent, ResourceDraft};
                    require(
                        matches!(origin, Origin::Search(_) | Origin::Result(..))
                            && valid_url(&url)
                            && bounded(&title, 4096),
                    )?;
                    let source = MediaOrigin::Fetched {
                        url,
                        observed_at: self.today.to_string(),
                    };
                    let asset = crate::admit_media(&bytes, &title, source)
                        .map_err(|_| DbError::InvalidQuery)?;
                    self.media
                        .put(self.scope.profile, &asset.digest, &bytes)
                        .map_err(|e| DbError::ToSqlConversionFailure(Box::new(e)))?;
                    let id = self.create_resource(ResourceDraft {
                        title: asset.name.clone(),
                        content: ResourceContent::Media { asset },
                        related: vec![],
                        pinned: true,
                    })?;
                    (CardKind::Image(id), title)
                }
                Open::Search(query) => {
                    require(bounded(&query, 2048))?;
                    let id = SearchId::generate();
                    db.execute(
                        "INSERT INTO searches(id,query,asked_ms) VALUES(?1,?2,?3)",
                        params![id.to_string(), query, self.now],
                    )?;
                    (CardKind::Search(id), query)
                }
                Open::Note { profile, id, title } => {
                    require(profile == self.scope.profile && bounded(&title, 1024))?;
                    (CardKind::Note(id), title)
                }
                Open::Reference { kind, title } => {
                    require(bounded(&title, 4096))?;
                    validate_reference(db, self.scope.space, &kind)?;
                    (kind, title)
                }
            };
            group(db, w, group_id, "")?;
            let id = CardId::generate();
            let size = match &kind {
                CardKind::Page(_) => PAGE,
                CardKind::Search(_) => (376, 216),
                CardKind::Note(_) => note,
                CardKind::File(_) => (260, 76),
                CardKind::Image(_) => (320, 240),
                _ => (360, 240),
            };
            let bounds = match position {
                Some(bounds) => rows.past(bounds),
                None => rows.next(size),
            };
            require(bounds.valid())?;
            let kept = matches!(kind, CardKind::Page(_) | CardKind::Answer(_))
                && !matches!(origin, Origin::Agent(_) | Origin::Card(_));
            insert(
                db,
                w,
                &Card {
                    id,
                    kind,
                    title,
                    origin,
                    group: group_id,
                    bounds,
                    placed_by: if position.is_some() {
                        PlacedBy::Person
                    } else {
                        PlacedBy::System
                    },
                    open: false,
                    changed: self.next,
                },
            )?;
            db.execute(
                "UPDATE placements SET ordinal=?3,kept=?4 WHERE workspace=?1 AND card=?2",
                params![key, id.to_string(), ordinal, kept],
            )?;
            self.changes.push(Change::Card(w, id));
            db.execute(
                "INSERT INTO opened_cards VALUES(?1,?2,?3)",
                params![self.next, key, id.to_string()],
            )?;
        }
        // Only what is still being looked for asks when its card was opened.
        db.execute(
            "DELETE FROM opened_cards WHERE revision<?1-4096",
            [self.next],
        )?;
        home::name(db, w)?;
        self.touch(w)
    }

    pub(super) fn move_cards(&mut self, ids: Vec<CardId>, to: Destination) -> Result<()> {
        let db = self.db;
        let src = self.current()?;
        require(!ids.is_empty())?;
        check_cards(db, src, &ids)?;
        let dst = match to {
            Destination::Existing(id) => {
                workspace(db, id, None)?;
                id
            }
            Destination::New { space, name } => create(db, space, &name, None, self.now)?,
        };
        require(src != dst)?;
        let destination = workspace(db, dst, None)?.space;
        if destination != self.scope.space {
            for id in &ids {
                match card(db, src, *id)?.map(|c| c.kind) {
                    Some(CardKind::Image(picture) | CardKind::File(picture)) => {
                        workflows::check_picture(db, destination, picture)?
                    }
                    Some(CardKind::Task(_) | CardKind::Piece(_) | CardKind::WorkflowBoard(_)) => {
                        return Err(DbError::InvalidQuery)
                    }
                    _ => {}
                }
            }
        }
        self.workspace = Some(dst);
        for id in ids {
            let args = params![src.to_string(), dst.to_string(), id.to_string()];
            db.execute("INSERT OR IGNORE INTO card_groups SELECT ?2,id,name FROM card_groups WHERE workspace=?1 AND id=
                (SELECT grouping FROM placements WHERE workspace=?1 AND card=?3)",args)?;
            // Where it was before, it keeps what it had there until now.
            db.execute(
                "INSERT INTO placements
                 SELECT ?2,card,grouping,bounds,personal,0,0,?4,(SELECT coalesce(max(ordinal),0)+?5
                    FROM placements WHERE workspace=?2),kept
                 FROM placements WHERE workspace=?1 AND card=?3
                 ON CONFLICT(workspace,card) DO UPDATE SET grouping=excluded.grouping,
                    bounds=excluded.bounds,personal=excluded.personal,opened=0,removed=0,
                    changed=excluded.changed,ordinal=excluded.ordinal,kept=excluded.kept
                 WHERE placements.removed<>0",
                params![
                    src.to_string(),
                    dst.to_string(),
                    id.to_string(),
                    self.next,
                    home::APART
                ],
            )?;
            db.execute(
                "UPDATE placements SET removed=2,changed=?3 WHERE workspace=?1 AND card=?2",
                params![src.to_string(), id.to_string(), self.next],
            )?;
            self.changes.push(Change::Card(src, id));
            self.changes.push(Change::Card(dst, id));
        }
        self.bring_tasks(src, dst)?;
        home::name(db, dst)?;
        self.touch(src)?;
        self.touch(dst)
    }

    fn gather(&mut self, rows: Vec<(WorkspaceId, GroupId)>, name: String) -> Result<()> {
        require(!rows.is_empty() && rows.len() <= 400 && !name.is_empty())?;
        let here = self.scope;
        for (day, _) in &rows {
            found(workspace(self.db, *day, None)?.space == here.space)?;
        }
        let into = create(self.db, here.space, &name, None, self.now)?;
        let mut took = false;
        for (day, row) in rows {
            let cards = self
                .db
                .prepare_cached(
                    "SELECT card FROM placements WHERE workspace=?1 AND grouping=?2 AND removed=0
                     ORDER BY ordinal,card",
                )?
                .query_map(params![day.to_string(), row.to_string()], |r| {
                    parse(r.get(0)?)
                })?
                .collect::<Result<Vec<_>>>()?;
            // One that was closed since is no reason to leave the others.
            if cards.is_empty() {
                continue;
            }
            self.scope.workspace = Some(day);
            self.move_cards(cards, Destination::Existing(into))?;
            self.remember(day, Some(&steps::Also::Gathered(into)))?;
            took = true;
        }
        self.scope = here;
        found(took)?;
        self.remember(into, Some(&steps::Also::Gathered(into)))
    }

    /// A task follows a selection when all the cards it carries moved together.
    pub(super) fn bring_tasks(&mut self, src: WorkspaceId, dst: WorkspaceId) -> Result<()> {
        let mut attached=self.db.prepare_cached("SELECT id FROM task_index t
            WHERE json_extract(context,'$.workspace')=?1 AND json_array_length(context,'$.cards')>0
            AND NOT EXISTS(SELECT 1 FROM json_each(t.context,'$.cards') j WHERE NOT EXISTS(
                SELECT 1 FROM placements p WHERE p.workspace=?2 AND p.card=j.value AND p.changed=?3 AND removed=0))")?;
        for task in attached
            .query_map(params![src.to_string(), dst.to_string(), self.next], |r| {
                parse(r.get(0)?)
            })?
            .collect::<Result<Vec<_>>>()?
        {
            self.rehome(task, dst)?;
        }
        Ok(())
    }

    pub(super) fn canvas(&mut self, intent: Intent) -> Result<()> {
        let db = self.db;
        match intent {
            Intent::SaveSpace(s) => {
                require(
                    s.id == self.scope.space
                        && bounded(&s.name, 1024)
                        && s.look.valid()
                        && text(&s.context, 4000),
                )?;
                let existed = contains(db, "SELECT 1 FROM spaces WHERE id=?1 AND removed=0", s.id)?;
                limit(
                    existed
                        || db.query_row(
                            "SELECT count(*) FROM spaces WHERE removed=0",
                            [],
                            |r| r.get::<_, usize>(0),
                        )? < MAX_PROFILE_SPACES,
                )?;
                found(!contains(
                    db,
                    "SELECT 1 FROM spaces WHERE id=?1 AND removed<>0",
                    s.id,
                )?)?;
                db.execute("INSERT INTO spaces(id,name,position,look,context) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,position=excluded.position,look=excluded.look,context=excluded.context",
                    params![s.id.to_string(),s.name,s.order,json(&s.look)?,s.context])?;
                self.changes.push(Change::Space(s.id));
                if !existed {
                    self.today()?;
                }
            }
            Intent::SaveApp(a) => {
                require(valid_url(&a.url) && bounded(&a.title, 1024))?;
                db.execute("INSERT INTO apps VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET title=excluded.title,url=excluded.url,position=excluded.position",
                    params![a.id.to_string(),a.title,a.url,a.order])?;
                home::ensure_page(db, &a)?;
                self.changes.push(Change::App(a.id));
            }
            Intent::RemoveApp(id) => {
                home::remove(db, id)?;
                self.changes.push(Change::App(id));
            }
            Intent::Today => return self.today(),
            Intent::CreateWorkspace(name) => {
                let id = create(db, self.scope.space, &name, None, self.now)?;
                self.workspace = Some(id);
                self.touch(id)?;
            }
            Intent::Open { content, origin } => return self.open(content, origin),
            Intent::Move { cards, to } => return self.move_cards(cards, to),
            Intent::Gather { rows, name } => return self.gather(rows, name),
            other => return self.edit_canvas(other),
        }
        Ok(())
    }

    pub(super) fn refresh(&mut self, id: CardId) -> Result<()> {
        let mut update = self.db.prepare_cached(
            "UPDATE placements SET changed=?2 WHERE card=?1 AND removed=0 RETURNING workspace",
        )?;
        for w in update.query_map(params![id.to_string(), self.next], |r| parse(r.get(0)?))? {
            let w = w?;
            self.changes.push(Change::Card(w, id));
            self.touch(w)?;
        }
        Ok(())
    }

    pub(super) fn clear_front(&mut self, w: WorkspaceId, id: CardId) -> Result<()> {
        self.hide_app(None)?;
        let mut clear=self.db.prepare_cached("UPDATE placements SET opened=0,changed=?3 WHERE workspace=?1 AND card<>?2 AND removed=0 AND opened=1 RETURNING card")?;
        for old in clear.query_map(params![w.to_string(), id.to_string(), self.next], |r| {
            parse(r.get(0)?)
        })? {
            self.changes.push(Change::Card(w, old?));
        }
        Ok(())
    }

    fn edit_canvas(&mut self, intent: Intent) -> Result<()> {
        let w = self.current()?;
        let key = w.to_string();
        let db = self.db;
        match intent {
            Intent::Enter => {
                db.execute(
                    "UPDATE workspaces SET opened_ms=?2,seen=changed WHERE id=?1",
                    params![key, self.now],
                )?;
                self.changes.push(Change::Workspace(w));
                return Ok(());
            }
            Intent::RenameWorkspace(name) => {
                require(bounded(&name, 1024))?;
                found(
                    db.execute(
                        "UPDATE workspaces SET name=?2 WHERE id=?1 AND day IS NULL",
                        params![key, name],
                    )? == 1,
                )?;
            }
            Intent::Camera(camera) => {
                require(camera.is_valid())?;
                db.execute(
                    "UPDATE workspaces SET camera=?2 WHERE id=?1",
                    params![key, json(&camera)?],
                )?;
                if let Some(at) = camera.at {
                    self.looks_at(w, at.card)?;
                }
                self.changes.push(Change::Workspace(w));
                return Ok(());
            }
            Intent::Place { card, bounds, by } => {
                require(bounds.valid())?;
                found(db.execute("UPDATE placements SET bounds=?3,personal=?4,changed=?5 WHERE workspace=?1 AND card=?2 AND removed=0 AND (personal=0 OR ?4)",
                    params![key,card.to_string(),json(&bounds)?,by==PlacedBy::Person,self.next])?==1)?;
                self.changes.push(Change::Card(w, card));
            }
            Intent::PageChanged {
                card: id,
                url,
                title,
            } => {
                require(valid_page(&url) && text(&title, 4096))?;
                if let Some(app) = db
                    .query_row(
                        "SELECT app FROM app_pages WHERE view_id=?1 AND opened=1",
                        [id.to_string()],
                        |r| parse::<ResourceId>(r.get(0)?),
                    )
                    .optional()?
                {
                    db.execute("UPDATE pages SET scroll=CASE WHEN url=?2 THEN scroll ELSE 0 END,url=?2,title=?3 WHERE id=(SELECT page FROM app_pages WHERE app=?1)",params![app.to_string(),url,title])?;
                    self.changes.push(Change::App(app));
                    return Ok(());
                }
                let Some(Card {
                    kind: CardKind::Page(page),
                    ..
                }) = card(db, w, id)?
                else {
                    return Err(DbError::QueryReturnedNoRows);
                };
                found(
                    db.execute(
                        "UPDATE pages SET scroll=CASE WHEN url=?2 THEN scroll ELSE 0 END,
                         url=?2,title=?3 WHERE id=?1 AND local_pdf IS NULL",
                        params![page.to_string(), url, title,],
                    )? == 1,
                )?;
                db.execute(
                    "UPDATE cards SET title=?2 WHERE id=?1",
                    params![id.to_string(), title],
                )?;
                home::name(db, w)?;
                return self.refresh(id);
            }
            Intent::SearchFinished { card: id, results } => {
                let Some(Card {
                    kind: CardKind::Search(search),
                    origin,
                    ..
                }) = card(db, w, id)?
                else {
                    return Err(DbError::QueryReturnedNoRows);
                };
                let body = zephium_core::work::desk::DeskSearchBody::new(results)
                    .map_err(|_| DbError::InvalidQuery)?;
                // Completing the initial read keeps the run's source revision.
                // Later replacements invalidate citations as usual.
                if matches!(origin, Origin::Agent(_))
                    && db.execute(
                        "UPDATE searches SET results=?2 WHERE id=?1 AND results IS NULL",
                        params![search.to_string(), body.as_str()],
                    )? == 1
                {
                    self.changes.push(Change::Card(w, id));
                    return self.touch(w);
                }
                found(
                    db.execute(
                        "UPDATE searches SET results=?2 WHERE id=?1",
                        params![search.to_string(), body.as_str()],
                    )? == 1,
                )?;
                return self.refresh(id);
            }
            Intent::SetOpen(id, open) => {
                if open {
                    self.clear_front(w, id)?;
                }
                found(db.execute("UPDATE placements SET opened=?3,changed=?4 WHERE workspace=?1 AND card=?2 AND removed=0",params![key,id.to_string(),open,self.next])?==1)?;
                self.changes.push(Change::Card(w, id));
            }
            Intent::Remove(id) | Intent::UndoRemove(id) => {
                let remove = matches!(intent, Intent::Remove(_));
                if !remove {
                    limit(
                        db.query_row(
                            "SELECT count(*) FROM placements WHERE workspace=?1 AND removed=0",
                            [&key],
                            |r| r.get::<_, usize>(0),
                        )? < MAX_SELECTION,
                    )?;
                }
                found(db.execute("UPDATE placements SET removed=?3,changed=?4 WHERE workspace=?1 AND card=?2 AND removed=?5",
                    params![key,id.to_string(),remove,self.next,!remove])?==1)?;
                self.changes.push(Change::Card(w, id));
            }
            Intent::Connect {
                from,
                to,
                connected,
            } => {
                check_cards(db, w, &[from, to])?;
                db.execute(
                    if connected {
                        "INSERT INTO connections VALUES(?1,?2)"
                    } else {
                        "DELETE FROM connections WHERE source=?1 AND target=?2"
                    },
                    params![from.to_string(), to.to_string()],
                )?;
                db.execute(
                    "UPDATE placements SET changed=?3 WHERE workspace=?1 AND card=?2",
                    params![key, from.to_string(), self.next],
                )?;
                self.changes.push(Change::Card(w, from));
                self.changes.push(Change::Groups(w));
            }
            Intent::RenameGroup(id, name) => {
                require(bounded(&name, 1024))?;
                found(
                    db.execute(
                        "UPDATE card_groups SET name=?3 WHERE workspace=?1 AND id=?2",
                        params![key, id.to_string(), name],
                    )? == 1,
                )?;
                self.changes.push(Change::Groups(w));
            }
            Intent::Merge { from, into } => {
                require(from != into)?;
                // Both are rows of this workspace, whoever asks.
                let there = "SELECT 1 FROM card_groups WHERE workspace=?1 AND id=?2";
                let mut there = db.prepare_cached(there)?;
                found(there.exists(params![key, into.to_string()])?)?;
                found(db.execute("UPDATE placements SET grouping=?3,changed=?4 WHERE workspace=?1 AND grouping=?2",params![key,from.to_string(),into.to_string(),self.next])?>0)?;
                self.changes.push(Change::Groups(w));
            }
            Intent::Split { cards, name } => {
                require(!cards.is_empty() && bounded(&name, 1024))?;
                check_cards(db, w, &cards)?;
                let id = GroupId::generate();
                group(db, w, id, &name)?;
                for card in cards {
                    db.execute("UPDATE placements SET grouping=?3,changed=?4 WHERE workspace=?1 AND card=?2",params![key,card.to_string(),id.to_string(),self.next])?;
                }
                self.changes.push(Change::Groups(w));
            }
            _ => return Err(DbError::InvalidQuery),
        }
        self.touch(w)
    }
}

fn validate_reference(db: &Connection, space: SpaceId, kind: &CardKind) -> Result<()> {
    use CardKind::*;
    if let Image(id) | File(id) = kind {
        workflows::check_picture(db, space, *id)?;
    }
    found(match kind {
        Calendar=>true,
        Task(id)=>planner::pin(db,space,*id)?.is_some(),
        Note(id)=>contains(db,"SELECT 1 FROM user_resources WHERE id=?1 AND kind='note' AND trashed=0",id)?,
        Image(id)=>contains(db,"SELECT 1 FROM user_resources WHERE id=?1 AND kind='media' AND body ->> '$.content.asset.kind'='image' AND trashed=0",id)?,
        File(id)=>contains(db,"SELECT 1 FROM user_resources WHERE id=?1 AND kind='media' AND trashed=0",id)?,
        Table(id)|Answer(id)=>contains(db,"SELECT 1 FROM user_resources WHERE id=?1 AND kind='object' AND trashed=0",id)?,
        AgentSession(id)=>contains(db,"SELECT 1 FROM agent_sessions WHERE id=?1 UNION ALL SELECT 1 FROM runs WHERE id=?1 AND workflow IS NULL",id)?,
        WorkflowBoard(id)=>db.prepare_cached("SELECT 1 FROM workflows WHERE id=?1 AND space=?2")?.exists(params![id.to_string(),space.to_string()])?,
        Piece(id)=>db.prepare_cached("SELECT 1 FROM workflows,json_each(definition,'$.collects') WHERE value ->> '$.id'=?1 AND space=?2")?.exists(params![id.to_string(),space.to_string()])?,
        Objective(id)=>contains(db,"SELECT 1 FROM works WHERE id=?1",id)?,
        Artifact{work,execution,artifact,..}=>db.prepare_cached("SELECT 1 FROM work_executions,json_each(body,'$.artifacts') WHERE work_id=?1 AND execution_id=?2 AND value ->> '$.id'=?3")?
            .exists(params![work.to_string(),execution.to_string(),artifact.to_string()])?,
        Page(_)|Search(_)=>false,
    })
}

pub(super) fn field(db: &Connection) -> Result<Vec<FieldEntry>> {
    // Recency breaks ties within each family. No database reads on a keystroke.
    let mut entries = Vec::new();
    for row in db
        .prepare_cached("SELECT title,url,id FROM apps ORDER BY position,id LIMIT 1024")?
        .query_map([], |r| {
            Ok(FieldEntry {
                title: r.get(0)?,
                address: r.get(1)?,
                target: FieldTarget::App(parse(r.get(2)?)?),
            })
        })?
    {
        entries.push(row?);
    }
    for row in db.prepare_cached("SELECT coalesce(day,name),space_id,id FROM live_workspaces ORDER BY opened_ms DESC,id LIMIT 2048")?.query_map([],|r|Ok(FieldEntry{
        title:r.get(0)?,address:String::new(),target:FieldTarget::Workspace(parse(r.get(1)?)?,parse(r.get(2)?)?)
    }))? {entries.push(row?);}
    for row in db
        .prepare_cached(
            "SELECT substr(c.title,1,512),CASE WHEN length(CAST(u.url AS BLOB))<=8192 THEN u.url ELSE '' END,w.space_id,w.id,c.id,c.kind
        FROM live_workspaces w JOIN placements p ON p.workspace=w.id JOIN cards c ON p.card=c.id
        LEFT JOIN pages u ON u.id=json_extract(c.kind,'$.Page')
        WHERE p.removed=0 ORDER BY p.opened DESC,w.opened_ms DESC,p.changed DESC,c.id LIMIT 4096",
        )?
        .query_map([], |r| {
            let kind = decode(r.get_ref(5)?.as_str()?)?;
            Ok(FieldEntry {
                title: named(&kind, r.get(0)?),
                address: r.get(1)?,
                target: FieldTarget::Card(parse(r.get(2)?)?, parse(r.get(3)?)?, parse(r.get(4)?)?),
            })
        })?
    {
        entries.push(row?);
    }
    for row in db.prepare_cached("SELECT substr(title,1,512),url FROM history WHERE length(CAST(url AS BLOB))<=2048 ORDER BY visited_at DESC LIMIT 4096")?.query_map([],|r|Ok(FieldEntry{
        title:r.get(0)?,address:r.get(1)?,target:FieldTarget::History
    }))? {entries.push(row?);}
    Ok(entries)
}
