//! Additive site and workspace accounting, committed together by the profile writer.
use super::*;
use zephium_core::time::{FocusOptions, HourTally, Overview, Round, TimeQuery, HOUR_MS};

impl ProductStore {
    pub fn spend(
        &mut self,
        workspace: WorkspaceId,
        hours: &[HourTally],
        now: i64,
        days: u16,
    ) -> std::result::Result<(), Error> {
        if self._lock.is_none()
            || !matches!(days, 30 | 90 | 365)
            || hours.len() > zephium_core::time::MAX_PENDING_TALLIES
        {
            return Err(Error::Invalid);
        }
        let tx = self.db.transaction().map_err(error)?;
        let keep = now.div_euclid(HOUR_MS) - 24 * i64::from(days);
        super::super::time::add_hours(&tx, hours, keep).map_err(error)?;
        for h in hours {
            if h.hour >= keep && h.tally.spent_ms > 0 {
                tx.execute("INSERT INTO workspace_hours VALUES(?1,?2,?3) ON CONFLICT(hour,workspace) DO UPDATE SET spent=min(spent+excluded.spent,3600000)",params![h.hour,workspace.to_string(),h.tally.spent_ms.clamp(0,HOUR_MS)]).map_err(error)?;
            }
        }
        // Who spends time in a workspace was there.
        if let Some(last) = hours.iter().map(|h| h.hour).max() {
            tx.execute(
                "UPDATE workspaces SET opened_ms=max(opened_ms,min(?2,?3)) WHERE id=?1",
                params![workspace.to_string(), last * HOUR_MS, now],
            )
            .map_err(error)?;
        }
        tx.execute("DELETE FROM workspace_hours WHERE hour<?1", [keep])
            .map_err(error)?;
        tx.commit().map_err(error)
    }
    pub fn clear_hours(&mut self) -> std::result::Result<(), Error> {
        if self._lock.is_none() {
            return Err(Error::Invalid);
        }
        let tx = self.db.transaction().map_err(error)?;
        tx.execute_batch("DELETE FROM time_spent;DELETE FROM workspace_hours;")
            .map_err(error)?;
        tx.commit().map_err(error)
    }
    pub fn save_options(&self, options: &FocusOptions) -> std::result::Result<(), Error> {
        if self._lock.is_none() || !options.valid() {
            return Err(Error::Invalid);
        }
        self.db
            .execute(
                "INSERT OR REPLACE INTO focus_options VALUES(1,?1)",
                [json(options).map_err(error)?],
            )
            .map_err(error)?;
        Ok(())
    }
    pub fn finish_round(&mut self, r: Round) -> std::result::Result<(), Error> {
        if self._lock.is_none()
            || r.ended
                .checked_sub(r.started)
                .is_none_or(|m| !(1..=3 * HOUR_MS).contains(&m))
        {
            return Err(Error::Invalid);
        }
        let tx = self.db.transaction().map_err(error)?;
        let record = zephium_core::time::FocusRecord {
            started_ms: r.started,
            ended_ms: r.ended,
            focused_ms: r.ended - r.started,
            rounds: 1,
            completed: true,
        };
        super::super::time::add_focus(&tx, &record, r.ended.div_euclid(24 * HOUR_MS))
            .map_err(error)?;
        tx.execute(
            "UPDATE focus_sessions SET workspace=?2,task=?3 WHERE started_ms=?1",
            params![
                r.started,
                r.workspace.map(|id| id.to_string()),
                r.task.map(|id| id.to_string())
            ],
        )
        .map_err(error)?;
        tx.commit().map_err(error)
    }
    pub fn overview(
        &self,
        q: TimeQuery,
        chosen: Option<u32>,
        now: i64,
    ) -> std::result::Result<Overview, Error> {
        if self._lock.is_none() || !q.valid() || chosen.is_some_and(|i| i >= q.buckets) {
            return Err(Error::Invalid);
        }
        let db = &self.db;
        let mut report = super::super::time::summarize(db, &q).map_err(error)?;
        let from = q.from_hour;
        let end = (from + q.span_hours()).min(now.div_euclid(HOUR_MS) + 1);
        let last_week = db
            .query_row(
                "SELECT coalesce(sum(spent_ms),0) FROM time_spent WHERE hour>=?1 AND hour<?2 AND (?3 IS NULL OR place=?3)",
                params![from - 168, end - 168,q.site],
                |r| r.get(0),
            )
            .map_err(error)?;
        let mut filter = q;
        if let Some(i) = chosen {
            filter.from_hour += i64::from(i * filter.bucket_hours);
            filter.buckets = 1;
            report.sites = super::super::time::summarize(db, &filter)
                .map_err(error)?
                .sites;
        }
        let workspaces = if filter.site.is_some() {
            vec![]
        } else {
            db.prepare_cached("SELECT CASE WHEN name='' THEN coalesce(day,'Workspace') ELSE name END,sum(spent) FROM workspace_hours JOIN live_workspaces ON workspace=id WHERE hour>=?1 AND hour<?2 GROUP BY workspace ORDER BY sum(spent) DESC LIMIT 50").map_err(error)?
            .query_map(params![filter.from_hour,filter.from_hour+filter.span_hours()],|r|Ok((r.get(0)?,r.get(1)?))).map_err(error)?.collect::<Result<Vec<_>>>().map_err(error)?
        };
        let rounds = if filter.site.is_some() {
            vec![]
        } else {
            db.prepare_cached("SELECT ended_ms,focused_ms FROM focus_sessions WHERE completed=1 AND ended_ms>=?1 AND ended_ms<?2 ORDER BY ended_ms DESC LIMIT 100").map_err(error)?
            .query_map(params![filter.from_hour*HOUR_MS,(filter.from_hour+filter.span_hours())*HOUR_MS],|r|Ok((r.get(0)?,r.get(1)?))).map_err(error)?.collect::<Result<Vec<_>>>().map_err(error)?
        };
        let day = now.div_euclid(24 * HOUR_MS);
        let focused_today = db
            .query_row(
                "SELECT coalesce(sum(focused_ms),0) FROM focus_sessions WHERE day=?1",
                [day],
                |r| r.get(0),
            )
            .map_err(error)?;
        let options = db
            .query_row("SELECT body FROM focus_options WHERE id=1", [], |r| {
                decode::<FocusOptions>(r.get_ref(0)?.as_str()?)
            })
            .optional()
            .map_err(error)?
            .filter(FocusOptions::valid)
            .unwrap_or_default();
        Ok(Overview {
            rounds,
            report,
            last_week,
            workspaces,
            focused_today,
            options,
        })
    }
}

impl ProductEdit<'_> {
    /// Scope before ranking. Site and focus totals belong to the whole profile.
    pub fn today_by_workspace(
        &self,
        scope: Scope,
        local_ms: i64,
    ) -> std::result::Result<Vec<(String, i64)>, Error> {
        if scope.profile != self.profile {
            return Err(Error::Missing);
        }
        let hour = local_ms.div_euclid(HOUR_MS);
        self.tx
            .prepare_cached(
                "SELECT CASE WHEN name='' THEN coalesce(day,'Workspace') ELSE name END, sum(spent)
             FROM live_workspaces JOIN workspace_hours ON id=workspace
             WHERE space_id=?1 AND hour BETWEEN ?2 AND ?3
             GROUP BY workspace ORDER BY sum(spent) DESC,workspace LIMIT 50",
            )
            .map_err(error)?
            .query_map(
                params![scope.space.to_string(), hour.div_euclid(24) * 24, hour],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?
            .collect::<Result<Vec<_>>>()
            .map_err(error)
    }
}
