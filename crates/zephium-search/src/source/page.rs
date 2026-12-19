use crate::*;
use std::time::Duration;
use url::Url;
use zephium_core::search::SearchEngine;
pub use zephium_map::session::Failure as PageFailure;
use zephium_map::{query::Confidence, read_query, read_results, FirstLayer, ResultsRead, Wall};
pub use zephium_map_driver::{inspect_results, Reading, ResultsPage, ResultsSource};
use zephium_map_driver::{parse_results_page, MAX_RESULTS_SOURCE_BYTES};

impl Request {
    pub fn engine_page(&self, engine: SearchEngine) -> Option<Url> {
        let mut url = engine.search(&self.query)?;
        let kind = match self.parts.as_slice() {
            [Kind::Image] => Kind::Image,
            [Kind::Video] => Kind::Video,
            _ => return address(&url).then_some(url),
        };
        match engine {
            SearchEngine::DuckDuckGo => {
                let tab = if kind == Kind::Image {
                    "images"
                } else {
                    "videos"
                };
                url.query_pairs_mut()
                    .append_pair("ia", tab)
                    .append_pair("iax", tab);
            }
            SearchEngine::Google => {
                url.query_pairs_mut()
                    .append_pair("udm", if kind == Kind::Image { "2" } else { "7" });
            }
            _ => {}
        }
        address(&url).then_some(url)
    }
}

fn media_tab(engine: SearchEngine, url: &Url) -> Option<Kind> {
    url.query_pairs().find_map(
        |(key, value)| match (engine, key.as_ref(), value.as_ref()) {
            (SearchEngine::DuckDuckGo, "ia", "images")
            | (SearchEngine::Google, "udm", "2")
            | (SearchEngine::Google, "tbm", "isch") => Some(Kind::Image),
            (SearchEngine::DuckDuckGo, "ia", "videos")
            | (SearchEngine::Google, "udm", "7")
            | (SearchEngine::Google, "tbm", "vid") => Some(Kind::Video),
            _ => None,
        },
    )
}

/// A continuation is only offered to the window displaying the original map.
impl HiddenPage<'_> {
    async fn load(&self, request: &Request) -> Result<FirstLayer> {
        let engine = self.engine;
        let url = request.engine_page(engine).ok_or(Error::Invalid)?;
        let query = request.query.clone();
        let media = media_tab(engine, &url);
        let page = tokio::time::timeout(Duration::from_secs(21), self.reader.load(url))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(failure)?;
        check_results_url(engine, &page.url, &query).map_err(failure)?;
        if media.is_some() && media != media_tab(engine, &page.url) {
            return Err(Error::Refused);
        }
        tokio::task::spawn_blocking(move || extract(page, engine, query))
            .await
            .map_err(|_| Error::Unavailable)?
    }

    pub async fn media(&self, original: &Subject, kind: Kind) -> Result<Subject> {
        if original.engine() != Some(self.engine)
            || !matches!(self.engine, SearchEngine::DuckDuckGo | SearchEngine::Google)
            || original.request.depth != Depth::Engine
            || !original.request.parts.is_empty()
            || original.hits().is_empty()
            || original.folded()
            || !matches!(kind, Kind::Image | Kind::Video)
        {
            return Err(Error::Refused);
        }
        let mut tab = original.request.clone();
        tab.parts = vec![kind];
        let layer = self.load(&tab).await?;
        let mut enriched = original.clone();
        collect(&mut enriched, layer, Some(kind), |_| {})?;
        Ok(enriched)
    }
}

/// A profile-bound reader of the committed DOM. The page never gets a
/// command channel, account token or the user's local matches.
pub struct HiddenPage<'a> {
    pub reader: &'a dyn ResultsSource,
    pub engine: SearchEngine,
}

/// Classify redirects without ever trusting a different page as results.
pub fn check_results_url(
    engine: SearchEngine,
    url: &Url,
    query: &str,
) -> std::result::Result<(), PageFailure> {
    if engine.shows_results_for(url, query) && address(url) {
        return Ok(());
    }
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    Err(
        if host.starts_with("consent.") || path.starts_with("/consent") {
            PageFailure::Consent
        } else if host.starts_with("accounts.")
            || host.starts_with("login.")
            || path.starts_with("/signin")
            || path.starts_with("/login")
        {
            PageFailure::LoginRequired
        } else if [
            "/sorry/",
            "/anomaly.js",
            "/captcha",
            "/challenge",
            "/cdn-cgi/challenge-platform/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        {
            PageFailure::Challenge
        } else {
            PageFailure::External
        },
    )
}

fn failure(f: PageFailure) -> Error {
    match f {
        PageFailure::Challenge => Error::Wall(Wall::Challenge),
        PageFailure::Consent => Error::Wall(Wall::Consent),
        PageFailure::LoginRequired => Error::Wall(Wall::LoginRequired),
        PageFailure::Offline => Error::Offline,
        PageFailure::Unreadable => Error::Wall(Wall::Unreadable),
        PageFailure::Limit => Error::Limit,
        PageFailure::Denied | PageFailure::External => Error::Refused,
        _ => Error::Unavailable,
    }
}

