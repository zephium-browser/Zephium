use crate::{auth::Token, Error};
use async_trait::async_trait;
use reqwest::{
    dns::{Name, Resolve, Resolving},
    header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    Client, Method,
};
use std::{io, sync::Arc, time::Duration};
use zephium_public_fetch::guard::public_resolver;
use zeroize::Zeroizing;

pub const MAX_RESPONSE: usize = 1024 * 1024;

pub struct GithubResolver {
    oauth: bool,
    public: Arc<dyn Resolve>,
}

impl GithubResolver {
    pub fn api() -> Self {
        Self {
            oauth: false,
            public: public_resolver(),
        }
    }
}

impl Resolve for GithubResolver {
    fn resolve(&self, name: Name) -> Resolving {
        if name.as_str() == "api.github.com" || self.oauth && name.as_str() == "github.com" {
            self.public.resolve(name)
        } else {
            Box::pin(async {
                Err(
                    io::Error::new(io::ErrorKind::PermissionDenied, "unexpected GitHub host")
                        .into(),
                )
            })
        }
    }
}

pub struct Request<'a> {
    pub(crate) path: String,
    pub(crate) method: Method,
    pub(crate) body: Option<Zeroizing<Vec<u8>>>,
    pub(crate) headers: HeaderMap,
    pub(crate) token: Option<&'a Token>,
}

pub struct Response {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Zeroizing<Vec<u8>>,
}

#[async_trait]
pub trait Transport: Send + Sync {
    async fn send(&self, request: Request<'_>) -> Result<Response, Error>;
}

pub struct Http(Client);
impl Http {
    pub fn new() -> Result<Self, Error> {
        Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .dns_resolver(Arc::new(GithubResolver {
                oauth: true,
                ..GithubResolver::api()
            }))
            .timeout(Duration::from_secs(15))
            .pool_max_idle_per_host(0)
            .user_agent("Zephium-GitHub")
            .build()
            .map(Self)
            .map_err(|_| Error::Unavailable)
    }
}

#[async_trait]
impl Transport for Http {
    async fn send(&self, request: Request<'_>) -> Result<Response, Error> {
        let origin = match (request.token, request.path.as_str()) {
            (None, "/login/device/code" | "/login/oauth/access_token") => "https://github.com",
            (Some(_), path) if path.starts_with('/') && !path.starts_with("//") => {
                "https://api.github.com"
            }
            _ => return Err(Error::Invalid),
        };
        let posting_comment = request.method == Method::POST && request.path.ends_with("/comments");
        let mut builder = self
            .0
            .request(request.method, format!("{origin}{}", request.path))
            .headers(request.headers)
            .header(ACCEPT, "application/json");
        if let Some(token) = request.token {
            let mut header =
                HeaderValue::from_str(&Zeroizing::new(format!("Bearer {}", token.as_str())))
                    .map_err(|_| Error::Invalid)?;
            header.set_sensitive(true);
            builder = builder
                .header(AUTHORIZATION, header)
                .header("x-github-api-version", "2022-11-28");
        }
        if let Some(bytes) = request.body {
            builder = builder
                .header(
                    CONTENT_TYPE,
                    if request.token.is_some() {
                        "application/json"
                    } else {
                        "application/x-www-form-urlencoded"
                    },
                )
                .body(bytes.to_vec());
        }
        let mut response = builder.send().await.map_err(|e| {
            if posting_comment && !e.is_connect() {
                Error::OutcomeUnknown
            } else {
                Error::Offline
            }
        })?;
        let status = response.status().as_u16();
        if posting_comment && status >= 500 {
            return Err(Error::OutcomeUnknown);
        }
        if status >= 300 {
            return Ok(Response {
                status,
                headers: response.headers().clone(),
                body: Zeroizing::default(),
            });
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_RESPONSE as u64)
        {
            return Err(Error::Invalid);
        }
        let headers = response.headers().clone();
        let mut body = Zeroizing::new(Vec::new());
        while let Some(chunk) = response.chunk().await.map_err(|_| {
            if posting_comment {
                Error::OutcomeUnknown
            } else {
                Error::Offline
            }
        })? {
            if chunk.len() > MAX_RESPONSE - body.len() {
                return Err(Error::Invalid);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}
