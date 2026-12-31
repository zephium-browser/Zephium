//! What history and bookmarks need from the canvas: pages closed lately, the
//! place a page was left at, and the pictures of kept pages.
use super::window::Step;
use super::*;
use zephium_core::time::site_covers;

/// The pictures of the pages seen last are kept, and all of them together
/// take no more room than this.
const MOST_PICTURES: u32 = 2000;
const PICTURES_BYTES: i64 = 40 << 20;

/// A page somebody still has: in a workspace, in an app, or closed so lately
/// that it can be brought back. The plus lets it find the card by its index.
const HELD: &str = "SELECT u.url FROM pages u WHERE u.anonymous=0 AND (
    EXISTS(SELECT 1 FROM app_pages a WHERE a.page=u.id)
    OR EXISTS(SELECT 1 FROM cards c JOIN placements p ON p.card=c.id
        WHERE json_extract(c.kind,'$.Page')=+u.id AND (p.removed=0 OR c.id IN
        (SELECT j.value FROM canvas_undo q, json_each(q.step,'$.Removed') j))))";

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

impl ProductEdit<'_> {
    /// Forgets closed pages in every workspace. What was taken can be put back
    /// by `restore_closed`, except after `Forgotten::All`.
    pub fn forget_closed(
        &self,
        which: &Forgotten,
    ) -> std::result::Result<(Vec<ClosedStep>, Option<Operation>), Error> {
        let workspaces: Vec<WorkspaceId> = self
            .tx
            .prepare_cached("SELECT DISTINCT workspace FROM canvas_undo")
            .and_then(|mut all| all.query_map([], |r| parse(r.get(0)?))?.collect())
            .map_err(error)?;
        let mut taken = Vec::new();
        let mut changed = false;
        for workspace in workspaces {
            let gone: Vec<_> = window::closed_up_to(self.tx, workspace, i64::MAX)
                .map_err(error)?
                .into_iter()
                .filter(|page| covers(which, page))
                .map(|page| (page.card, page.revision))
                .collect();
            changed |= !gone.is_empty();
            let mut steps: Vec<Revision> = gone.iter().map(|g| g.1).collect();
            steps.dedup();
            for revision in steps {
                let (words, at): (String, i64) = self
                    .tx
                    .query_row(
                        "SELECT step,at FROM canvas_undo WHERE workspace=?1 AND revision=?2",
                        params![workspace.to_string(), revision],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .map_err(error)?;
                if let Step::Removed(cards) = decode(&words).map_err(error)? {
                    let stays = |card: &CardId| !gone.contains(&(*card, revision));
                    let left = cards.into_iter().filter(stays).collect();
                    window::rewrite(self.tx, workspace, revision, left).map_err(error)?;
                }
                taken.push(ClosedStep {
                    workspace,
                    revision,
                    step: words,
                    at,
                });
            }
        }
        if *which == Forgotten::All {
            taken.clear();
            self.scrub().map_err(error)?;
        }
        self.forget_seen(which)?;
        let changed = changed.then(|| self.closed_changed()).transpose()?;
        Ok((taken, changed))
    }

    /// What was visited then isn't to be seen in a picture either.
    pub fn forget_seen(&self, which: &Forgotten) -> std::result::Result<(), Error> {
        self.unsee(which).map_err(error)
    }
    fn unsee(&self, which: &Forgotten) -> Result<()> {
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

    /// Nothing can bring these pages back, so where they were goes too.
    fn scrub(&self) -> Result<()> {
        self.tx.execute_batch(
            "CREATE TEMP TABLE gone_pages AS
             SELECT c.id card, json_extract(c.kind,'$.Page') page FROM cards c
             WHERE json_extract(c.kind,'$.Page') IS NOT NULL
             AND EXISTS(SELECT 1 FROM placements p WHERE p.card=c.id)
             AND NOT EXISTS(SELECT 1 FROM placements p WHERE p.card=c.id AND p.removed=0)
             AND c.id NOT IN (SELECT j.value FROM canvas_undo u, json_each(u.step,'$.Removed') j);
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
        for step in steps {
            self.tx
                .execute(
                    "INSERT OR REPLACE INTO canvas_undo(workspace,revision,step,at) VALUES(?1,?2,?3,?4)",
                    params![step.workspace.to_string(), step.revision, step.step, step.at],
                )
                .map_err(error)?;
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
