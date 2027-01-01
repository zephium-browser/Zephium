//! What history and bookmarks need from the canvas: pages closed lately, the
//! place a page was left at, and the pictures of kept pages.
use super::*;
use zephium_core::time::site_covers;

/// The pictures of the pages seen last are kept, and all of them together
/// take no more room than this.
const MOST_PICTURES: u32 = 2000;
const PICTURES_BYTES: i64 = 40 << 20;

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
