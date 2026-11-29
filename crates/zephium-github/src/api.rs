use crate::{
    auth::Token,
    model::{self, Node, Notification, Remote, Thread, User},
    rate::{header, Rate},
    transport::{Request, Response, Transport, MAX_RESPONSE},
    Error,
};
use reqwest::{
    header::{HeaderMap, HeaderValue},
    Method,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zephium_core::github::{valid_repo_part, GithubItem, GithubKind};
use zeroize::Zeroizing;

pub struct Api {
    transport: Arc<dyn Transport>,
    pub rate: Rate,
    connectivity_failures: u8,
    pub(crate) clock: fn() -> i64,
}
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}
fn body(data: &impl Serialize) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
    serde_json::to_vec(data)
        .map(Zeroizing::new)
        .map(Some)
        .map_err(|_| Error::Invalid)
}
fn decode<T: DeserializeOwned>(r: &Response) -> Result<T, Error> {
    serde_json::from_slice(&r.body).map_err(|_| Error::Invalid)
}
impl Api {
    pub fn new(transport: Arc<dyn Transport>) -> Self {
        Self {
            transport,
            rate: Rate::default(),
            connectivity_failures: 0,
            clock: now_ms,
        }
    }
    pub fn offline(&self) -> bool {
        self.connectivity_failures >= 2
    }
    pub fn network_changed(&mut self) {
        self.connectivity_failures = 0;
    }
    async fn request(
        &mut self,
        token: Option<&Token>,
        method: Method,
        path: String,
        body: Option<Zeroizing<Vec<u8>>>,
        headers: HeaderMap,
    ) -> Result<Response, Error> {
        if token.is_some() && self.rate.resume_ms > (self.clock)() {
            return Err(Error::Rate(self.rate.resume_ms));
        }
        let r = self
            .transport
            .send(Request {
                token,
                method,
                path,
                body,
                headers,
            })
            .await;
        if matches!(r, Err(Error::Offline)) {
            self.connectivity_failures = self.connectivity_failures.saturating_add(1);
        } else {
            self.connectivity_failures = 0;
        }
        let r = r?;
        if r.body.len() > MAX_RESPONSE {
            return Err(Error::Invalid);
        }
        self.rate.observe(r.status, &r.headers, (self.clock)())?;
        Ok(r)
    }
    pub(crate) async fn oauth<T: DeserializeOwned>(
        &mut self,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<T, Error> {
        let bytes = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields.iter().copied())
            .finish()
            .into_bytes();
        decode(
            &self
                .request(
                    None,
                    Method::POST,
                    path.into(),
                    Some(Zeroizing::new(bytes)),
                    HeaderMap::new(),
                )
                .await?,
        )
    }
    pub async fn user(&mut self, token: &Token) -> Result<User, Error> {
        let user: User = decode(
            &self
                .request(
                    Some(token),
                    Method::GET,
                    "/user".into(),
                    None,
                    HeaderMap::new(),
                )
                .await?,
        )?;
        if !model::valid_login(&user.login)
            || user.login.contains(token.as_str())
            || user.id == 0
            || user.id > i64::MAX as u64
        {
            return Err(Error::Invalid);
        }
        Ok(user)
    }
    async fn graphql(
        &mut self,
        token: &Token,
        query: &str,
        variables: Value,
    ) -> Result<Value, Error> {
        let mut v: Value = decode(
            &self
                .request(
                    Some(token),
                    Method::POST,
                    "/graphql".into(),
                    body(&json!({"query":query,"variables":variables}))?,
                    HeaderMap::new(),
                )
                .await?,
        )?;
        if let Some(errors) = v.get("errors") {
            let errors = errors.as_array().ok_or(Error::Invalid)?;
            if errors.iter().any(|e| e["type"] == "RATE_LIMITED") {
                self.rate.resume_ms = self
                    .rate
                    .reset_ms
                    .unwrap_or(0)
                    .max((self.clock)().saturating_add(60_000));
                return Err(Error::Rate(self.rate.resume_ms));
            }
            if errors.iter().any(|e| e["type"] == "FORBIDDEN") {
                return Err(Error::Forbidden);
            }
            if errors.iter().any(|e| e["type"] != "NOT_FOUND") {
                return Err(Error::Invalid);
            }
        }
        let data = v.get_mut("data").map(Value::take).ok_or(Error::Invalid)?;
        if !data.is_object() || contains_secret(&data, token.as_str()) {
            return Err(Error::Invalid);
        }
        Ok(data)
    }
    pub async fn linked(
        &mut self,
        token: &Token,
        links: &[(&GithubItem, Option<&str>)],
    ) -> Result<Vec<Option<Remote>>, Error> {
        if links.len() > 50 {
            return Err(Error::Invalid);
        }
        let mut ids = Vec::with_capacity(links.len());
        let mut aliases = String::new();
        for (i, (item, id)) in links.iter().enumerate() {
            validate_item(item)?;
            if let Some(id) = id {
                if !model::identifier(id) {
                    return Err(Error::Invalid);
                }
            } else {
                use std::fmt::Write;
                if item.number.get() > i32::MAX as u32 {
                    ids.push(None);
                    continue;
                }
                write!(aliases," r{i}:repository(owner:\"{}\",name:\"{}\"){{item:issueOrPullRequest(number:{}){{... on Node{{id}}}}}}",item.owner,item.repo,item.number).map_err(|_|Error::Invalid)?;
            }
            ids.push(id.map(str::to_owned));
        }
        if !aliases.is_empty() {
            let data = self
                .graphql(token, &format!("query {{{aliases}}}"), json!({}))
                .await?;
            for (i, id) in ids.iter_mut().enumerate().filter(|(_, id)| id.is_none()) {
                if links[i].0.number.get() > i32::MAX as u32 {
                    continue;
                }
                let repo = data.get(format!("r{i}")).ok_or(Error::Invalid)?;
                if repo.is_null() {
                    continue;
                }
                let item = repo.get("item").ok_or(Error::Invalid)?;
                if !item.is_null() {
                    *id = Some(
                        item["id"]
                            .as_str()
                            .filter(|s| model::identifier(s))
                            .ok_or(Error::Invalid)?
                            .to_owned(),
                    );
                }
            }
        }
        let known: Vec<_> = ids.iter().flatten().collect();
        if known.is_empty() {
            return Ok((0..links.len()).map(|_| None).collect());
        }
        let data = self.graphql(token, NODES, json!({"ids":known})).await?;
        let mut data = data;
        let Value::Array(nodes) = data["nodes"].take() else {
            return Err(Error::Invalid);
        };
        if nodes.len() != known.len() {
            return Err(Error::Invalid);
        }
        let mut nodes = nodes.into_iter();
        links
            .iter()
            .zip(&ids)
            .map(|((item, _), id)| {
                let Some(id) = id else { return Ok(None) };
                let value = nodes.next().ok_or(Error::Invalid)?;
                if value.is_null() {
                    return Ok(None);
                }
                let remote = serde_json::from_value::<Node>(value)
                    .map_err(|_| Error::Invalid)?
                    .for_item(item)?;
                if &remote.node != id {
                    return Err(Error::Invalid);
                }
                Ok(Some(remote))
            })
            .collect()
    }

