use crate::*;
use std::time::Duration;
use url::Url;
use zephium_core::search::SearchEngine;
pub use zephium_map::session::Failure as PageFailure;
use zephium_map::{
    query::Confidence,
    read_query,
    results::{read_browser_results as read_results, Row},
    FirstLayer, ResultsRead, Wall,
};
use zephium_map_driver::{parse_results_page, MAX_RESULTS_SOURCE_BYTES};
pub use zephium_map_driver::{
    IllustratedPage, OpenResults, PagePictures, PageTile, Reading, ResultsPage, ResultsSource,
};

pub use zephium_map_driver::ResultsInspection;

/// What the reader puts before a page that has something to show already.
pub(crate) const FILLING: &str = "<!--filling-->";

pub fn inspect_results(page: &ResultsPage, engine: SearchEngine, query: &str) -> ResultsInspection {
    let mut inspection = zephium_map_driver::inspect_results(page, engine, query);
    if inspection.pending
        && engine == SearchEngine::Google
        && !page.html.starts_with("<!--loading-->")
        && answers::read_answers(page, query)
            .is_ok_and(|found| found.iter().any(answers::Answer::stands_alone))
    {
        inspection.pending = false;
    }
    inspection
}

/// How far the first page of the default engine has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Come {
    /// Its rows, with everything that belongs to them.
    Whole,
    /// Rows or an answer. Pictures and prices are still on the way.
    Filling,
    /// It is complete, and nothing on it is known here.
    Unknown,
    Nothing,
}

pub fn come(html: &str) -> Come {
    if html.starts_with("<main><article>") {
        Come::Whole
    } else if html.starts_with("<!--settled-->") {
        Come::Unknown
    } else if html.starts_with(FILLING) {
        Come::Filling
    } else {
        Come::Nothing
    }
}

/// Whether the engine first wants to know about its cookies, by what its page
/// says in short.
pub fn asks_about_cookies(html: &str) -> bool {
    html == "<main><p>Before you continue</p></main>"
}

/// How far a page of any engine has come that a person has open.
pub fn come_open(page: &ResultsPage, engine: SearchEngine, query: &str) -> Come {
    if check_results_url(engine, &page.url, query).is_err() {
        return Come::Nothing;
    }
    if engine == SearchEngine::Google {
        return come(&page.html);
    }
    let read = (|| {
        let doc = parse_results_page(page).ok()?;
        let words = read_query(query).ok()?;
        Some(read_results(engine, page.url.host_str(), &words, &doc))
    })();
    match read {
        Some(ResultsRead::FirstLayer { .. }) => Come::Whole,
        _ => Come::Nothing,
    }
}

