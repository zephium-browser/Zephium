use super::*;
use zephium_core::{github::GithubBadge, projects::ProjectId};

pub(super) fn counts(db: &Connection, today: &str) -> rusqlite::Result<TaskCounts> {
    let open = "kind='task' AND completed=0 AND task_unreadable=0 AND trashed=0";
    let states = "kind='task' AND trashed=0 AND task_unreadable=0";
    let personal = "task_owner IN ('you','both')";
    let sql=format!("SELECT
        (SELECT count(*) FROM user_resources INDEXED BY task_states WHERE {states} AND status='inbox'),
        (SELECT count(*) FROM user_resources INDEXED BY task_person_day WHERE {open} AND {personal} AND day_due=?1),
        (SELECT count(*) FROM user_resources INDEXED BY task_person_day WHERE {open} AND {personal} AND day_due<?1),
        (SELECT count(*) FROM user_resources INDEXED BY task_states WHERE {states} AND status='needs_you'),
        (SELECT count(*) FROM user_resources INDEXED BY task_states WHERE {states} AND status='running'),
        (SELECT count(*) FROM user_resources INDEXED BY task_day WHERE {open} AND day_due>?1)");
    db.prepare_cached(&sql)?.query_row([today], |r| {
        Ok(TaskCounts {
            inbox: r.get(0)?,
            today: r.get(1)?,
            overdue: r.get(2)?,
            needs_you: r.get(3)?,
            running: r.get(4)?,
            upcoming: r.get(5)?,
        })
    })
}
pub(super) fn overview(db: &Connection, today: &str) -> rusqlite::Result<ResourceResponse> {
    Ok(ResourceResponse::TaskOverview {
        projects: projects::summaries(db)?,
        counts: counts(db, today)?,
    })
}

const COLUMNS:&str="u.id,u.revision,u.title,u.status,u.task_owner,u.task_area,p.id,p.title,
    u.task_priority,u.due_date,u.due_time,u.task_deadline,u.task_repeat,u.task_next,u.task_steps_done,u.task_steps,
    g.kind,g.state,u.task_done_by,u.task_completed_at,u.updated_at,u.sort_key,u.task_agent,u.task_has_reminders,u.task_duration,
    ifnull(u.task_pickup_ms<=unixepoch('subsec')*1000,0),u.context_url,u.context_title";
const JOINS:&str="LEFT JOIN projects p ON p.id=u.task_project
    LEFT JOIN github_links g ON g.id=(SELECT id FROM github_links WHERE task=u.id ORDER BY id LIMIT 1)";
fn agent_label(provider: AgentProviderKind, acp_agent: Option<String>) -> AgentLabel {
    let label = match provider {
        AgentProviderKind::Codex => "Codex",
        AgentProviderKind::Claude => "Claude Code",
        AgentProviderKind::Acp => acp_agent.as_deref().unwrap_or("ACP"),
    }
    .into();
    AgentLabel {
        kind: provider,
        label,
        acp_agent,
    }
}
fn task_row(r: &rusqlite::Row) -> rusqlite::Result<TaskRow> {
    let agent: Option<TaskAgent> = r
        .get::<_, Option<String>>(22)?
        .as_deref()
        .map(decode)
        .transpose()?;
    let queued = r.get::<_, bool>(25)?;
    Ok(TaskRow {
        id: parse(r.get(0)?)?,
        revision: r.get::<_, i64>(1)?.to_string(),
        title: r.get(2)?,
        status: parse(r.get(3)?)?,
        owner: parse(r.get(4)?)?,
        area: r.get::<_, Option<String>>(5)?.map(parse).transpose()?,
        project: match r.get::<_, Option<String>>(6)? {
            Some(id) => Some(ProjectRef {
                id: parse(id)?,
                title: r.get(7)?,
            }),
            None => None,
        },
        priority: parse(r.get(8)?)?,
        due_date: r.get::<_, Option<String>>(9)?.map(parse).transpose()?,
        due_time: r.get(10)?,
        deadline: r.get::<_, Option<String>>(11)?.map(parse).transpose()?,
        repeat: r.get(12)?,
        next_action: if queued {
            Some("Starts when an agent is free".into())
        } else {
            r.get(13)?
        },
        steps: (r.get(14)?, r.get(15)?),
        github: match r.get::<_, Option<String>>(16)? {
            Some(k) => Some(GithubBadge {
                kind: parse(k)?,
                state: r.get::<_, Option<String>>(17)?.map(parse).transpose()?,
            }),
            None => None,
        },
        done_by: r.get::<_, Option<String>>(18)?.map(parse).transpose()?,
        completed_at: r.get(19)?,
        updated_at: r.get::<_, i64>(20)?.to_string(),
        sort_key: r.get(21)?,
        agent: agent.map(|a| agent_label(a.provider, a.acp_agent)),
        reminder: r.get::<_, Option<bool>>(23)?.unwrap_or(false),
        duration: r.get(24)?,
        context: match (
            r.get_ref(26)?.as_str_or_null()?,
            r.get_ref(27)?.as_str_or_null()?,
        ) {
            (Some(url), Some(title)) if TaskContext::valid_page(url, title) => Some(TaskContext {
                url: url.to_owned(),
                title: title.to_owned(),
            }),
            _ => None,
        },
        live: queued.then(|| LiveAgent {
            state: AgentPhase::Planning,
            line: String::new(),
            asks: 0,
        }),
    })
}

// The fixed fields, including maximal decimal timestamps and IDs, fit in 512 bytes.
// Charge variable text for worst-case JSON escapes without serializing a second copy.
fn row_byte_bound(row: &TaskRow) -> usize {
    fn text(s: &str) -> usize {
        s.len()
            + s.bytes()
                .map(|b| match b {
                    0..=31 => 5,
                    b'"' | b'\\' => 1,
                    _ => 0,
                })
                .sum::<usize>()
    }
    512 + text(&row.title)
        + row.duration.map_or(0, |minutes| {
            r#","duration":"#.len() + 1 + minutes.checked_ilog10().unwrap_or(0) as usize
        })
        + row
            .context
            .as_ref()
            .map_or(0, |c| 32 + text(&c.title) + text(&c.url))
        + row.sort_key.as_deref().map_or(0, text)
        + row.next_action.as_deref().map_or(0, text)
        + row.completed_at.as_deref().map_or(0, text)
        + row.due_time.as_deref().map_or(0, text)
        + row.project.as_ref().map_or(0, |p| 64 + text(&p.title))
        + row.agent.as_ref().map_or(0, |a| {
            80 + text(&a.label) + a.acp_agent.as_deref().map_or(0, text)
        })
        + usize::from(row.github.is_some()) * 64
        + usize::from(row.live.is_some()) * 64
}

type SqlValue = rusqlite::types::Value;
#[derive(Clone)]
struct Filter {
    sql: String,
    args: Vec<SqlValue>,
}
impl Filter {
    fn new(q: &TaskQuery) -> Self {
        let mut f = Self {
            sql: format!(
                "kind='task' AND task_unreadable=0 AND trashed={}",
                u8::from(q.view == TaskView::Trash)
            ),
            args: vec![],
        };
        if let Some(a) = q.area {
            f.equal("task_area", a.to_string());
        }
        if let Some(p) = q.project {
            f.equal("task_project", p.to_string());
        }
        let search = q.search.trim().to_lowercase();
        if !search.is_empty() {
            let needle = f.bind(search.clone());
            let terms: Vec<_> = search
                .split_whitespace()
                .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
                .collect();
            let titles = f.bind(terms.join(" AND "));
            f.and(&format!("(instr(search_text,{needle})>0 OR rowid IN (SELECT rowid FROM resource_titles_fts WHERE resource_titles_fts MATCH {titles}))"));
        }
        f
    }
    fn bind(&mut self, v: impl Into<SqlValue>) -> String {
        self.args.push(v.into());
        format!("?{}", self.args.len())
    }
    fn equal(&mut self, col: &str, value: String) {
        let arg = self.bind(value);
        self.and(&format!("{col}={arg}"));
    }
    fn and(&mut self, expr: &str) {
        self.sql.push_str(" AND ");
        self.sql.push_str(expr)
    }
}

#[derive(Clone, Copy)]
enum Order {
    Day,
    Manual,
    Finished,
}
impl Order {
    fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Day => &[
                "day_due",
                "ifnull(due_time,'24:00')",
                "priority_rank",
                "ifnull(sort_key,char(127))",
                "id",
            ],
            Self::Manual => &["ifnull(sort_key,char(127))", "id"],
            Self::Finished => &["-ifnull(CAST(task_completed_at AS INTEGER),0)", "id"],
        }
    }
}
struct Section {
    key: SectionKey,
    filter: Filter,
    index: &'static str,
    order: Order,
    cap: u16,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Boundary {
    view: TaskView,
    today: Date,
    area: Option<SpaceId>,
    project: Option<ProjectId>,
    search: String,
    section: SectionKey,
    position: Vec<serde_json::Value>,
    emitted: u16,
}

fn sections(
    db: &Connection,
    q: &TaskQuery,
    after: Option<&Boundary>,
) -> rusqlite::Result<Vec<Section>> {
    let base = Filter::new(q);
    let mut result = vec![];
    let mut add = |key, filter: Filter, index, order, cap| {
        result.push(Section {
            key,
            filter,
            index,
            order,
            cap,
        })
    };
    let today = q.today.to_string();
    match q.view {
        TaskView::Today => {
            for (key, condition, cap) in [
                (SectionKey::Overdue, "day_due<?", u16::MAX),
                (SectionKey::Today, "day_due=?", u16::MAX),
                (SectionKey::Finished, "", 5),
                (SectionKey::Ready, "day_due IS NULL AND status='ready'", 10),
            ] {
                let mut f = base.clone();
                if key == SectionKey::Finished {
                    let d = f.bind(today.clone());
                    f.and(&format!("status='done' AND task_done_by='agent' AND CAST(task_completed_at AS INTEGER)>=unixepoch({d},'utc') AND CAST(task_completed_at AS INTEGER)<unixepoch({d},'+1 day','utc')"));
                    add(key, f, "task_finished", Order::Finished, cap);
                } else {
                    f.and("completed=0 AND task_owner IN ('you','both')");
                    if condition.ends_with('?') {
                        let d = f.bind(today.clone());
                        f.and(&condition.replace('?', &d));
                    } else {
                        f.and(condition)
                    }
                    add(key, f, "task_person_day", Order::Day, cap);
                }
            }
        }
        TaskView::Upcoming { days } => {
            let end = q.today.add_days(i32::from(days));
            let mut start = match after.map(|b| b.section) {
                Some(SectionKey::Day(d)) => d,
                Some(SectionKey::Later(m)) => Date::new(m.year, m.month, 1)
                    .unwrap_or(q.today)
                    .max(end.unwrap_or(q.today)),
                _ => q.today,
            }
            .max(q.today);
            let mut f = base.clone();
            f.and("completed=0");
            for _ in 0..q.limit + 2 {
                let mut remaining = f.clone();
                let at = remaining.bind(start.to_string());
                remaining.and(&format!("day_due>={at}"));
                let Some(d)=db.prepare_cached(&format!("SELECT day_due FROM user_resources INDEXED BY task_day WHERE {} ORDER BY day_due LIMIT 1",remaining.sql))?.query_row(rusqlite::params_from_iter(&remaining.args),|r|parse::<Date>(r.get(0)?)).optional()? else{break};
                let daily = end.is_none_or(|end| d < end);
                let next = if daily {
                    d.add_days(1)
                } else {
                    d.add_months(1, 1)
                };
                let key = if daily {
                    SectionKey::Day(d)
                } else {
                    SectionKey::Later(YearMonth {
                        year: d.year(),
                        month: d.month(),
                    })
                };
                let mut range = f.clone();
                let at = range.bind(d.to_string());
                range.and(&format!("day_due>={at}"));
                if let Some(next) = next {
                    let until = range.bind(next.to_string());
                    range.and(&format!("day_due<{until}"));
                }
                add(key, range, "task_day", Order::Day, u16::MAX);
                let Some(n) = next else { break };
                start = n;
            }
        }
        TaskView::Area | TaskView::Project | TaskView::AgentWork => {
            let agent = q.view == TaskView::AgentWork;
            let states = if agent {
                &[
                    TaskState::Ready,
                    TaskState::Running,
                    TaskState::Waiting,
                    TaskState::NeedsYou,
                    TaskState::Done,
                ][..]
            } else {
                &[
                    TaskState::NeedsYou,
                    TaskState::Running,
                    TaskState::Ready,
                    TaskState::Waiting,
                    TaskState::Done,
                    TaskState::Cancelled,
                ][..]
            };
            for state in states {
                let mut f = base.clone();
                f.equal("status", tag(state)?);
                let (key, index) = if agent {
                    f.and("task_owner IN ('agent','both')");
                    let phase = match state {
                        TaskState::Ready => AgentPhase::Planning,
                        TaskState::Running => AgentPhase::Running,
                        TaskState::Waiting => AgentPhase::Waiting,
                        TaskState::NeedsYou => AgentPhase::NeedsYou,
                        _ => {
                            let d = f.bind(today.clone());
                            f.and(&format!("CAST(task_completed_at AS INTEGER)>=unixepoch({d},'-6 days','utc') AND CAST(task_completed_at AS INTEGER)<unixepoch({d},'+1 day','utc')"));
                            AgentPhase::Finished
                        }
                    };
                    (SectionKey::Phase(phase), "task_agent_state")
                } else if q.view == TaskView::Area {
                    f.and("task_project IS NULL");
                    (SectionKey::State(*state), "task_area_state")
                } else {
                    (SectionKey::State(*state), "task_project_state")
                };
                add(key, f, index, Order::Manual, u16::MAX);
            }
        }
        TaskView::Search => {
            let mut stmt = db.prepare_cached(&format!(
                "SELECT DISTINCT task_area FROM user_resources WHERE {} ORDER BY task_area",
                base.sql
            ))?;
            for a in stmt.query_map(rusqlite::params_from_iter(&base.args), |r| {
                r.get::<_, Option<String>>(0)
            })? {
                let mut f = base.clone();
                let key = if let Some(a) = a? {
                    let key = SectionKey::Area(parse(a.clone())?);
                    f.equal("task_area", a);
                    key
                } else {
                    f.and("task_area IS NULL");
                    SectionKey::Loose
                };
                add(key, f, "task_search_area", Order::Manual, u16::MAX);
            }
        }
        view => {
            let mut f = base;
            let (key, order, index) = match view {
                TaskView::Inbox => {
                    f.and("status='inbox'");
                    (
                        SectionKey::State(TaskState::Inbox),
                        Order::Manual,
                        "task_states",
                    )
                }
                TaskView::Done => {
                    f.and("status='done'");
                    (SectionKey::Done, Order::Finished, "task_states")
                }
                _ => (SectionKey::Loose, Order::Manual, "user_resources_listing"),
            };
            add(key, f, index, order, u16::MAX);
        }
    }
    Ok(result)
}

pub(super) fn list(db: &Connection, q: TaskQuery) -> rusqlite::Result<ResourceResponse> {
    if !q.validate() {
        return Ok(error(ResourceError::Invalid));
    }
    let after = match q.after.as_ref() {
        None => None,
        Some(s) => match decode::<Boundary>(s) {
            Ok(b)
                if (b.view, b.today, b.area, b.project, &b.search)
                    == (q.view, q.today, q.area, q.project, &q.search) =>
            {
                Some(b)
            }
            _ => return Ok(error(ResourceError::Invalid)),
        },
    };
    if let Some(project) = q.project {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [project.to_string()],
            |r| r.get(0),
        )? {
            return Ok(error(ResourceError::NotFound));
        }
    }

