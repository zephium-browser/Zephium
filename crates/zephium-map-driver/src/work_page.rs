//! Anonymous Work reads share the map's route, robots policy and transfer limits.
use crate::{media, PublicIo};
use std::time::Duration;
use url::{Origin, Url};
use zephium_core::{
    search::SearchEngine,
    work::{
        runtime::WorkReadFailure,
        search::{WorkSearchHit, WorkSearchPage, WorkSearchWall},
    },
};
use zephium_map::{reading::Block, session::Failure, Doc, DocLimits, ResultsRead, Wall};
use zephium_public_fetch::PublicReader;

pub const DEADLINE: Duration = Duration::from_secs(15);

pub struct Read<T> {
    pub origin: Origin,
    pub outcome: Outcome<T>,
}

pub enum Outcome<T> {
    Ready(T),
    Redirect(Url),
    Render(WorkReadFailure),
    Blocked(WorkReadFailure),
}

pub struct Article {
    pub title: String,
    pub paragraphs: Vec<String>,
    pub linked_data: Vec<String>,
    pub partial: bool,
}

pub fn reason(failure: Failure) -> WorkReadFailure {
    match failure {
        Failure::LoginRequired => WorkReadFailure::LoginRequired,
        Failure::Consent => WorkReadFailure::Consent,
        Failure::Challenge => WorkReadFailure::Challenge,
        Failure::Backoff => WorkReadFailure::RateLimited,
        Failure::Denied => WorkReadFailure::Denied,
        Failure::Unreadable => WorkReadFailure::Unreadable,
        Failure::ContentType => WorkReadFailure::ContentType,
        Failure::NoResults => WorkReadFailure::NoResults,
        Failure::Robots => WorkReadFailure::Robots,
        Failure::External => WorkReadFailure::OutsideScope,
        Failure::Missing | Failure::Client => WorkReadFailure::NotFound,
        Failure::Offline | Failure::Server | Failure::Unavailable => WorkReadFailure::Unavailable,
        Failure::Timeout => WorkReadFailure::Timeout,
        Failure::Limit => WorkReadFailure::ResourceLimit,
        Failure::Cancelled => WorkReadFailure::Cancelled,
    }
}

fn outcome<T>(url: &Url, result: Result<T, Failure>, redirect: Option<&Url>) -> Read<T> {
    let outcome = match (result, redirect) {
        (_, Some(target)) => Outcome::Redirect(target.clone()),
        (Ok(value), None) => Outcome::Ready(value),
        (Err(failure @ (Failure::Unreadable | Failure::ContentType | Failure::Robots)), None) => {
            Outcome::Render(reason(failure))
        }
        (Err(failure), None) => Outcome::Blocked(reason(failure)),
    };
    Read {
        origin: url.origin(),
        outcome,
    }
}

