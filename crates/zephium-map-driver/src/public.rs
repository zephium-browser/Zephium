use std::{sync::Arc, time::Instant};

use zephium_map::session::{Expect, Failure, FetchResult};
use zephium_public_fetch::{
    Expect as PublicExpect, PublicBody, PublicReader, ReadRefusal, ReadRequest, ReadSession,
    StatusRefusal,
};

use crate::io::{FetchRequest, Fetcher, Raster, RasterFetcher, RasterRequest, Reading};

/// One per map: reads share connections only within it.
pub struct PublicIo {
    session: Arc<ReadSession>,
    origin: Option<url::Origin>,
    refused_redirect: Option<Arc<std::sync::OnceLock<url::Url>>>,
    robots: Option<Arc<crate::media::RobotsBook>>,
    /// What every request, and every hop a redirect takes, must also pass.
    only: Option<fn(&url::Url) -> bool>,
}

impl PublicIo {
    pub fn new(reader: &PublicReader) -> Self {
        Self::from_session(reader.session())
    }

    pub fn from_session(session: ReadSession) -> Self {
        Self {
            origin: None,
            refused_redirect: None,
            robots: Some(Arc::default()),
            session: Arc::new(session.with_map_budget(zephium_map::session::MAX_TOTAL_BYTES)),
            only: None,
        }
    }

    /// Reads only addresses `admits` passes: the first request and each redirect hop.
    pub fn only(self, admits: fn(&url::Url) -> bool) -> Self {
        Self {
            only: Some(admits),
            ..self
        }
    }

    pub fn for_origin(reader: &PublicReader, url: &url::Url) -> Self {
        Self {
            origin: Some(url.origin()),
            ..Self::new(reader)
        }
    }

    pub(crate) fn for_work_document(reader: &PublicReader, url: &url::Url) -> Self {
        Self {
            refused_redirect: Some(Arc::default()),
            ..Self::for_origin(reader, url)
        }
    }

    pub(crate) fn refused_redirect(&self) -> Option<&url::Url> {
        self.refused_redirect.as_ref()?.get()
    }

    pub fn direct(reader: &PublicReader, admits: fn(&url::Url) -> bool) -> Self {
        Self {
            origin: None,
            refused_redirect: None,
            robots: None,
            session: Arc::new(reader.direct_session(admits)),
            only: None,
        }
    }
}

fn work_hop(
    source: &url::Url,
    target: &url::Url,
    robots: bool,
    slot: &std::sync::OnceLock<url::Url>,
) -> bool {
    if source == target {
        return true;
    }
    if !robots && crate::media::admitted(target) {
        let _ = slot.set(target.clone());
    }
    false
}

fn admits_origin(origin: Option<&url::Origin>, destination: &url::Url) -> bool {
    origin.is_none_or(|approved| approved == &destination.origin())
}

fn admits(
    origin: Option<&url::Origin>,
    only: Option<fn(&url::Url) -> bool>,
    url: &url::Url,
) -> bool {
    admits_origin(origin, url) && only.is_none_or(|admits| admits(url))
}

fn engine_icon_host(url: &url::Url) -> Option<&'static str> {
    ["icons.duckduckgo.com", "imgs.search.brave.com"]
        .into_iter()
        .find(|host| url.host_str() == Some(*host))
}

impl Fetcher for PublicIo {
    fn learn_robots(&self, url: &url::Url, rules: &zephium_map::robots::Robots) {
        if let Some(robots) = &self.robots {
            robots.learn_origin(url, rules);
        }
    }
    #[cfg(feature = "legacy-map")]
    fn fetch_results(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        use zephium_core::search::SearchEngine;
        if !matches!(
            SearchEngine::of_results_url(&request.url),
            Some(SearchEngine::DuckDuckGo | SearchEngine::Bing | SearchEngine::Brave)
        ) {
            return Box::pin(async { Err(Failure::Unavailable) });
        }
        if !self
            .robots
            .as_ref()
            .is_some_and(|book| book.permits_redirect(&request.url))
        {
            return Box::pin(async { Err(Failure::Robots) });
        }
        self.read(request, false)
    }

    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        self.read(request, true)
    }
}

