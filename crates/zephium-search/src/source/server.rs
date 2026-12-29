use super::stream::{json, Items, Stream};
use crate::*;
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use zephium_account::{AccountToken, Service};
use zephium_public_fetch::RouteSource;

pub struct Server<'a>(pub &'a Service);

#[derive(Clone)]
pub(crate) struct Session {
    token: Weak<AccountToken>,
    search: String,
}

impl Server<'_> {
    async fn post(
        &self,
        path: &str,
        body: &impl serde::Serialize,
        token: &Arc<AccountToken>,
        stream: bool,
    ) -> Result<reqwest::Response> {
        let (origin, active) = self.0.active_session().ok_or(Error::Refused)?;
        if !Arc::ptr_eq(&active, token) {
            return Err(Error::Refused);
        }
        post(&origin, path, body, Some(token.expose()), stream, None).await
    }

    fn active(&self, token: &Arc<AccountToken>) -> Result<()> {
        if self
            .0
            .active_session()
            .is_some_and(|(_, active)| Arc::ptr_eq(&active, token))
        {
            Ok(())
        } else {
            Err(Error::Refused)
        }
    }

    /// What can be added to a search now, for the signed-in account. The
    /// bearer has to be read before.
    pub async fn offers(&self) -> Result<Offers> {
        let (origin, token) = self.0.active_session().ok_or(Error::Refused)?;
        let offers = offers(&origin, Some(token.expose()), None).await?;
        self.active(&token)?;
        Ok(offers)
    }

    async fn follow<T: serde::de::DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
        body: serde_json::Value,
    ) -> Result<T> {
        let token = session.token.upgrade().ok_or(Error::Refused)?;
        let mut reply = self.post(path, &body, &token, false).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Unavailable)? {
            if bytes.len() + chunk.len() > 512 * 1024 {
                return Err(Error::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        self.active(&token)?;
        json(&bytes)
    }

    pub async fn more(&self, subject: &mut Subject, part: Kind) -> Result<()> {
        let session = subject.session.as_ref().ok_or(Error::Refused)?;
        let cursor = subject.cursors.get(&part).ok_or(Error::Invalid)?;
        let batch: Items = self
            .follow(
                session,
                "/v1/search/more",
                serde_json::json!({"search":session.search,"part":part,"cursor":cursor}),
            )
            .await?;
        if batch.part != part {
            return Err(Error::Protocol);
        }
        batch.apply(subject)
    }

    pub async fn item(&self, subject: &Subject, id: &str) -> Result<Item> {
        let session = subject.session.as_ref().ok_or(Error::Refused)?;
        let original = &subject
            .find(id)
            .and_then(|h| h.records().find(|r| r.item.id == id))
            .ok_or(Error::Invalid)?
            .item;
        if zephium_core::navigation::is_result_endpoint(&original.url) {
            return Err(Error::Refused);
        }
        let mut item: Item = self
            .follow(
                session,
                "/v1/search/item",
                serde_json::json!({"kind":original.kind,"url":original.url}),
            )
            .await?;
        if !item.valid() || item.kind != original.kind || item.url != original.url {
            return Err(Error::Protocol);
        }
        if original.keep == Keep::Session {
            item.keep = Keep::Session;
        }
        item.clean_title();
        Ok(item)
    }
}

impl Source for Server<'_> {
    async fn search(
        self,
        request: Request,
        access: Access,
        mut publish: impl FnMut(&Subject) + Send,
    ) -> Result<Subject> {
        if access == Access::Private {
            return Err(Error::Refused);
        }
        request.check_deeper()?;
        let (_, token) = self.0.active_session().ok_or(Error::Refused)?;
        let mut response = self.post("/v1/search", &request, &token, true).await?;
        let mut stream = Stream::new(request)?;
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            self.active(&token)?;
            if stream.push(&chunk, &mut publish)? {
                break;
            }
        }
        let (mut subject, search) = stream.finish()?;
        subject.session = Some(Session {
            token: Arc::downgrade(&token),
            search,
        });
        Ok(subject)
    }
}

async fn client(routes: Option<&RouteSource>) -> Result<reqwest::Client> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(45));
    match routes {
        Some(routes) => routes.service_client(client).await.ok(),
        None => client.proxy(zephium_public_fetch::app_proxy()).build().ok(),
    }
    .ok_or(Error::Unavailable)
}

fn unreached(error: reqwest::Error) -> Error {
    if error.is_connect() {
        Error::Offline
    } else {
        Error::Unavailable
    }
}

/// The answer, where it is one, of the kind that was asked for.
fn answered(response: reqwest::Response, mime: &str) -> Result<reqwest::Response> {
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err(Error::Refused);
    }
    if !response.status().is_success() {
        return Err(Error::Unavailable);
    }
    if response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_none_or(|v| !v.trim().eq_ignore_ascii_case(mime))
    {
        return Err(Error::Protocol);
    }
    Ok(response)
}

