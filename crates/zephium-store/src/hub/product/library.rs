//! What history and bookmarks need from the canvas: pages closed lately, the
//! place a page was left at, and the pictures of kept pages.
use super::*;
use std::collections::HashSet;
use zephium_core::time::site_covers;

/// The pictures of the pages seen last are kept, and all of them together
/// take no more room than this.
const MOST_PICTURES: u32 = 2000;
const PICTURES_BYTES: i64 = 40 << 20;
/// Those seen last are kept as large as a page stands on the canvas.
pub(super) const LARGE_PICTURES: u32 = 120;
/// An older one that takes more than this is made smaller, a few at a time.
const LIGHT: u32 = 64 << 10;
/// And those of the searches that were looked at last.
const FOUND_BYTES: i64 = 60 << 20;

/// A page somebody still has: in a workspace, in an app, or closed so lately
/// that they may look for it. The plus lets it find the card by its index.
const HELD: &str = "SELECT u.url FROM pages u WHERE u.anonymous=0 AND (
    EXISTS(SELECT 1 FROM app_pages a WHERE a.page=u.id)
    OR EXISTS(SELECT 1 FROM cards c JOIN placements p ON p.card=c.id
        WHERE json_extract(c.kind,'$.Page')=+u.id AND (p.removed=0 OR p.removed=1 AND EXISTS(
            SELECT 1 FROM steps s WHERE s.workspace=p.workspace AND s.revision=p.changed
            AND s.at>(SELECT max(at) FROM steps)-2592000000))))";

fn covers(which: &Forgotten, page: &ClosedPage) -> bool {
    let within = |start: i64, end: i64| page.at.is_some_and(|at| at >= start && at < end);
    match which {
        Forgotten::All => true,
        Forgotten::Between(start, end) => within(*start, *end),
        Forgotten::Site(site) => url::Url::parse(&page.url)
            .is_ok_and(|url| url.host_str().is_some_and(|host| site_covers(site, host))),
        // It was closed after its last visit, so the day is what counts.
        Forgotten::Page { url, start } => {
            page.url == *url && page.at.is_none_or(|at| at >= *start && at < start + 86_400)
        }
    }
}

/// Every page that is not there any more and that a step could bring back.
fn closed(db: &Connection) -> Result<Vec<ClosedPage>> {
    db.prepare(
        "SELECT c.id,a.changed,p.url,(SELECT s.at/1000 FROM steps s
            WHERE s.workspace=a.workspace AND s.revision=a.changed) at
         FROM placements a JOIN cards c ON c.id=a.card
         JOIN pages p ON p.id=json_extract(c.kind,'$.Page')
         WHERE a.removed<>0 AND NOT EXISTS(
            SELECT 1 FROM placements b WHERE b.card=a.card AND b.removed=0)",
    )?
    .query_map([], |r| {
        Ok(ClosedPage {
            card: parse(r.get(0)?)?,
            revision: r.get(1)?,
            title: String::new(),
            url: r.get(2)?,
            at: r.get::<_, Option<i64>>(3)?.filter(|at| *at > 0),
        })
    })?
    .collect()
}