impl PublicIo {
    fn read(
        &self,
        request: FetchRequest,
        redirects: bool,
    ) -> Reading<Result<FetchResult, Failure>> {
        let session = Arc::clone(&self.session);
        let refused_redirect = self.refused_redirect.clone();
        let robots = self.robots.clone();
        let origin = self.origin.clone();
        let only = self.only;
        Box::pin(async move {
            if !admits(origin.as_ref(), only, &request.url) {
                return Err(Failure::External);
            }
            let now = Instant::now();
            let read = ReadRequest {
                url: request.url,
                expect: match request.expect {
                    Expect::Html => PublicExpect::Html,
                    Expect::Xml => PublicExpect::Xml,
                    Expect::Text => PublicExpect::Text,
                },
                max_bytes: request.max_bytes as usize,
                deadline: now.checked_add(request.timeout).unwrap_or(now),
            };
            let requested = read.url.clone();
            let icon_host = engine_icon_host(&read.url);
            let policy_file = read.expect == PublicExpect::Text
                && read.url.path() == "/robots.txt"
                && read.url.query().is_none();
            let work_policy_file = policy_file && refused_redirect.is_some();
            session
                .read_with_redirect_policy(read, &|url| {
                    if !redirects && url != &requested {
                        return false;
                    }
                    if let Some(slot) = &refused_redirect
                        && !work_hop(&requested, url, policy_file, slot)
                    {
                        return false;
                    }
                    admits(origin.as_ref(), only, url)
                        && icon_host.is_none_or(|host| url.host_str() == Some(host))
                        && robots.as_ref().is_none_or(|book| {
                            if policy_file {
                                url.path() == "/robots.txt" && url.query().is_none()
                            } else {
                                book.permits_redirect(url)
                            }
                        })
                })
                .await
                .map(|body| fetch_result(body, request.expect))
                .map_err(|refusal| match refusal {
                    ReadRefusal::Status(StatusRefusal::Denied | StatusRefusal::LoginRequired)
                        if work_policy_file =>
                    {
                        Failure::Robots
                    }
                    other => failure(other),
                })
        })
    }
}

impl RasterFetcher for PublicIo {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>> {
        let session = Arc::clone(&self.session);
        let robots = self.robots.clone();
        let origin = self.origin.clone();
        let only = self.only;
        Box::pin(async move {
            if !admits(origin.as_ref(), only, &request.url) {
                return Err(Failure::External);
            }
            let now = Instant::now();
            let read = ReadRequest {
                url: request.url,
                expect: PublicExpect::Raster,
                max_bytes: request.max_bytes,
                deadline: now.checked_add(request.timeout).unwrap_or(now),
            };
            let icon_host = engine_icon_host(&read.url);
            let body = session
                .read_with_redirect_policy(read, &|url| {
                    admits(origin.as_ref(), only, url)
                        && icon_host.is_none_or(|host| url.host_str() == Some(host))
                        && robots
                            .as_ref()
                            .is_none_or(|book| book.permits_redirect(url))
                })
                .await
                .map_err(failure)?;
            if body.truncated {
                return Err(Failure::Limit);
            }
            Ok(Raster {
                final_url: body.final_url,
                bytes: body.bytes,
            })
        })
    }
}

fn fetch_result(body: PublicBody, expect: Expect) -> FetchResult {
    let sniffed = match expect {
        Expect::Html => "text/html",
        Expect::Xml => "application/xml",
        Expect::Text => "text/plain",
    };
    FetchResult {
        final_url: body.final_url,
        content_type: match body.media_type.as_deref() {
            Some("application/gzip" | "application/x-gzip") if expect == Expect::Xml => {
                sniffed.into()
            }
            _ => body.media_type.unwrap_or_else(|| sniffed.into()),
        },
        charset: body.charset,
        bytes: body.bytes,
        truncated: body.truncated,
    }
}