async fn offers(
    origin: &zephium_account::Origin,
    token: Option<&str>,
    routes: Option<&RouteSource>,
) -> Result<Offers> {
    const JSON: &str = "application/json";
    let request = client(routes)
        .await?
        .get(format!("{}/v1/search/sources", origin.as_str()))
        .timeout(Duration::from_secs(10))
        .header("Accept", JSON);
    let request = match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    };
    let mut reply = answered(request.send().await.map_err(unreached)?, JSON)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Unavailable)? {
        if bytes.len() + chunk.len() > 64 * 1024 {
            return Err(Error::Limit);
        }
        bytes.extend_from_slice(&chunk);
    }
    Offers::read(&bytes)
}

async fn post(
    origin: &zephium_account::Origin,
    path: &str,
    body: &impl serde::Serialize,
    token: Option<&str>,
    stream: bool,
    routes: Option<&RouteSource>,
) -> Result<reqwest::Response> {
    let client = client(routes).await?;
    let mime = if stream {
        "text/event-stream"
    } else {
        "application/json"
    };
    let request = client.post(format!("{}{path}", origin.as_str()));
    let response = match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    }
    .header("Accept", mime)
    .header("Content-Type", "application/json")
    .body(serde_json::to_vec(body).map_err(|_| Error::Invalid)?)
    .send()
    .await
    .map_err(unreached)?;
    answered(response, mime)
}

/// An explicitly configured Zephium endpoint. No account session, cookies
/// or vault access. Authenticated continuations remain exclusive to Server.
#[derive(Clone)]
pub struct ConfiguredServer(zephium_account::Origin, Option<RouteSource>);
impl ConfiguredServer {
    pub fn new(origin: &str) -> Result<Self> {
        zephium_account::Origin::parse(origin)
            .map(|origin| Self(origin, None))
            .map_err(|_| Error::Invalid)
    }
    /// Asked the way the profile reaches everything else.
    pub fn by(self, routes: RouteSource) -> Self {
        Self(self.0, Some(routes))
    }
}
/// Reads the results of one search on a configured endpoint, under the
/// anonymous session that endpoint gave it.
#[derive(Clone)]
pub struct ResultReader {
    origin: zephium_account::Origin,
    session: String,
    routes: Option<RouteSource>,
}

impl ResultReader {
    /// The page behind a result, as the endpoint read it.
    pub async fn read(&self, kind: Kind, url: &url::Url) -> Result<Item> {
        if zephium_core::navigation::is_result_endpoint(url) {
            return Err(Error::Refused);
        }
        let mut reply = post(
            &self.origin,
            "/v1/search/item",
            &serde_json::json!({"kind":kind,"url":url}),
            Some(&self.session),
            false,
            self.routes.as_ref(),
        )
        .await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| Error::Unavailable)? {
            if bytes.len() + chunk.len() > 512 * 1024 {
                return Err(Error::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        let mut item: Item = json(&bytes)?;
        if !item.valid() || item.kind != kind || item.url != *url {
            return Err(Error::Protocol);
        }
        item.clean_title();
        Ok(item)
    }
}

impl ConfiguredServer {
    pub async fn offers(&self) -> Result<Offers> {
        offers(&self.0, None, self.1.as_ref()).await
    }

    /// Search, keeping what is needed to read the results later.
    pub async fn search_reading(
        &self,
        request: Request,
        mut publish: impl FnMut(&Subject) + Send,
    ) -> Result<(Subject, Option<ResultReader>)> {
        request.check_deeper()?;
        let mut response =
            post(&self.0, "/v1/search", &request, None, true, self.1.as_ref()).await?;
        let session = response
            .headers()
            .get("x-zephium-search-session")
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() == 36 && v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            .map(|session| ResultReader {
                origin: self.0.clone(),
                session: session.to_owned(),
                routes: self.1.clone(),
            });
        let mut stream = Stream::new(request)?;
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if stream.push(&chunk, &mut publish)? {
                break;
            }
        }
        Ok((stream.finish()?.0, session))
    }
}

impl Source for &ConfiguredServer {
    async fn search(
        self,
        request: Request,
        access: Access,
        mut publish: impl FnMut(&Subject) + Send,
    ) -> Result<Subject> {
        if access == Access::Private {
            return Err(Error::Refused);
        }
        request.check_deeper()?;
        let mut response =
            post(&self.0, "/v1/search", &request, None, true, self.1.as_ref()).await?;
        let mut stream = Stream::new(request)?;
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if stream.push(&chunk, &mut publish)? {
                break;
            }
        }
        stream.finish().map(|(subject, _)| subject)
    }
}