impl ProductEdit<'_> {
    /// Forgets closed pages in every workspace, and that they were ever there.
    /// What was taken can be put back by `restore_closed`, except after
    /// `Forgotten::All`.
    pub fn forget_closed(
        &self,
        which: &Forgotten,
    ) -> std::result::Result<(Vec<ClosedStep>, Option<Operation>), Error> {
        let gone: Vec<CardId> = closed(self.tx)
            .map_err(error)?
            .into_iter()
            .filter(|page| covers(which, page))
            .map(|page| page.card)
            .collect();
        let changed = !gone.is_empty();
        let mut taken = steps::forget(self.tx, &gone).map_err(error)?;
        if *which == Forgotten::All {
            taken.clear();
            self.scrub().map_err(error)?;
        }
        self.forget_seen(which)?;
        let changed = changed.then(|| self.closed_changed()).transpose()?;
        Ok((taken, changed))
    }

    /// Makes one old day shorter, and says when the next one is due.
    pub fn fold_steps(&self, now: i64) -> std::result::Result<Option<i64>, Error> {
        steps::fold(self.tx, now).map_err(error)
    }

    /// What was visited then isn't to be seen in a picture either.
    pub fn forget_seen(&self, which: &Forgotten) -> std::result::Result<(), Error> {
        self.unsee(which).map_err(error)
    }
    fn unsee(&self, which: &Forgotten) -> Result<()> {
        self.unfind(which)?;
        match which {
            Forgotten::All => self.tx.execute("DELETE FROM kept_pictures", []),
            Forgotten::Between(start, end) => self.tx.execute(
                "DELETE FROM kept_pictures WHERE seen>=?1 AND seen<?2",
                params![start, end],
            ),
            Forgotten::Page { url, .. } => self
                .tx
                .execute("DELETE FROM kept_pictures WHERE url=?1", [url]),
            Forgotten::Site(site) => {
                let mut all = self.tx.prepare("SELECT url FROM kept_pictures")?;
                let all: Vec<String> = all.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
                let of_site = |url: &&String| {
                    url::Url::parse(url)
                        .is_ok_and(|url| url.host_str().is_some_and(|h| site_covers(site, h)))
                };
                for url in all.iter().filter(of_site) {
                    self.tx
                        .execute("DELETE FROM kept_pictures WHERE url=?1", [url])?;
                }
                Ok(0)
            }
        }
        .map(|_| ())
    }

    /// The same for what searches showed. Where a picture is from isn't always
    /// known, and then it goes with any site.
    fn unfind(&self, which: &Forgotten) -> Result<()> {
        match which {
            Forgotten::All => self.tx.execute("DELETE FROM subjects_offered", [])?,
            Forgotten::Between(start, end) => self.tx.execute(
                "DELETE FROM subjects_offered WHERE at>=?1 AND at<?2",
                params![start, end],
            )?,
            _ => 0,
        };
        let page = |which: &Forgotten, page: &str| {
            let host = url::Url::parse(page).ok();
            let host = host.as_ref().and_then(url::Url::host_str);
            match which {
                Forgotten::Site(site) => host.is_none_or(|host| site_covers(site, host)),
                Forgotten::Page { url, .. } => url == page,
                _ => true,
            }
        };
        match which {
            Forgotten::All => self.tx.execute("DELETE FROM found_pictures", []),
            Forgotten::Between(start, end) => self.tx.execute(
                "DELETE FROM found_pictures WHERE seen>=?1 AND seen<?2",
                params![start, end],
            ),
            Forgotten::Site(_) | Forgotten::Page { .. } => {
                let mut all = self
                    .tx
                    .prepare("SELECT rowid,coalesce(page,'') FROM found_pictures")?;
                let all = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                let all: Vec<(i64, String)> = all.collect::<Result<_>>()?;
                for (row, _) in all.iter().filter(|(_, of)| page(which, of)) {
                    self.tx
                        .execute("DELETE FROM found_pictures WHERE rowid=?1", [row])?;
                }
                Ok(0)
            }
        }
        .map(|_| ())
    }

    /// What was asked on the days from `since` on and before `today`, the
    /// oldest first.
    pub fn asked_rows(
        &self,
        space: SpaceId,
        since: Date,
        today: Date,
    ) -> std::result::Result<Vec<AskedRow>, Error> {
        let read = || {
            let mut rows = self.tx.prepare_cached(
                "SELECT w.id,w.day,p.grouping,
                    coalesce(nullif(trim(max(g.name)),''),(
                        SELECT trim(f.title) FROM placements q JOIN cards f ON f.id=q.card
                        WHERE q.workspace=p.workspace AND q.grouping=p.grouping AND q.removed=0
                          AND trim(f.title)<>''
                        ORDER BY f.kind ->> '$.Search' IS NULL,q.ordinal,f.id LIMIT 1),''),
                    count(*)
                 FROM live_workspaces w JOIN placements p ON p.workspace=w.id AND p.removed=0
                 JOIN cards c ON c.id=p.card
                 JOIN card_groups g ON g.workspace=p.workspace AND g.id=p.grouping
                 WHERE w.space_id=?1 AND w.day>=?2 AND w.day<?3
                 GROUP BY w.id,p.grouping
                 HAVING max(c.kind ->> '$.Search' IS NOT NULL
                    OR c.kind ->> '$.AgentSession' IS NOT NULL)
                 ORDER BY w.day,min(p.ordinal)",
            )?;
            let of = params![space.to_string(), since.to_string(), today.to_string()];
            let rows = rows.query_map(of, |r| {
                Ok(AskedRow {
                    workspace: parse(r.get(0)?)?,
                    day: parse(r.get(1)?)?,
                    row: parse(r.get(2)?)?,
                    name: r.get(3)?,
                    things: r.get(4)?,
                })
            })?;
            rows.collect::<Result<Vec<_>>>()
        };
        read().map_err(error)
    }

    /// Whether this may be offered as a workspace now, and keeps that it was.
    /// It is on the day it is first asked for, until they say no.
    pub fn may_offer(
        &self,
        space: SpaceId,
        about: &str,
        today: i64,
        now: i64,
    ) -> std::result::Result<bool, Error> {
        let offer = || {
            require(bounded(about, 1024))?;
            let key = params![space.to_string(), about, now];
            self.tx.execute(
                "INSERT OR IGNORE INTO subjects_offered(space,about,at) VALUES(?1,?2,?3)",
                key,
            )?;
            self.tx.query_row(
                "SELECT at>=?3 AND refused=0 FROM subjects_offered WHERE space=?1 AND about=?2",
                params![space.to_string(), about, today],
                |r| r.get(0),
            )
        };
        offer().map_err(error)
    }

    pub fn refuse_offer(&self, space: SpaceId, about: &str) -> std::result::Result<(), Error> {
        self.tx
            .execute(
                "UPDATE subjects_offered SET refused=1 WHERE space=?1 AND about=?2",
                params![space.to_string(), about],
            )
            .map(|_| ())
            .map_err(error)
    }

    /// What was offered is known by the words of a search, and those stay no
    /// longer than the last search that says them. `about` tells what a search
    /// is about. Who forgets the page of one search forgets its words with it.
    pub fn forget_offers(
        &self,
        which: Option<&Forgotten>,
        about: fn(&str) -> String,
    ) -> std::result::Result<(), Error> {
        let sweep = || {
            let mut offered = self
                .tx
                .prepare_cached("SELECT space,about FROM subjects_offered")?;
            let offered = offered.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let mut offered: HashSet<(String, String)> = offered.collect::<Result<_>>()?;
            if offered.is_empty() {
                return Ok(());
            }
            let gone = match which {
                Some(Forgotten::Page { url, .. }) => url::Url::parse(url)
                    .ok()
                    .and_then(|url| zephium_core::search::SearchEngine::searched(&url)),
                _ => None,
            };
            let gone = gone.map(|words| about(&words));
            let mut asked = self.tx.prepare_cached(
                "SELECT DISTINCT w.space_id,c.title FROM cards c
                 JOIN placements p ON p.card=c.id AND p.removed=0
                 JOIN live_workspaces w ON w.id=p.workspace
                 WHERE c.kind ->> '$.Search' IS NOT NULL",
            )?;
            let mut asked = asked.query([])?;
            while let Some(row) = asked.next()? {
                let words = about(row.get_ref(1)?.as_str()?);
                if gone.as_ref() != Some(&words) {
                    offered.remove(&(row.get(0)?, words));
                }
            }
            for (space, about) in offered {
                self.tx.execute(
                    "DELETE FROM subjects_offered WHERE space=?1 AND about=?2",
                    [space, about],
                )?;
            }
            Ok(())
        };
        sweep().map_err(error)
    }

    /// Keeps what a search showed first, instead of what was kept of it.
    pub fn keep_found(
        &self,
        card: CardId,
        seen: i64,
        pictures: &[FoundPicture],
    ) -> std::result::Result<(), Error> {
        let card = card.to_string();
        let keep = || {
            let is_there = "SELECT EXISTS(SELECT 1 FROM placements WHERE card=?1 AND removed=0)";
            if !self.tx.query_row(is_there, [&card], |r| r.get(0))? {
                return Ok(());
            }
            self.tx
                .execute("DELETE FROM found_pictures WHERE card=?1", [&card])?;
            for (nth, picture) in pictures.iter().enumerate() {
                self.tx
                    .prepare_cached("INSERT INTO found_pictures VALUES(?1,?2,?3,?4,?5,?6)")?
                    .execute(params![
                        card,
                        nth,
                        seen,
                        picture.name,
                        picture.page,
                        picture.body
                    ])?;
            }
            self.tx
                .execute(
                    "DELETE FROM found_pictures WHERE card IN (SELECT card FROM
                     (SELECT card, sum(length(body)) OVER (ORDER BY seen DESC,card,nth) room
                      FROM found_pictures) WHERE room>?1)",
                    [FOUND_BYTES],
                )
                .map(|_| ())
        };
        keep().map_err(error)
    }

    pub fn found_pictures(&self, card: CardId) -> std::result::Result<Vec<FoundPicture>, Error> {
        let read = || {
            let mut read = self.tx.prepare_cached(
                "SELECT name,page,body FROM found_pictures WHERE card=?1 ORDER BY nth",
            )?;
            let all = read.query_map([card.to_string()], |r| {
                Ok(FoundPicture {
                    name: r.get(0)?,
                    page: r.get(1)?,
                    body: r.get(2)?,
                })
            })?;
            all.collect::<Result<Vec<_>>>()
        };
        read().map_err(error)
    }

    /// Nothing can bring these pages back, so where they were goes too.
    fn scrub(&self) -> Result<()> {
        self.tx.execute_batch(
            "CREATE TEMP TABLE gone_pages AS
             SELECT c.id card, json_extract(c.kind,'$.Page') page FROM cards c
             WHERE json_extract(c.kind,'$.Page') IS NOT NULL
             AND EXISTS(SELECT 1 FROM placements p WHERE p.card=c.id)
             AND NOT EXISTS(SELECT 1 FROM placements p WHERE p.card=c.id AND p.removed=0);
             UPDATE pages SET url='about:blank',title='',scroll=0
             WHERE id IN (SELECT page FROM gone_pages);
             UPDATE cards SET title='' WHERE id IN (SELECT card FROM gone_pages);
             DROP TABLE gone_pages;",
        )
    }

    pub fn restore_closed(
        &self,
        steps: Vec<ClosedStep>,
    ) -> std::result::Result<Option<Operation>, Error> {
        if steps.is_empty() {
            return Ok(None);
        }
        for step in &steps {
            steps::remember_again(self.tx, step).map_err(error)?;
        }
        self.closed_changed().map(Some)
    }

    fn closed_changed(&self) -> std::result::Result<Operation, Error> {
        let next = self
            .tx
            .query_row(
                "UPDATE product SET revision=revision+1 RETURNING revision",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        Ok(Operation {
            profile: self.profile,
            revision: next,
            workspace: None,
            changes: vec![Change::Closed],
        })
    }

    /// Where this address was left last, if that is not its beginning.
    pub fn position_of(&self, url: &str) -> std::result::Result<Option<PagePosition>, Error> {
        self.tx
            .prepare_cached(
                "SELECT scroll,zoom FROM pages WHERE url=?1 AND anonymous=0
                 AND (scroll>0 OR zoom<>1) ORDER BY rowid DESC LIMIT 1",
            )
            .and_then(|mut read| {
                read.query_row([url], |r| {
                    Ok(PagePosition {
                        scroll: r.get::<_, i64>(0)?.clamp(0, i64::from(i32::MAX)) as i32,
                        zoom_percent: zephium_core::zoom::percent(r.get(1)?),
                    })
                })
                .optional()
            })
            .map_err(error)
    }

    /// Whether the picture of a kept page is missing or older than `since`.
    pub fn picture_wanted(&self, url: &str, since: i64) -> std::result::Result<bool, Error> {
        self.tx
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM kept_pictures WHERE url=?1 AND seen>=?2)",
                params![url, since],
                |r| r.get(0),
            )
            .map_err(error)
    }

    /// Whether somebody still has a page with this address.
    pub fn page_held(&self, url: &str) -> std::result::Result<bool, Error> {
        self.tx
            .prepare_cached(&format!("SELECT EXISTS({HELD} AND u.url=?1)"))
            .and_then(|mut read| read.query_row([url], |r| r.get(0)))
            .map_err(error)
    }

    /// Keeps it. About once an hour it also says which pictures are of pages
    /// that were closed for good.
    pub fn keep_picture(
        &self,
        url: &str,
        seen: i64,
        body: &[u8],
    ) -> std::result::Result<Vec<String>, Error> {
        require(valid_url(url)).map_err(error)?;
        let last: Option<i64> = self
            .tx
            .query_row("SELECT max(seen) FROM kept_pictures", [], |r| r.get(0))
            .map_err(error)?;
        self.tx
            .execute(
                "INSERT INTO kept_pictures(url,seen,body) VALUES(?1,?2,?3)
                 ON CONFLICT(url) DO UPDATE SET seen=excluded.seen,body=excluded.body",
                params![url, seen, body],
            )
            .and_then(|_| {
                self.tx.execute(
                    "DELETE FROM kept_pictures WHERE id IN (SELECT id FROM
                     (SELECT id, row_number() OVER late nth, sum(length(body)) OVER late room
                      FROM kept_pictures WINDOW late AS (ORDER BY seen DESC,id DESC))
                     WHERE nth>?1 OR room>?2)",
                    params![MOST_PICTURES, PICTURES_BYTES],
                )
            })
            .map_err(error)?;
        if last.is_some_and(|last| last / 3600 == seen / 3600) {
            return Ok(Vec::new());
        }
        self.tx
            .prepare(&format!(
                "SELECT url FROM kept_pictures WHERE url NOT IN ({HELD})"
            ))
            .and_then(|mut read| read.query_map([], |r| r.get(0))?.collect())
            .map_err(error)
    }

    /// Older pictures that are still large, with when they were taken.
    pub fn heavy_pictures(&self) -> std::result::Result<Vec<(String, i64, Vec<u8>)>, Error> {
        self.tx
            .prepare_cached(
                "SELECT url,seen,body FROM kept_pictures WHERE length(body)>?1 AND id NOT IN
                 (SELECT id FROM kept_pictures ORDER BY seen DESC,id DESC LIMIT ?2) LIMIT 3",
            )
            .and_then(|mut read| {
                let row = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
                read.query_map(params![LIGHT, LARGE_PICTURES], row)?
                    .collect()
            })
            .map_err(error)
    }

    /// The same picture, smaller. One that was taken since then stays.
    pub fn lighter_picture(
        &self,
        url: &str,
        seen: i64,
        body: &[u8],
    ) -> std::result::Result<(), Error> {
        self.tx
            .execute(
                "UPDATE kept_pictures SET body=?3 WHERE url=?1 AND seen=?2",
                params![url, seen, body],
            )
            .map(|_| ())
            .map_err(error)
    }

    pub fn kept_picture(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, Error> {
        self.tx
            .prepare_cached("SELECT body FROM kept_pictures WHERE url=?1")
            .and_then(|mut read| read.query_row([url], |r| r.get(0)).optional())
            .map_err(error)
    }

    pub fn forget_pictures(&self, urls: &[String]) -> std::result::Result<(), Error> {
        for url in urls {
            self.tx
                .execute("DELETE FROM kept_pictures WHERE url=?1", [url])
                .map_err(error)?;
        }
        Ok(())
    }
}