    let mut out = vec![];
    let mut last = None;
    let mut more = false;
    let mut returned = 0;
    let mut bytes = 0;
    let mut skip = after.is_some();
    for section in sections(db, &q, after.as_ref())? {
        let same = after.as_ref().filter(|b| b.section == section.key);
        if skip {
            if same.is_some() {
                skip = false
            } else if q.view == TaskView::Search {
                let area = |s| match s {
                    SectionKey::Area(a) => Some(a),
                    _ => None,
                };
                if area(section.key) > area(after.as_ref().unwrap().section) {
                    skip = false
                } else {
                    continue;
                }
            } else if matches!(q.view, TaskView::Upcoming { .. }) {
                skip = false
            } else {
                continue;
            }
        }
        let mut emitted = same.map_or(0, |b| b.emitted);
        if emitted >= section.cap {
            continue;
        }
        let cols = section.order.columns();
        let order = cols.join(",");
        let source = format!(
            "FROM user_resources INDEXED BY {} WHERE {}",
            section.index, section.filter.sql
        );
        let mut args = section.filter.args.clone();
        let mut sql = format!("SELECT {order} {source}");
        if let Some(b) = same {
            if b.position.len() != cols.len() {
                return Ok(error(ResourceError::Invalid));
            }
            let mut placeholders = vec![];
            for v in &b.position {
                args.push(match v {
                    serde_json::Value::Null => SqlValue::Null,
                    serde_json::Value::String(s) => s.clone().into(),
                    serde_json::Value::Number(n) if n.is_i64() => n.as_i64().unwrap().into(),
                    _ => return Ok(error(ResourceError::Invalid)),
                });
                placeholders.push(format!("?{}", args.len()));
            }
            // Undated Ready rows all have NULL days. Compare the remaining keys.
            let offset = usize::from(section.key == SectionKey::Ready);
            sql.push_str(&format!(
                " AND ({})>({})",
                cols[offset..].join(","),
                placeholders[offset..].join(",")
            ));
        }
        sql.push_str(&format!(
            " ORDER BY {order} LIMIT {}",
            (q.limit - returned + 1).min(section.cap - emitted)
        ));
        let names: Vec<_> = (0..cols.len()).map(|i| format!("k{i}")).collect();
        let keys = names.join(",");
        let table_keys = names
            .iter()
            .map(|k| format!("page.{k}"))
            .collect::<Vec<_>>()
            .join(",");
        let id_key = names.last().expect("orders include identity");
        let sql = format!(
            "WITH page({keys}) AS MATERIALIZED ({sql})
            SELECT {COLUMNS} FROM page JOIN user_resources u ON u.id=page.{id_key} {JOINS}
            ORDER BY {table_keys}"
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let mut ids = stmt.query(rusqlite::params_from_iter(&args))?;
        let mut rows = vec![];
        while let Some(r) = ids.next()? {
            if returned >= q.limit {
                more = true;
                break;
            }
            let row = task_row(r)?;
            bytes += row_byte_bound(&row) + 1 + usize::from(rows.is_empty()) * 140;
            if bytes > 62000 {
                if returned == 0 {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                more = true;
                break;
            }
            rows.push(row);
            returned += 1;
            emitted += 1;
        }
        if let Some(row) = rows.last() {
            last = Some((row.id, section.order, section.key, emitted));
            let count_source = if q.view == TaskView::AgentWork {
                format!(
                    "FROM user_resources INDEXED BY task_states WHERE {}",
                    section.filter.sql
                )
            } else {
                source
            };
            let total = db
                .prepare_cached(&format!("SELECT count(*) {count_source}"))?
                .query_row(rusqlite::params_from_iter(&section.filter.args), |r| {
                    r.get(0)
                })?;
            out.push(TaskSection {
                key: section.key,
                total,
                rows,
            });
        }
        if more {
            break;
        }
    }
    let next = if more {
        let (id, order, section, emitted) = last.ok_or(rusqlite::Error::InvalidQuery)?;
        let columns = order.columns();
        let sql = format!(
            "SELECT {} FROM user_resources WHERE id=?1",
            columns.join(",")
        );
        let position = db.prepare_cached(&sql)?.query_row([id.to_string()], |r| {
            (0..columns.len())
                .map(|i| {
                    Ok(match r.get_ref(i)? {
                        rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                        rusqlite::types::ValueRef::Integer(n) => n.into(),
                        v => v.as_str()?.into(),
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Some(json(&Boundary {
            view: q.view,
            today: q.today,
            area: q.area,
            project: q.project,
            search: q.search,
            section,
            position,
            emitted,
        })?)
    } else {
        None
    };
    Ok(ResourceResponse::TaskPage(TaskPage {
        sections: out,
        next,
        counts: counts(db, &q.today.to_string())?,
    }))
}
pub(super) fn detail(db: &Connection, id: &str) -> rusqlite::Result<ResourceResponse> {
    let Some(record) = get(db, id)? else {
        return Ok(error(ResourceError::NotFound));
    };
    let ResourceContent::Task {
        description,
        details,
        repeat,
        reminders,
        context,
        ..
    } = record.draft.content
    else {
        return Ok(error(ResourceError::NotFound));
    };
    let row = db
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM user_resources u {JOINS} WHERE u.id=?1"
        ))?
        .query_row([id], task_row)?;
    let mut related = Vec::new();
    let mut find = db.prepare_cached("SELECT id,title,kind FROM user_resources WHERE id=?1")?;
    for id in record.draft.related {
        if let Some(r) = find
            .query_row([id], |r| {
                Ok(RelatedResource {
                    id: parse(r.get(0)?)?,
                    title: r.get(1)?,
                    kind: parse(r.get(2)?)?,
                })
            })
            .optional()?
        {
            related.push(r)
        }
    }
    let desks=db.prepare_cached("SELECT e.id,json_extract(e.body,'$.title') FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id WHERE r.kind='resource' AND r.target=?1 ORDER BY e.id")?.query_map([id],|r|Ok(DeskRef{id:r.get(0)?,title:r.get(1)?}))?.collect::<rusqlite::Result<_>>()?;
    let sessions=db.prepare_cached("SELECT id,title,provider,acp_agent FROM agent_sessions WHERE home_task=?1 ORDER BY updated_at DESC,id")?.query_map([id],|r|Ok(TaskSessionRef{session:r.get(0)?,title:r.get(1)?,provider:agent_label(parse(r.get(2)?)?,r.get(3)?)}))?.collect::<rusqlite::Result<_>>()?;
    let ResourceResponse::TaskActivity { page: activity } = task_activity::page(db, id, None, 50)?
    else {
        return Err(rusqlite::Error::InvalidQuery);
    };
    Ok(ResourceResponse::TaskDetail {
        detail: Box::new(TaskDetail {
            row,
            description,
            steps: details.steps,
            related,
            links: task_links::list(db, id)?,
            github: github::links(db, id)?,
            desks,
            sessions,
            reminders,
            repeat,
            context,
            activity,
        }),
    })
}