    pub async fn authored_state_change(
        &mut self,
        token: &Token,
        item: &GithubItem,
        login: &str,
        updated: &str,
    ) -> Result<bool, Error> {
        validate_item(item)?;
        let field = match item.kind {
            GithubKind::Issue => "issue",
            GithubKind::Pull => "pullRequest",
        };
        let types = match item.kind {
            GithubKind::Issue => "CLOSED_EVENT,REOPENED_EVENT",
            GithubKind::Pull => "CLOSED_EVENT,REOPENED_EVENT,MERGED_EVENT",
        };
        let query=format!("query($owner:String!,$repo:String!,$n:Int!){{repository(owner:$owner,name:$repo){{subject:{field}(number:$n){{author{{login}} timelineItems(last:1,itemTypes:[{types}]){{nodes{{... on ClosedEvent{{createdAt}} ... on ReopenedEvent{{createdAt}} {}}}}}}}}}}}",if item.kind==GithubKind::Pull{"... on MergedEvent{createdAt}"}else{""});
        let number = i32::try_from(item.number.get()).map_err(|_| Error::Invalid)?;
        let data = self
            .graphql(
                token,
                &query,
                json!({"owner":item.owner,"repo":item.repo,"n":number}),
            )
            .await?;
        let subject = &data["repository"]["subject"];
        Ok(subject["author"]["login"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(login))
            && subject["timelineItems"]["nodes"][0]["createdAt"].as_str() == Some(updated))
    }
    pub async fn notifications(
        &mut self,
        token: &Token,
        modified: Option<&str>,
        etag: Option<&str>,
        page: u32,
    ) -> Result<Notifications, Error> {
        if page == 0 {
            return Err(Error::Invalid);
        }
        let mut headers = HeaderMap::new();
        if page == 1 {
            for (key, val) in [("if-modified-since", modified), ("if-none-match", etag)] {
                if let Some(val) = val {
                    if val.len() > 256 {
                        return Err(Error::Invalid);
                    }
                    headers.insert(key, HeaderValue::from_str(val).map_err(|_| Error::Invalid)?);
                }
            }
        }
        let path = if page == 1 {
            "/notifications?participating=true".into()
        } else {
            format!("/notifications?participating=true&page={page}")
        };
        let r = self
            .request(Some(token), Method::GET, path, None, headers)
            .await?;
        let threads = if r.status == 304 {
            vec![]
        } else {
            decode::<Vec<Thread>>(&r)?
        };
        if threads.len() > 100 {
            return Err(Error::Invalid);
        }
        let items: Vec<Notification> = threads
            .into_iter()
            .filter_map(|t| t.notification().transpose())
            .collect::<Result<_, _>>()?;
        if items.iter().any(|n| {
            [n.title.as_str(), &n.item.owner, &n.item.repo]
                .iter()
                .any(|s| s.contains(token.as_str()))
        }) {
            return Err(Error::Invalid);
        }
        Ok(Notifications {
            items,
            unchanged: r.status == 304,
            more: r
                .headers
                .get("link")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.split(',').any(|s| s.trim_end().ends_with("rel=\"next\""))),
            modified: header(&r.headers, "last-modified").map(str::to_owned),
            etag: header(&r.headers, "etag").map(str::to_owned),
            poll_s: header(&r.headers, "x-poll-interval")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(60)
                .max(60),
        })
    }
    pub async fn write(
        &mut self,
        token: &Token,
        item: &GithubItem,
        write: Write<'_>,
    ) -> Result<(), Error> {
        validate_item(item)?;
        let base = format!("/repos/{}/{}/issues/{}", item.owner, item.repo, item.number);
        let (method, path, payload) = match write {
            Write::Title(s) if valid_title(s) => (Method::PATCH, base, json!({"title":s})),
            Write::Comment(s) if !s.trim().is_empty() && s.len() <= 8192 && !s.contains('\0') => {
                (Method::POST, format!("{base}/comments"), json!({"body":s}))
            }
            Write::State(s) if item.kind == GithubKind::Issue => (
                Method::PATCH,
                base,
                match s {
                    IssueState::Open => json!({"state":"open"}),
                    IssueState::Completed => json!({"state":"closed","state_reason":"completed"}),
                    IssueState::NotPlanned => {
                        json!({"state":"closed","state_reason":"not_planned"})
                    }
                },
            ),
            _ => return Err(Error::Invalid),
        };
        let r = self
            .request(Some(token), method, path, body(&payload)?, HeaderMap::new())
            .await?;
        let written: Value = decode(&r)?;
        if let Some(body) = payload.get("body") {
            if r.status != 201
                || written["id"].as_u64().is_none_or(|id| id == 0)
                || &written["body"] != body
            {
                return Err(Error::OutcomeUnknown);
            }
        } else if r.status != 200
            || written["number"] != item.number.get()
            || !payload
                .as_object()
                .is_some_and(|fields| fields.iter().all(|(k, v)| written.get(k) == Some(v)))
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub async fn pull_preview(
        &mut self,
        token: &Token,
        item: &GithubItem,
    ) -> Result<PullPreview, Error> {
        validate_item(item)?;
        if item.kind != GithubKind::Pull {
            return Err(Error::Invalid);
        }
        let path = format!("/repos/{}/{}/pulls/{}", item.owner, item.repo, item.number);
        let v: Value = decode(
            &self
                .request(Some(token), Method::GET, path, None, HeaderMap::new())
                .await?,
        )?;
        if contains_secret(&v, token.as_str())
            || v["state"] != "open"
            || v["draft"] != false
            || v["number"] != item.number.get()
            || !v["base"]["repo"]["full_name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(&format!("{}/{}", item.owner, item.repo)))
        {
            return Err(Error::Forbidden);
        }
        let title = v["title"]
            .as_str()
            .filter(|s| valid_title(s))
            .ok_or(Error::Invalid)?;
        let base = v["base"]["ref"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 255 && !s.chars().any(char::is_control))
            .ok_or(Error::Invalid)?;
        let head = v["head"]["sha"]
            .as_str()
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(Error::Invalid)?;
        Ok(PullPreview {
            title: title.into(),
            base: base.into(),
            head: head.into(),
        })
    }
    pub async fn merge_confirmed(
        &mut self,
        token: &Token,
        item: &GithubItem,
        method: MergeMethod,
        expected_head: &str,
    ) -> Result<(), Error> {
        validate_item(item)?;
        if item.kind != GithubKind::Pull
            || expected_head.len() != 40
            || !expected_head.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::Invalid);
        }
        let path = format!(
            "/repos/{}/{}/pulls/{}/merge",
            item.owner, item.repo, item.number
        );
        let r = self
            .request(
                Some(token),
                Method::PUT,
                path,
                body(&json!({"merge_method":method,"sha":expected_head}))?,
                HeaderMap::new(),
            )
            .await?;
        if decode::<Value>(&r)?["merged"] != true {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub async fn mark_read(&mut self, token: &Token, thread: &str) -> Result<(), Error> {
        if thread.is_empty() || thread.len() > 64 || !thread.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Invalid);
        }
        let r = self
            .request(
                Some(token),
                Method::PATCH,
                format!("/notifications/threads/{thread}"),
                None,
                HeaderMap::new(),
            )
            .await?;
        if r.status != 205 {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

fn contains_secret(value: &Value, secret: &str) -> bool {
    match value {
        Value::String(s) => s.contains(secret),
        Value::Array(values) => values.iter().any(|v| contains_secret(v, secret)),
        Value::Object(values) => values.values().any(|v| contains_secret(v, secret)),
        _ => false,
    }
}
fn validate_item(item: &GithubItem) -> Result<(), Error> {
    if valid_repo_part(&item.owner) && valid_repo_part(&item.repo) {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}
pub fn valid_title(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
}
pub struct Notifications {
    pub items: Vec<Notification>,
    pub more: bool,
    pub unchanged: bool,
    pub modified: Option<String>,
    pub etag: Option<String>,
    pub poll_s: u32,
}
#[derive(Debug, PartialEq, Eq)]
pub struct PullPreview {
    pub title: String,
    pub base: String,
    pub head: String,
}
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}
#[derive(Clone, Copy)]
pub enum IssueState {
    Open,
    Completed,
    NotPlanned,
}
pub enum Write<'a> {
    Title(&'a str),
    State(IssueState),
    Comment(&'a str),
}
const NODES: &str = r#"query($ids:[ID!]!){nodes(ids:$ids){__typename
... on Issue {id number repository{nameWithOwner} title state stateReason updatedAt author{login} comments(last:20){nodes{id author{login} bodyText createdAt url}}}
... on PullRequest {id number repository{nameWithOwner} title state merged isDraft reviewDecision updatedAt author{login} comments(last:20){nodes{id author{login} bodyText createdAt url}}}
}}"#;
