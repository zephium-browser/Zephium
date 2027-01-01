-- What is said in the chat is no work of anyone and stands in none of these.
-- Keep space-scoped workflow definitions out of the profile-wide rows.
WITH finished AS (
    SELECT id, changed FROM runs WHERE state='done' AND review=1
    ORDER BY changed DESC,id DESC LIMIT 20
), waiting AS (
    SELECT id, changed FROM runs WHERE state='needs_you' AND context ->> '$.aside' IS NULL
    ORDER BY changed DESC,id DESC LIMIT 20
), recent AS (
    SELECT * FROM finished UNION ALL SELECT * FROM waiting
), history AS (
    SELECT r.id,r.title,r.state,r.context,1 AS run,r.review
    FROM runs r LEFT JOIN workflows f ON f.id=r.workflow
    WHERE r.review=0 AND r.state<>'needs_you' AND r.context ->> '$.aside' IS NULL AND (r.workflow IS NULL OR f.space=?1)
    ORDER BY r.id DESC LIMIT 1000
), past AS (
    -- The latest that were looked at, with what came of them.
    SELECT id,finished,result FROM runs
    WHERE review=0 AND state<>'needs_you' AND state='done' AND context ->> '$.aside' IS NULL
    ORDER BY id DESC LIMIT 60
), planned AS (
    SELECT id FROM user_resources INDEXED BY planner_today WHERE kind='task' AND task_unreadable=0 AND trashed=0
        AND completed=0 AND day_due IS NOT NULL ORDER BY today_order,day_due,id LIMIT 24
), decisions AS (
    SELECT id FROM user_resources INDEXED BY planner_decisions WHERE kind='task' AND task_unreadable=0 AND trashed=0
        AND status='needs_you' ORDER BY task_changed DESC,id DESC LIMIT 20
), latest AS (
    SELECT id FROM user_resources INDEXED BY planner_latest WHERE kind='task' AND task_unreadable=0 AND trashed=0
        ORDER BY task_changed DESC,id DESC LIMIT 8
), ordinary AS (
    SELECT id,title,status AS state,task_context AS context,0 AS run,0 AS review FROM user_resources
        WHERE id IN (SELECT id FROM planned UNION SELECT id FROM decisions UNION SELECT id FROM latest)
    UNION ALL SELECT id,title,state,context,run,review FROM other_tasks WHERE run=1
    UNION ALL SELECT * FROM history
    ORDER BY id DESC LIMIT 1000
), rows AS (
    SELECT o.*,0 AS sequence,past.finished,
        -- A run that stopped by itself says why.
        CASE WHEN o.run=1 AND o.state='waiting' THEN
            (SELECT substr(r.result ->> '$.summary',1,240) FROM runs r WHERE r.id=o.id)
        ELSE substr(past.result ->> '$.summary',1,240) END AS summary,
        coalesce(past.result ->> '$.picture',past.result ->> '$.pieces[0].picture') AS picture,
        past.result -> '$.came' AS came,past.result ->> '$.shows' AS shows
    FROM ordinary o LEFT JOIN past ON o.run=1 AND past.id=o.id
    UNION ALL
    SELECT r.id,r.title,r.state,r.context,1,r.review,recent.changed,r.finished,
        CASE WHEN r.review THEN substr(r.result ->> '$.summary',1,240) END,
        CASE WHEN r.review THEN coalesce(r.result ->> '$.picture',r.result ->> '$.pieces[0].picture') END,
        CASE WHEN r.review THEN r.result -> '$.came' END,
        CASE WHEN r.review THEN r.result ->> '$.shows' END
    FROM recent JOIN runs r USING(id)
)
SELECT t.id,t.title,t.state,t.context,t.run,t.review,
       CASE WHEN length(CAST(u.body AS BLOB))<=?2 THEN u.body END,w.id,
       CASE WHEN w.day IS NOT NULL AND w.name='' THEN 'Today' ELSE w.name END,
       s.id,s.name,t.finished,t.summary,t.picture,t.sequence,u.labels,u.heading,u.someday,t.came,t.shows
FROM rows t
LEFT JOIN user_resources u ON t.run=0 AND u.id=t.id
LEFT JOIN live_workspaces w ON w.id=t.context ->> '$.workspace'
LEFT JOIN spaces s ON s.id=coalesce(w.space_id,u.body ->> '$.content.area') AND s.removed=0
