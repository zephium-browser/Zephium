use crate::*;
use std::time::Duration;
use url::Url;
use zephium_core::search::SearchEngine;
pub use zephium_map::session::Failure as PageFailure;
use zephium_map::{query::Confidence, read_query, read_results, FirstLayer, ResultsRead, Wall};
pub use zephium_map_driver::{inspect_results, Reading, ResultsPage, ResultsSource};
use zephium_map_driver::{parse_results_page, MAX_RESULTS_SOURCE_BYTES};

/// A profile-bound reader of the committed DOM. The page never gets a
/// command channel, account token or the user's local matches.
pub struct HiddenPage<'a> {
    pub reader: &'a dyn ResultsSource,
    pub engine: SearchEngine,
}

fn extract(page: ResultsPage, engine: SearchEngine, query: String) -> Result<FirstLayer> {
    if page.html.len() > MAX_RESULTS_SOURCE_BYTES {
        return Err(Error::Limit);
    }
    if !engine.shows_results_for(&page.url, &query) || !address(&page.url) {
        return Err(Error::Refused);
    }
    let doc = parse_results_page(&page).map_err(|_| Error::Protocol)?;
    let query = read_query(&query).map_err(|_| Error::Invalid)?;
    match read_results(engine, page.url.host_str(), &query, &doc) {
        ResultsRead::FirstLayer { layer } => Ok(layer),
        ResultsRead::Wall {
            wall: Wall::NoResults,
        } => Ok(FirstLayer::default()),
        ResultsRead::Wall { wall } => Err(Error::Wall(wall)),
    }
}

fn collect(
    subject: &mut Subject,
    layer: FirstLayer,
    mut publish: impl FnMut(&Subject),
) -> Result<()> {
    let mut rank = 0;
    let mut add = |url: Url,
                   title: String,
                   kind: Kind,
                   text: Option<String>,
                   picture: Option<Picture>,
                   evidence: Evidence|
     -> Result<()> {
        if !subject.request.accepts(kind) {
            return Ok(());
        }
        rank += 1;
        let item = Item {
            id: format!("page-{rank}"),
            site: Site {
                name: url.host_str().unwrap_or_default().into(),
                icon: None,
            },
            kind,
            title,
            url,
            picture,
            text,
            keep: Keep::Session,
            published: None,
            facts: vec![],
            about: vec![],
        };
        if item.valid() {
            subject.append(vec![Record {
                source: FromSource::Page,
                part: kind,
                rank,
                item,
                evidence,
            }])?;
            publish(subject);
        }
        Ok(())
    };
    for (i, row) in layer.organic.into_iter().enumerate() {
        let official = row.official.filter(|o| o.confidence == Confidence::High);
        let evidence = if let Some(o) = official {
            Evidence::Domain {
                first: i == 0,
                sitelinks: o.evidence.sitelinks,
                panel: o.evidence.panel_website,
            }
        } else if row.discussion {
            Evidence::Discussion
        } else {
            Evidence::Ranked
        };
        let kind = if row.discussion {
            Kind::Discussion
        } else {
            Kind::Web
        };
        add(row.url, row.title, kind, row.snippet, None, evidence)?;
        for link in row.sitelinks {
            add(
                link.url,
                link.title,
                Kind::Web,
                None,
                None,
                Evidence::SiteLink,
            )?;
        }
    }
    for video in layer.video {
        add(
            video.url,
            video.title,
            Kind::Video,
            None,
            None,
            Evidence::Media,
        )?;
    }
    for image in layer.images {
        let picture = Picture {
            url: image.source,
            width: None,
            height: None,
            shape: None,
        };
        add(
            image.destination,
            image.title,
            Kind::Image,
            None,
            Some(picture),
            Evidence::Media,
        )?;
    }
    Ok(())
}

impl Source for HiddenPage<'_> {
    async fn search(
        self,
        request: Request,
        _access: Access,
        mut publish: impl FnMut(&Subject) + Send,
    ) -> Result<Subject> {
        let mut subject = Subject::new(request)?;
        let query = subject.request.query.clone();
        let engine = self.engine;
        let url = engine.search(&query).ok_or(Error::Invalid)?;
        subject.expected = [Kind::Web, Kind::Discussion, Kind::Video, Kind::Image]
            .into_iter()
            .filter(|k| subject.request.accepts(*k))
            .collect();
        publish(&subject);
        let page = tokio::time::timeout(Duration::from_secs(21), self.reader.load(url))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|f| match f {
                PageFailure::Challenge => Error::Wall(Wall::Challenge),
                PageFailure::Consent => Error::Wall(Wall::Consent),
                PageFailure::LoginRequired => Error::Wall(Wall::LoginRequired),
                PageFailure::Limit => Error::Limit,
                PageFailure::Denied | PageFailure::External => Error::Refused,
                _ => Error::Unavailable,
            })?;
        let layer = tokio::task::spawn_blocking(move || extract(page, engine, query))
            .await
            .map_err(|_| Error::Unavailable)??;
        collect(&mut subject, layer, publish)?;
        Ok(subject)
    }
}