fn extract(page: ResultsPage, engine: SearchEngine, query: String) -> Result<FirstLayer> {
    if page.html.len() > MAX_RESULTS_SOURCE_BYTES {
        return Err(Error::Limit);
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

// The engine serves a thumbnail through an image proxy. Its query
// names the public raster, distinct from the tile's landing page.
fn thumbnail(engine: Option<SearchEngine>, source: Url) -> Option<Url> {
    if engine != Some(SearchEngine::DuckDuckGo)
        || source.host_str() != Some("external-content.duckduckgo.com")
        || !matches!(source.path(), "/iu" | "/iu/")
    {
        return Some(source);
    }
    let (_, raw) = source.query_pairs().find(|(k, _)| k == "u")?;
    let url = Url::parse(&raw).ok()?;
    (zephium_map_driver::media::admitted(&source) && zephium_map_driver::media::admitted(&url))
        .then_some(url)
}

fn collect(
    subject: &mut Subject,
    layer: FirstLayer,
    tab: Option<Kind>,
    mut publish: impl FnMut(&Subject),
) -> Result<()> {
    let engine = subject.engine();
    let subject_name = subject.request.query.clone();
    let subject_videos = subject.request.accepts(Kind::Video);
    let videos_only = tab == Some(Kind::Video)
        || subject.request.parts == [Kind::Video]
            && matches!(
                subject.engine(),
                Some(SearchEngine::DuckDuckGo | SearchEngine::Google)
            );
    let prefix = match tab {
        Some(Kind::Image) => "picture",
        Some(Kind::Video) => "video",
        _ => "page",
    };
    let mut rank = 0;
    let mut videos = layer.video;
    let mut social = layer.social;
    let mut add = |url: Url,
                   title: String,
                   kind: Kind,
                   text: Option<String>,
                   picture: Option<Picture>,
                   evidence: Evidence,
                   brand: zephium_map::results::ResultBrand|
     -> Result<()> {
        if tab.is_some_and(|t| t != kind) || !subject.request.accepts(kind) {
            return Ok(());
        }
        rank += 1;
        let (mut published, text) = super::date::split(text);
        let mut facts = Vec::new();
        if kind == Kind::Video {
            if let Some(duration) = brand.duration {
                facts.push(Fact {
                    name: "duration".into(),
                    value: Value::Text(duration),
                    unit: None,
                    as_of: None,
                    source: None,
                });
            }
            published = brand.age.or(published);
        }
        let item = Item {
            id: format!("{prefix}-{rank}"),
            site: Site {
                name: brand
                    .site
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| url.host_str().unwrap_or_default().into()),
                icon: match brand.icon {
                    zephium_map::results::ResultIcon::Source(icon) if address(&icon) => {
                        Some((*icon).clone())
                    }
                    _ => None,
                },
            },
            kind,
            title,
            url,
            picture,
            text,
            keep: Keep::Session,
            published,
            facts,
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
        } else if subject_videos && let Some(i) = videos.iter().position(|v| v.url == row.url) {
            videos.remove(i);
            Kind::Video
        } else if videos_only {
            Kind::Video
        } else {
            Kind::Web
        };
        let text = layer
            .featured
            .as_ref()
            .filter(|f| f.cites.page_match() == row.key.page_match())
            .map(|f| f.text.clone())
            .or(row.snippet);
        social.retain(|p| p.url != row.url);
        add(row.url, row.title, kind, text, None, evidence, row.brand)?;
        for link in row.sitelinks {
            add(
                link.url,
                link.title,
                Kind::Web,
                None,
                None,
                Evidence::SiteLink,
                Default::default(),
            )?;
        }
    }
    for profile in social {
        let title = profile
            .url
            .host_str()
            .unwrap_or_default()
            .trim_start_matches("www.")
            .to_owned();
        add(
            profile.url,
            title,
            Kind::Web,
            None,
            None,
            Evidence::Related,
            Default::default(),
        )?;
    }
    for video in videos {
        add(
            video.url,
            video.title,
            Kind::Video,
            None,
            None,
            Evidence::Media,
            Default::default(),
        )?;
    }
    for image in layer.images {
        let Some(url) = thumbnail(engine, image.source) else {
            continue;
        };
        let picture = Picture {
            url,
            width: None,
            height: None,
            shape: None,
        };
        add(
            image.destination,
            if image.title.trim().is_empty() {
                subject_name.clone()
            } else {
                image.title
            },
            Kind::Image,
            None,
            Some(picture),
            Evidence::Media,
            Default::default(),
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
        if request.depth != Depth::Engine {
            return Err(Error::Refused);
        }
        let mut subject = Subject::new(request)?;
        subject.engine = Some(self.engine);

        subject.expected = [Kind::Web, Kind::Discussion, Kind::Video, Kind::Image]
            .into_iter()
            .filter(|k| subject.request.accepts(*k))
            .collect();
        publish(&subject);
        let layer = self.load(&subject.request).await?;
        subject.expected.clear();
        collect(&mut subject, layer, None, publish)?;
        Ok(subject)
    }
}

#[test]
fn nested_thumbnails_still_require_a_public_address() {
    for address in [
        "https://127.0.0.1/image",
        "https://local.internal/image",
        "https://user@example.org/image",
        "https://example.org:8080/image",
        "http://example.org/image",
        "file:///image",
        "/relative",
    ] {
        let mut wrapper = Url::parse("https://external-content.duckduckgo.com/iu/").unwrap();
        wrapper.query_pairs_mut().append_pair("u", address);
        assert!(thumbnail(Some(SearchEngine::DuckDuckGo), wrapper).is_none());
    }
}