async fn read<T: Send + 'static>(
    io: &dyn crate::Fetcher,
    url: &Url,
    limits: DocLimits,
    extract: impl FnOnce(&Doc) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(6);
    let _slot = READS.try_acquire().map_err(|_| Failure::Limit)?;
    if !media::admitted(url) {
        return Err(Failure::External);
    }
    tokio::time::timeout(DEADLINE, async {
        let robots = media::RobotsBook::default();
        let rules = media::read_robots(io, url).await?;
        robots.learn_origin(url, &rules);
        media::read_destination(io, &robots, url, limits, extract).await
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

fn public_citation(url: &Url) -> bool {
    media::admitted(url) && url.fragment().is_none() && zephium_map::spread::public(url)
}

pub async fn results(
    reader: &PublicReader,
    url: &Url,
    engine: SearchEngine,
    query: &str,
) -> Read<WorkSearchPage> {
    let Ok(query) = zephium_map::read_query(query) else {
        return Read {
            origin: url.origin(),
            outcome: Outcome::Blocked(WorkReadFailure::InvalidQuery),
        };
    };
    let io = PublicIo::for_work_document(reader, url);
    let result = read(
        &io,
        url,
        DocLimits::RESULTS,
        move |doc| match zephium_map::read_results(engine, doc.page().host_str(), &query, doc) {
            ResultsRead::FirstLayer { layer } => {
                let hits: Vec<_> = layer
                    .organic
                    .into_iter()
                    .filter(|row| public_citation(&row.url))
                    .take(8)
                    .map(|row| WorkSearchHit {
                        url: row.url.to_string(),
                        title: row.title,
                        snippet: row.snippet,
                    })
                    .collect();
                if hits.is_empty() {
                    return Err(Failure::Unreadable);
                }
                Ok(WorkSearchPage::Results(hits))
            }
            ResultsRead::Wall {
                wall: Wall::NoResults,
            } => Ok(WorkSearchPage::Wall(WorkSearchWall::NoResults)),
            ResultsRead::Wall { wall } => Err(wall.into()),
        },
    )
    .await;
    outcome(url, result, io.refused_redirect())
}

pub async fn article(reader: &PublicReader, url: &Url) -> Read<Article> {
    let io = PublicIo::for_work_document(reader, url);
    outcome(
        url,
        read(&io, url, DocLimits::ARTICLE, article_text).await,
        io.refused_redirect(),
    )
}

fn article_text(doc: &Doc) -> Result<Article, Failure> {
    let article = zephium_map::reading::work_reading(doc).ok_or(Failure::Unreadable)?;
    let mut paragraphs = Vec::new();
    let mut bytes = 0;
    let mut partial = article.truncated;
    let runs_text = |runs: Vec<zephium_map::reading::Run>| {
        runs.into_iter().map(|run| run.text).collect::<String>()
    };
    'blocks: for block in article.blocks {
        let passages = match block {
            Block::Paragraph(runs) | Block::Quote(runs) => vec![runs_text(runs)],
            Block::List { items, .. } => items.into_iter().map(runs_text).collect(),
            Block::Code { text, .. } => vec![text],
            Block::Table { header, rows } if header.is_empty() || rows.is_empty() => {
                std::iter::once(header)
                    .chain(rows)
                    .filter(|row| !row.is_empty())
                    .map(|row| match row.as_slice() {
                        [label, value] => format!("{label}: {value}"),
                        _ => row.join(" | "),
                    })
                    .collect()
            }
            Block::Table { header, rows } => rows
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .enumerate()
                        .map(
                            |(i, value)| match header.get(i).filter(|label| !label.is_empty()) {
                                Some(label) => format!("{label}: {value}"),
                                None => value,
                            },
                        )
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .collect(),
            Block::Heading { .. } | Block::Rule | Block::Image { .. } => continue,
        };
        for passage in passages {
            let mut remaining = passage.trim();
            while !remaining.is_empty() {
                let cap = 1024.min(zephium_core::work::MAX_WORK_TEXT_BYTES - bytes);
                if cap == 0 || paragraphs.len() == 16 {
                    partial = true;
                    break 'blocks;
                }
                let boundary = remaining.floor_char_boundary(cap.min(remaining.len()));
                if boundary == 0 {
                    partial = true;
                    break 'blocks;
                }
                let end = if boundary < remaining.len() {
                    remaining[..boundary]
                        .rfind(char::is_whitespace)
                        .filter(|&i| i > 0)
                        .unwrap_or(boundary)
                } else {
                    boundary
                };
                paragraphs.push(remaining[..end].to_owned());
                bytes += end;
                remaining = remaining[end..].trim_start();
            }
        }
    }
    if paragraphs.is_empty()
        || paragraphs.iter().all(|text| {
            let lower = text.trim().to_ascii_lowercase();
            lower.trim_end_matches(['.', '…']) == "loading"
                || lower.contains("enable javascript")
                || lower.contains("requires javascript")
        })
    {
        return Err(Failure::Unreadable);
    }
    Ok(Article {
        title: article.title,
        linked_data: doc.head().linked_data.clone(),
        paragraphs,
        partial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_outcomes_keep_the_origin_and_reason() {
        let origin = Url::parse("https://example.com:8443/read?q=value").unwrap();
        for (failure, expected) in [
            (Failure::LoginRequired, WorkReadFailure::LoginRequired),
            (Failure::Consent, WorkReadFailure::Consent),
            (Failure::Challenge, WorkReadFailure::Challenge),
            (Failure::Backoff, WorkReadFailure::RateLimited),
            (Failure::Denied, WorkReadFailure::Denied),
        ] {
            let read = outcome::<()>(&origin, Err(failure), None);
            assert_eq!(read.origin, origin.origin());
            assert!(matches!(read.outcome, Outcome::Blocked(reason) if reason == expected));
        }
        for failure in [Failure::Robots, Failure::Unreadable, Failure::ContentType] {
            assert!(matches!(
                outcome::<()>(&origin, Err(failure), None).outcome,
                Outcome::Render(_)
            ));
        }
        assert!(matches!(
            outcome(&origin, Ok(42), None).outcome,
            Outcome::Ready(42)
        ));
        let next = Url::parse("https://example.org/next").unwrap();
        assert!(
            matches!(outcome::<()>(&origin, Err(Failure::External), Some(&next)).outcome, Outcome::Redirect(url) if url == next)
        );
    }

    #[tokio::test]
    async fn article_fixture_reads_stop_at_access_walls_before_extraction() {
        struct Fixture(&'static str);
        impl crate::Fetcher for Fixture {
            fn fetch(
                &self,
                req: crate::FetchRequest,
            ) -> crate::Reading<Result<zephium_map::session::FetchResult, Failure>> {
                let (content_type, body) = if req.url.path() == "/robots.txt" {
                    ("text/plain", "User-agent: *\nAllow: /")
                } else {
                    ("text/html", self.0)
                };
                Box::pin(async move {
                    Ok(zephium_map::session::FetchResult {
                        final_url: req.url,
                        content_type: content_type.into(),
                        charset: None,
                        bytes: body.as_bytes().to_vec(),
                        truncated: false,
                    })
                })
            }
        }
        let url = Url::parse("https://example.com/article").unwrap();
        for (html, expected) in [
            ("<title>Sign in</title><form><input type='password'><button>Sign in</button></form>", Failure::LoginRequired),
            ("<h1>Before you continue</h1><button>Reject all</button>", Failure::Consent),
            ("<title>Just a moment</title><h1>Verify you are human</h1>", Failure::Challenge),
            ("<title>Access denied</title><h1>Access denied</h1>", Failure::Denied),
            ("<main><p>Loading</p></main>", Failure::Unreadable),
        ] {
            let result = read(&Fixture(html), &url, DocLimits::ARTICLE, article_text).await;
            assert_eq!(result.err(), Some(expected), "{html}");
        }
        let readable = "<title>Repair guide</title><main><article><h1>Repair guide</h1><p>Install the drive in an external USB enclosure to get started. The enclosure connects to the computer with the short cable provided in the box.</p><p>Copy your files once the drive appears in the sidebar.</p></article></main>";
        let article = read(&Fixture(readable), &url, DocLimits::ARTICLE, article_text)
            .await
            .unwrap();
        assert!(article
            .paragraphs
            .iter()
            .any(|text| text.contains("external USB enclosure")));
    }

    #[tokio::test]
    async fn robots_refusal_precedes_the_document_on_both_read_paths() {
        struct Denied;
        impl crate::Fetcher for Denied {
            fn fetch(
                &self,
                req: crate::FetchRequest,
            ) -> crate::Reading<Result<zephium_map::session::FetchResult, Failure>> {
                assert_eq!(req.url.path(), "/robots.txt");
                Box::pin(async move {
                    Ok(zephium_map::session::FetchResult {
                        final_url: req.url,
                        content_type: "text/plain".into(),
                        charset: None,
                        bytes: b"User-agent: *\nDisallow: /private".to_vec(),
                        truncated: false,
                    })
                })
            }
        }
        let url = Url::parse("https://example.com/private").unwrap();
        for limits in [DocLimits::ARTICLE, DocLimits::RESULTS] {
            assert_eq!(
                read(&Denied, &url, limits, |_| Ok(())).await,
                Err(Failure::Robots)
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_public_reads_end_within_the_page_deadline() {
        struct Stalled;
        impl crate::Fetcher for Stalled {
            fn fetch(
                &self,
                _: crate::FetchRequest,
            ) -> crate::Reading<Result<zephium_map::session::FetchResult, Failure>> {
                Box::pin(std::future::pending())
            }
        }
        let start = tokio::time::Instant::now();
        let url = Url::parse("https://example.com/article").unwrap();
        assert!(read(&Stalled, &url, DocLimits::ARTICLE, |_| Ok(()))
            .await
            .is_err());
        assert!(start.elapsed() <= DEADLINE);
    }

    #[test]
    fn pricing_tables_keep_the_context_for_each_value_and_the_page_offer() {
        let url = Url::parse("https://example.com/pricing").unwrap();
        let html = r#"<title>Launcher pricing</title>
            <script type="application/ld+json">{"@type":"SoftwareApplication","name":"Launcher","offers":{"price":24,"priceCurrency":"EUR"}}</script>
            <main><table><tr><th>Plan</th><th>Price</th></tr>
            <tr><td>Monthly</td><td>8 USD</td></tr><tr><td>Lifetime</td><td>34</td></tr></table></main>"#;
        let doc = Doc::from_html(&url, html.as_bytes(), None, DocLimits::ARTICLE).unwrap();
        let article = article_text(&doc).unwrap();
        assert_eq!(
            article.paragraphs,
            ["Plan: Monthly | Price: 8 USD", "Plan: Lifetime | Price: 34"]
        );
        assert!(article.linked_data[0].contains("priceCurrency"));
    }

    #[test]
    fn readable_prose_needs_no_renderer_but_a_script_shell_does() {
        let url = Url::parse("https://example.com/page").unwrap();
        let parse = |s: &str| Doc::from_html(&url, s.as_bytes(), None, DocLimits::ARTICLE).unwrap();
        let prose = "Doors open at nine on Thursday.";
        let page = article_text(&parse(&format!(
            "<title>Fixture</title><article><p>{prose}</p></article>"
        )))
        .unwrap();
        assert_eq!(page.title, "Fixture");
        assert_eq!(page.paragraphs, [prose.trim()]);
        assert!(article_text(&parse("<script>showPage()</script>")).is_err());
        assert!(article_text(&parse("<main><p>Loading…</p></main>")).is_err());
        let large = article_text(&parse(&format!(
            "<article><p>{}</p></article>",
            "A long sentence with many words. ".repeat(400)
        )))
        .unwrap();
        assert!(large.partial);
        assert!(large.paragraphs.iter().all(|text| text.len() <= 1024));
        assert!(
            large.paragraphs.iter().map(String::len).sum::<usize>()
                <= zephium_core::work::MAX_WORK_TEXT_BYTES
        );
    }
}