/// Only committed external pages can become cards. Reject other engine
/// hops, ad targets, credentials and non-public destinations.
pub fn result_destination(raw: &str) -> Option<Url> {
    if raw.len() > zephium_core::navigation::MAX_URL_BYTES {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if matches!(
        url.host_str(),
        Some("consent.google.com" | "accounts.google.com" | "sorry.google.com")
    ) || !address(&url)
        || !zephium_public_fetch::guard::public_target(&url)
    {
        return None;
    }
    let direct = zephium_map::results::result_link(SearchEngine::Google, &url)?;
    (direct.host_str() == url.host_str()
        && direct.path() == url.path()
        && direct.query() == url.query())
    .then_some(url)
}

/// So many pages are on one page of an engine.
const NEXT: u16 = 10;

/// Budget for optional page details and artwork from submission, leaving
/// room for the last layout pass before the four-second mark.
pub const MAP_READ_BUDGET: Duration = Duration::from_millis(3650);
/// A grid can need nearly four seconds before it can paint.
pub const TAB_TIMEOUT: Duration = Duration::from_secs(8);

impl Request {
    pub fn engine_page(&self, engine: SearchEngine) -> Option<Url> {
        let mut url = engine.search(&self.query)?;
        self.localize(engine, &mut url);
        let kind = match self.parts.as_slice() {
            [Kind::Image] => Kind::Image,
            [Kind::Video] => Kind::Video,
            [Kind::News] if engine == SearchEngine::Google => Kind::News,
            _ => {
                if self.after > 0 && engine == SearchEngine::Google {
                    let after = self.after.to_string();
                    url.query_pairs_mut().append_pair("start", &after);
                }
                return address(&url).then_some(url);
            }
        };
        match engine {
            SearchEngine::Google if kind == Kind::News => {
                url.query_pairs_mut().append_pair("tbm", "nws");
            }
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

/// Only capture what fits on the map. One photograph may lead the subject
/// instead of appearing in the gallery. A dedicated grid opens in full.
pub fn tile_limit(engine: SearchEngine, url: &Url, continuation: bool) -> usize {
    match media_tab(engine, url) {
        Some(Kind::Video) if continuation => 2,
        Some(Kind::Image) if continuation => 6,
        Some(_) => 12,
        None => 0,
    }
}

struct Loaded {
    layer: FirstLayer,
    pieces: Vec<crate::Piece>,
    shown: Vec<Shown>,
    tiles: Vec<PageTile>,
    answers: Vec<answers::Answer>,
    pictures: Option<PagePictures>,
}

fn alone(words: &str, kind: Kind) -> Request {
    let mut tab = Request::new(words, crate::Mode::Everything);
    tab.system_languages();
    tab.parts = vec![kind];
    tab
}

/// A continuation is only offered to the window displaying the original map.
impl HiddenPage<'_> {
    async fn load(&self, request: &Request, continuation: bool) -> Result<Loaded> {
        let engine = self.engine;
        let url = request.engine_page(engine).ok_or(Error::Invalid)?;
        let query = request.query.clone();
        let media = media_tab(engine, &url);
        let ((page, tiles), pictures) = tokio::time::timeout(
            if media.is_some() {
                TAB_TIMEOUT
            } else if engine == SearchEngine::Google {
                Duration::from_secs(6)
            } else {
                Duration::from_secs(21)
            },
            self.reader.open(url, continuation),
        )
        .await
        .map_err(|_| Error::Unavailable)?
        .map_err(failure)?;
        check_results_url(engine, &page.url, &query).map_err(failure)?;
        if media.is_some() && media != media_tab(engine, &page.url) {
            return Err(Error::Refused);
        }
        let language = request.language.clone();
        let whole = request.parts.is_empty() && !continuation;
        let news = request.parts == [Kind::News];
        let general = engine == SearchEngine::Google && (request.parts.is_empty() || news);
        let loaded = tokio::task::spawn_blocking(move || {
            let answers = if general {
                answers::read_answers(&page, &query)?
            } else {
                Vec::new()
            };
            // All it holds are the stories, which are read by now, and in its
            // rows the marks of the papers.
            if news {
                let rows = extract(page, engine, query).map(|(layer, _)| layer);
                let loaded = Loaded {
                    layer: rows.unwrap_or_default(),
                    pieces: Vec::new(),
                    shown: Vec::new(),
                    tiles,
                    answers,
                    pictures: None,
                };
                return Ok((Ok(loaded), None));
            }
            let mut broken = None;
            let pieces = match media {
                Some(Kind::Image) => crate::spread::pieces(&page.html),
                _ => Vec::new(),
            };
            let read = extract(page, engine, query).and_then(|(layer, shown)| {
                broken = super::health::judge(&layer).filter(|_| whole);
                match broken {
                    Some(_) => Err(Error::Wall(Wall::Unreadable)),
                    None => Ok((layer, shown)),
                }
            });
            let found = match read {
                Err(Error::Wall(Wall::Unreadable))
                    if !pieces.is_empty() || answers.iter().any(answers::Answer::stands_alone) =>
                {
                    Ok(Default::default())
                }
                read => read,
            };
            let found = found.map(|(mut layer, shown)| {
                super::languages::prefer(&mut layer, &language);
                Loaded {
                    layer,
                    pieces,
                    shown,
                    tiles,
                    answers,
                    pictures,
                }
            });
            Ok((found, broken))
        });
        let (found, broken) = loaded.await.map_err(|_| Error::Unavailable)??;
        if let Some(broken) = broken {
            self.reader.misread(broken.label());
        }
        found
    }

    /// Pictures of something by its name alone, with no search before them.
    pub async fn pictures(&self, name: &str) -> Result<Vec<crate::Piece>> {
        Ok(self.load(&alone(name, Kind::Image), true).await?.pieces)
    }

    /// The same for what can be watched.
    pub async fn films(&self, about: &str) -> Result<Vec<crate::Piece>> {
        let page = Self {
            reader: self.reader,
            engine: self.engine,
        };
        let found = page.search(alone(about, Kind::Video), Access::Ordinary, |_| {});
        let sheet = crate::Sheet::new(&found.await?);
        Ok(sheet.clips.iter().map(crate::Piece::of_clip).collect())
    }

    pub async fn media(&self, original: &Subject, kind: Kind) -> Result<Subject> {
        self.read_tab(original, kind).await?.extend(original)
    }

    /// All pictures or videos of what `original` was about.
    pub async fn spread(&self, original: &Subject, kind: Kind) -> Result<(crate::Spread, Subject)> {
        match kind {
            Kind::News => return self.stories(original).await,
            Kind::Web => return self.rest(original).await,
            _ => {}
        }
        let mut original = original.clone();
        let asked = original.request.clone();
        original.request.query = original.spread_query(kind);
        let tab = self.read_tab(&original, kind).await?;
        let mut pieces = tab.pieces.clone();
        // What was only read of the rows.
        let mut found = tab.extend(&original)?;
        found.request = asked;
        if pieces.is_empty() {
            let sheet = crate::Sheet::new(&found);
            pieces = match kind {
                Kind::Image => sheet.shots.iter().map(crate::Piece::of_shot).collect(),
                _ => sheet.clips.iter().map(crate::Piece::of_clip).collect(),
            };
        }
        if pieces.is_empty() {
            return Err(Error::Unavailable);
        }
        let all = crate::Spread {
            kind,
            pieces,
            subject: std::sync::Arc::new(found.clone()),
        };
        Ok((all, found))
    }

    /// Whether another page of the same search may be asked for.
    fn goes_on(&self, original: &Subject) -> bool {
        original.engine() == Some(self.engine)
            && matches!(self.engine, SearchEngine::DuckDuckGo | SearchEngine::Google)
            && original.request.depth == Depth::Engine
            && original.request.parts.is_empty()
            && !original.hits().is_empty()
            && !original.folded()
    }

    /// The pages that come after those of `original`, together with them.
    async fn rest(&self, original: &Subject) -> Result<(crate::Spread, Subject)> {
        if self.engine != SearchEngine::Google || !self.goes_on(original) {
            return Err(Error::Refused);
        }
        let mut next = original.request.clone();
        next.after = NEXT;
        let more = self.load(&next, true).await?;
        let mut found = original.clone();
        let had = found.hits().len();
        collect(&mut found, more.layer, None)?;
        if found.hits().len() == had {
            return Err(Error::Unavailable);
        }
        let tiles = more.tiles.into_iter().map(std::sync::Arc::new);
        found.tiles.extend(tiles);
        let pages = crate::Sheet::new(&found).pages;
        let pages = pages.iter().filter(|page| !page.is_story);
        let all = crate::Spread {
            kind: Kind::Web,
            pieces: pages.map(crate::Piece::of_page).collect(),
            subject: std::sync::Arc::new(found.clone()),
        };
        Ok((all, found))
    }

    /// All that happened of late with what `original` was about.
    async fn stories(&self, original: &Subject) -> Result<(crate::Spread, Subject)> {
        if self.engine != SearchEngine::Google || !self.goes_on(original) {
            return Err(Error::Refused);
        }
        let mut tab = original.request.clone();
        tab.parts = vec![Kind::News];
        let news = self.load(&tab, false).await?;
        let mut pages = crate::Sheet::stories(&news.answers);
        if pages.is_empty() {
            return Err(Error::Unavailable);
        }
        // Its rows have the marks of the papers and a small picture of each.
        let mut rows = Subject::new(original.request.clone())?;
        let _ = collect(&mut rows, news.layer, None);
        for page in pages.iter_mut().filter(|page| page.picture.is_none()) {
            let mut shown = rows.shown.iter();
            let own = shown.find(|shown| shown.of.as_ref() == Some(&page.url));
            page.picture = own.map(|shown| crate::Picture {
                url: shown.picture.clone(),
                width: None,
                height: None,
                shape: None,
            });
        }
        let pieces = pages.iter().map(crate::Piece::of_page).collect();
        let mut found = original.clone();
        let told = original.answers().iter().cloned().chain(news.answers);
        found.answers = told.collect::<Vec<_>>().into();
        found.stills = rows.take_stills();
        let tiles = news.tiles.into_iter().map(std::sync::Arc::new);
        found
            .tiles
            .extend(rows.take_tiles().into_iter().chain(tiles));
        let all = crate::Spread {
            kind: Kind::News,
            pieces,
            subject: std::sync::Arc::new(found.clone()),
        };
        Ok((all, found))
    }

    pub async fn read_tab(&self, original: &Subject, kind: Kind) -> Result<MediaTab> {
        if !self.goes_on(original) || !matches!(kind, Kind::Image | Kind::Video) {
            return Err(Error::Refused);
        }
        let mut tab = original.request.clone();
        tab.parts = vec![kind];
        let Loaded {
            layer,
            tiles,
            pieces,
            ..
        } = self.load(&tab, true).await?;
        Ok(MediaTab {
            pieces,
            request: original.request.clone(),
            engine: self.engine,
            kind,
            layer,
            tiles,
        })
    }
}

impl Subject {
    fn spread_query(&self, kind: Kind) -> String {
        if kind != Kind::Image {
            return self.request.query.clone();
        }
        let sort =
            crate::form::Form::of(&crate::Sheet::new(self), crate::form::Computer::here()).sort;
        crate::spread::pictures_of(&self.request, sort)
    }

    /// The same tab the wall asked for, opened by the person.
    pub fn spread_page(&self, kind: Kind) -> Option<Url> {
        let mut request = self.request.clone();
        request.query = self.spread_query(kind);
        request.parts = vec![kind];
        request.engine_page(self.engine()?)
    }
}

/// Independently completed tabs can be applied in either order.
pub struct MediaTab {
    request: Request,
    engine: SearchEngine,
    kind: Kind,
    layer: FirstLayer,
    tiles: Vec<PageTile>,
    pieces: Vec<crate::Piece>,
}
impl MediaTab {
    pub fn extend(self, original: &Subject) -> Result<Subject> {
        if original.engine() != Some(self.engine)
            || original.request != self.request
            || original.folded()
        {
            return Err(Error::Refused);
        }
        let mut enriched = original.clone();
        collect(&mut enriched, self.layer, Some(self.kind))?;
        enriched
            .tiles
            .extend(self.tiles.into_iter().map(std::sync::Arc::new));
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

fn extract(
    page: ResultsPage,
    engine: SearchEngine,
    query: String,
) -> Result<(FirstLayer, Vec<Shown>)> {
    if page.html.len() > MAX_RESULTS_SOURCE_BYTES {
        return Err(Error::Limit);
    }
    let doc = parse_results_page(&page).map_err(|_| Error::Protocol)?;
    let words = read_query(&query).map_err(|_| Error::Invalid)?;
    match read_results(engine, page.url.host_str(), &words, &doc) {
        ResultsRead::FirstLayer { layer } => Ok((layer, super::shown::read(engine, &doc))),
        ResultsRead::Wall {
            wall: Wall::NoResults,
        } => Ok(Default::default()),
        ResultsRead::Wall { wall } => {
            #[cfg(feature = "check-pages")]
            if wall == Wall::Unreadable {
                crate::capture::unreadable(&query, &page.html);
            }
            Err(Error::Wall(wall))
        }
    }
}

fn collect(subject: &mut Subject, layer: FirstLayer, tab: Option<Kind>) -> Result<()> {
    let general = subject.request.parts.is_empty();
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
    let mut stills = Vec::new();
    // A page draws the mark of a site only for the rows it has shown.
    let mut marks: Vec<(String, Vec<u8>)> = Vec::new();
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
        let (mut published, mut text) = super::date::split(text);
        let mut facts = Vec::new();
        let mut fact = |name: &str, value: String| {
            facts.push(Fact {
                name: name.into(),
                value: Value::Text(value),
                unit: None,
                as_of: None,
                source: None,
            });
        };
        let mut picture = picture;
        if kind == Kind::Video {
            for (name, value) in [("duration", brand.duration), ("views", brand.views)] {
                if let Some(value) = value {
                    fact(name, value);
                }
            }
            published = brand.age.or(published);
            // The landing link identifies the captured frame, even for an inline image.
            if brand.clip.is_some() {
                picture = Some(Picture {
                    url: url.clone(),
                    width: None,
                    height: None,
                    shape: None,
                });
            }
        }
        if kind == Kind::Image
            && let Some((w, h)) = brand.size
        {
            fact("size", format!("{w} × {h}"));
        }
        let mut site = brand.site.filter(|s| !s.trim().is_empty());
        if let Some(line) = &brand.beside {
            let told = super::row::beside(brand.row, line);
            published = told.when.or(published);
            site = site.or(match (told.site, told.by) {
                (Some(site), Some(by)) => Some(format!("{site} · {by}")),
                (site, _) => site,
            });
        }
        if let Some(note) = &brand.note {
            let noted = super::row::under(note);
            if let Some((rating, votes)) = noted.rating {
                fact("rating", rating);
                fact("votes", votes);
            }
            if let Some(price) = noted.price {
                fact("costs", price);
            }
            if let Some(rest) = noted.rest {
                fact("offers", rest);
            }
            text = text.or(noted.answer);
        }
        if let Some(line) = brand.shown_address {
            // Under some titles stands how many follow or wrote, and when.
            published = published.or(super::row::beside(Default::default(), &line).when);
            fact("address", line);
        }
        if let Some(still) = brand.still.and_then(|raw| super::Still::new(&url, &raw)) {
            stills.push(Shown {
                name: String::new(),
                picture: still.url.clone(),
                of: Some(url.clone()),
            });
            subject.stills.push(still);
        }
        // Keep captured marks with session pixels. They belong to this
        // exact row, never to the redirect service's origin.
        let mark = match &brand.icon {
            zephium_map::results::ResultIcon::Source(mark) => mark
                .path()
                .strip_prefix(zephium_core::icon::RGBA32_MIME)
                .and_then(|s| s.strip_prefix(";base64,"))
                .and_then(zephium_core::icon::decode_rgba32),
            _ => None,
        };
        let known = |marks: &[(String, Vec<u8>)]| {
            let same = marks.iter().find(|(of, _)| site.as_ref() == Some(of));
            same.map(|(_, rgba)| rgba.clone())
        };
        if let (Some(mark), Some(site)) = (&mark, &site)
            && known(&marks).is_none()
        {
            marks.push((site.clone(), mark.clone()));
        }
        if matches!(kind, Kind::Web | Kind::News)
            && is_result_redirect(&url)
            && let Some(rgba) = mark.or_else(|| known(&marks))
        {
            let side = zephium_core::icon::ICON_SIDE as u32;
            subject.tiles.push(std::sync::Arc::new(PageTile {
                url: url.clone(),
                width: side,
                height: side,
                rgba,
            }));
        }
        let item = Item {
            id: format!("{prefix}-{rank}"),
            site: Site {
                name: site.unwrap_or_else(|| {
                    if is_result_redirect(&url) {
                        "Web result".into()
                    } else {
                        url.host_str().unwrap_or_default().into()
                    }
                }),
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
            match subject.append(vec![Record {
                source: FromSource::Page,
                part: kind,
                rank,
                item,
                evidence,
            }]) {
                Ok(()) => (),
                // The page is untrusted. A rejected row cannot invalidate
                // its neighbours. All other errors still stop collection.
                Err(Error::Protocol) => (),
                Err(Error::Limit) if !subject.hits().is_empty() => (),
                Err(e) => return Err(e),
            }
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
        } else if videos_only || row.brand.row == Row::Video && subject_videos {
            Kind::Video
        } else if row.brand.row == Row::Post {
            Kind::Discussion
        } else if row.brand.row == Row::Story {
            Kind::News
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
        if image.title.trim().is_empty() && general {
            continue;
        }
        let picture = Picture {
            url: image.source,
            width: image.brand.size.map(|s| s.0),
            height: image.brand.size.map(|s| s.1),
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
            image.brand,
        )?;
    }
    if !stills.is_empty() {
        subject.shown = subject.shown.iter().cloned().chain(stills).collect();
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
        // What happened stands on a page of its own, and is there first.
        let mut stories = Vec::new();
        if self.engine == SearchEngine::Google && subject.asks_for_news() {
            let mut tab = subject.request.clone();
            tab.parts = vec![Kind::News];
            match self.load(&tab, false).await {
                Ok(news) => {
                    stories = news.answers;
                    let mut rows = Subject::new(subject.request.clone())?;
                    // Rows that say too little still have their marks.
                    let _ = collect(&mut rows, news.layer, None);
                    subject.tiles = rows.take_tiles();
                }
                // Nobody asks twice where the engine wants to see a person.
                Err(e @ Error::Wall(Wall::Challenge | Wall::Consent)) => return Err(e),
                Err(_) => {}
            }
            if !stories.is_empty() {
                subject.answers = stories.clone().into();
                publish(&subject);
            }
        }
        // Retry only unreadable web results, never a challenge, a refusal,
        // a media tab or a page which has already published rows.
        let loaded = tokio::time::timeout(Duration::from_secs(21), async {
            let first = self.load(&subject.request, false).await;
            if self.engine != SearchEngine::Google
                && subject.request.parts.is_empty()
                && matches!(first, Err(Error::Wall(Wall::Unreadable)))
            {
                self.load(&subject.request, false).await
            } else {
                first
            }
        })
        .await
        .map_err(|_| Error::Unavailable)
        .flatten();
        let Loaded {
            layer,
            shown,
            tiles,
            mut answers,
            pictures,
            ..
        } = match loaded {
            // The news are there, and nothing else has to be.
            Err(_) if !stories.is_empty() => {
                subject.expected.clear();
                return Ok(subject);
            }
            loaded => loaded?,
        };
        for answer in &answers {
            let stills: Vec<_> = match answer {
                answers::Answer::Places(all) => all.iter().map(|one| &one.still).collect(),
                answers::Answer::Wares(all) => all.iter().map(|one| &one.still).collect(),
                _ => continue,
            };
            subject.stills.extend(stills.into_iter().flatten().cloned());
        }
        let pictures = pictures.and_then(|pictures| {
            subject.awaits = answers::from_page(&mut answers);
            (!subject.awaits.is_empty()).then_some(pictures)
        });
        subject.answers = stories.into_iter().chain(answers).collect();
        subject.shown = shown.into();
        let tiles = tiles.into_iter().map(std::sync::Arc::new);
        subject.tiles.extend(tiles);
        subject.expected.clear();
        // All of it is there at once, and nobody is shown a part.
        let whole = collect(&mut subject, layer, None);
        publish(&subject);
        whole?;
        // Its words wait for nothing, and the page closes behind these.
        if let Some(pictures) = pictures {
            let asked = std::mem::take(&mut subject.awaits);
            let came = pictures(asked).await.into_iter();
            subject.tiles.extend(came.map(std::sync::Arc::new));
        }
        Ok(subject)
    }
}
