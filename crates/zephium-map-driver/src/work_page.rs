//! Anonymous Work reads share the map's route, robots policy and transfer limits.
use crate::{media, PublicIo};
use std::time::Duration;
use url::Url;
use zephium_core::{
    search::SearchEngine,
    work::search::{WorkSearchHit, WorkSearchPage, WorkSearchWall},
};
use zephium_map::{reading::Block, session::Failure, Doc, DocLimits, ResultsRead, Wall};
use zephium_public_fetch::PublicReader;

pub const DEADLINE: Duration = Duration::from_secs(15);

pub enum Read<T> {
    Ready(T),
    Redirect(Url),
    Render,
    Refused,
}

pub struct Article {
    pub title: String,
    pub paragraphs: Vec<String>,
    pub partial: bool,
}

fn outcome<T>(result: Result<T, Failure>, redirect: Option<&Url>) -> Read<T> {
    if let Some(target) = redirect {
        return Read::Redirect(target.clone());
    }
    match result {
        Ok(value) => Read::Ready(value),
        Err(Failure::Unreadable | Failure::ContentType | Failure::Robots) => Read::Render,
        Err(_) => Read::Refused,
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
        return Read::Refused;
    };
    let io = PublicIo::for_work_document(reader, url);
    let result = read(&io, url, DocLimits::RESULTS, move |doc| {
        Ok(
            match zephium_map::read_results(engine, doc.page().host_str(), &query, doc) {
                ResultsRead::FirstLayer { layer } => WorkSearchPage::Results(
                    layer
                        .organic
                        .into_iter()
                        .filter(|row| public_citation(&row.url))
                        .take(8)
                        .map(|row| WorkSearchHit {
                            url: row.url.to_string(),
                            title: row.title,
                            snippet: row.snippet,
                        })
                        .collect(),
                ),
                ResultsRead::Wall { wall } => WorkSearchPage::Wall(match wall {
                    Wall::Challenge => WorkSearchWall::Challenge,
                    Wall::Consent => WorkSearchWall::Consent,
                    Wall::NoResults => WorkSearchWall::NoResults,
                    Wall::Unreadable => WorkSearchWall::Unreadable,
                }),
            },
        )
    })
    .await
    .or_else(|failure| match failure {
        Failure::Challenge => Ok(WorkSearchPage::Wall(WorkSearchWall::Challenge)),
        Failure::Consent => Ok(WorkSearchPage::Wall(WorkSearchWall::Consent)),
        Failure::NoResults => Ok(WorkSearchPage::Wall(WorkSearchWall::NoResults)),
        other => Err(other),
    });
    match result {
        Ok(WorkSearchPage::Wall(WorkSearchWall::Unreadable)) => Read::Render,
        Ok(WorkSearchPage::Results(ref hits)) if hits.is_empty() => Read::Render,
        other => outcome(other, io.refused_redirect()),
    }
}

pub async fn article(reader: &PublicReader, url: &Url) -> Read<Article> {
    let io = PublicIo::for_work_document(reader, url);
    outcome(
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
            Block::Table { .. } => return Err(Failure::Unreadable),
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
        paragraphs,
        partial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_reader_policy_or_unreadable_document_requests_native_fallback() {
        for failure in [Failure::Robots, Failure::Unreadable, Failure::ContentType] {
            assert!(matches!(outcome::<()>(Err(failure), None), Read::Render));
        }
        for failure in [
            Failure::External,
            Failure::Timeout,
            Failure::Backoff,
            Failure::Limit,
        ] {
            assert!(matches!(outcome::<()>(Err(failure), None), Read::Refused));
        }
        let next = Url::parse("https://example.com/next").unwrap();
        assert!(
            matches!(outcome::<()>(Err(Failure::External), Some(&next)), Read::Redirect(url) if url == next)
        );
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