pub fn failure(refusal: ReadRefusal) -> Failure {
    use ReadRefusal as R;
    use StatusRefusal as S;
    match refusal {
        R::NotPublicHttps | R::RedirectRefused | R::TooManyRedirects | R::DnsRefused => {
            Failure::External
        }
        R::ProxyUnsupported | R::RouteChanged | R::Transport => Failure::Unavailable,
        R::Status(S::Denied) => Failure::Denied,
        R::Status(S::LoginRequired) => Failure::LoginRequired,
        R::Timeout(_) => Failure::Timeout,
        R::Status(S::Client) => Failure::Client,
        R::Status(S::RateLimited) => Failure::Backoff,
        R::Status(S::Server) => Failure::Server,
        R::Status(S::Challenge) => Failure::Challenge,
        R::Status(S::Unexpected) | R::Encoding => Failure::Unreadable,
        R::WrongContentType => Failure::ContentType,
        R::TooLarge(_) => Failure::Limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_redirect_requires_fresh_admission_before_following() {
        let source = url::Url::parse("https://example.com/read").unwrap();
        let target = source.join("/next").unwrap();
        let slot = std::sync::OnceLock::new();
        assert!(work_hop(&source, &source, false, &slot));
        assert!(!work_hop(&source, &target, true, &slot));
        assert!(!work_hop(
            &source,
            &url::Url::parse("http://127.0.0.1/").unwrap(),
            false,
            &slot
        ));
        assert!(slot.get().is_none());
        assert!(!work_hop(&source, &target, false, &slot));
        assert_eq!(slot.get(), Some(&target));
    }

    #[test]
    fn scoped_reads_and_redirects_require_the_exact_origin() {
        let origin = url::Url::parse("https://example.com/start")
            .unwrap()
            .origin();
        for (destination, allowed) in [
            ("https://example.com/next", true),
            ("https://other.example.com/next", false),
            ("https://example.com:8443/next", false),
            ("http://example.com/next", false),
        ] {
            let url = url::Url::parse(destination).unwrap();
            assert_eq!(admits_origin(Some(&origin), &url), allowed);
            assert!(admits_origin(None, &url));
        }
    }

    #[test]
    fn a_spread_reader_refuses_private_addresses_on_the_request_and_on_every_hop() {
        let only = Some(zephium_map::spread::public as fn(&url::Url) -> bool);
        for (destination, allowed) in [
            ("https://example.com/guide", true),
            ("https://example.com/account", false),
            ("https://example.com/doc?token=abc", false),
            ("https://accounts.example.com/", false),
            ("https://user:pass@example.com/", false),
            ("http://example.com/guide", false),
        ] {
            let url = url::Url::parse(destination).unwrap();
            assert_eq!(admits(None, only, &url), allowed, "{destination}");
            assert!(admits(None, None, &url) || url.scheme() != "https");
        }
    }

    #[test]
    fn every_reader_refusal_maps_to_the_bench_decision() {
        use Failure as F;
        let expected = [
            F::External,
            F::External,
            F::External,
            F::External,
            F::Unavailable,
            F::Unavailable,
            F::Timeout,
            F::Timeout,
            F::Timeout,
            F::Timeout,
            F::Denied,
            F::Backoff,
            F::Challenge,
            F::Client,
            F::Server,
            F::Unreadable,
            F::ContentType,
            F::Limit,
            F::Limit,
            F::Unreadable,
            F::Unavailable,
            F::LoginRequired,
        ];
        assert_eq!(ReadRefusal::ALL.map(failure), expected);
    }

    #[test]
    fn sniffed_and_compressed_sitemaps_keep_the_expected_media_type() {
        let body = |media: Option<&str>| PublicBody {
            final_url: url::Url::parse("https://acme.com/sitemap.xml").unwrap(),
            hops: 0,
            status: zephium_public_fetch::StatusClass::Ok,
            media_type: media.map(str::to_owned),
            charset: None,
            bytes: Vec::new(),
            truncated: false,
            wire_bytes: 0,
            timings: Default::default(),
        };
        assert_eq!(
            fetch_result(body(None), Expect::Html).content_type,
            "text/html"
        );
        assert_eq!(
            fetch_result(body(Some("application/gzip")), Expect::Xml).content_type,
            "application/xml"
        );
        assert_eq!(
            fetch_result(body(Some("application/gzip")), Expect::Html).content_type,
            "application/gzip"
        );
    }
}
