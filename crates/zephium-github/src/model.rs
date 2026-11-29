use crate::Error;
use serde::Deserialize;
use zephium_core::github::{self, GithubItem, GithubKind, GithubState};

pub(crate) fn identifier(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'='))
}
pub(crate) fn valid_login(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'[' | b']'))
}
pub(crate) fn valid_stamp(value: &str) -> bool {
    (20..=40).contains(&value.len())
        && value.ends_with('Z')
        && value.parse::<jiff::Timestamp>().is_ok()
}
#[derive(Deserialize)]
pub struct User {
    pub login: String,
    pub id: u64,
}
#[derive(Deserialize)]
pub struct Author {
    pub login: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Option<Author>,
    pub body_text: String,
    pub created_at: String,
    pub url: String,
}
pub struct Remote {
    pub node: String,
    pub title: String,
    pub state: GithubState,
    pub reason: Option<String>,
    pub draft: bool,
    pub author: Option<String>,
    pub updated: String,
    pub comments: Vec<Comment>,
    pub review_decision: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Node {
    #[serde(rename = "__typename")]
    typename: String,
    id: String,
    number: u32,
    repository: Repository,
    title: String,
    state: String,
    state_reason: Option<String>,
    is_draft: Option<bool>,
    merged: Option<bool>,
    updated_at: String,
    author: Option<Author>,
    comments: Comments,
    review_decision: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    name_with_owner: String,
}
#[derive(Deserialize)]
struct Comments {
    nodes: Vec<Comment>,
}
impl Node {
    pub(crate) fn for_item(self, item: &GithubItem) -> Result<Remote, Error> {
        let state = match (self.state.as_str(), self.merged, item.kind) {
            ("OPEN", Some(false), GithubKind::Pull) | ("OPEN", None, GithubKind::Issue) => {
                GithubState::Open
            }
            ("CLOSED", Some(false), GithubKind::Pull) | ("CLOSED", None, GithubKind::Issue) => {
                GithubState::Closed
            }
            ("MERGED", Some(true), GithubKind::Pull) => GithubState::Merged,
            _ => return Err(Error::Invalid),
        };
        let kind = match self.typename.as_str() {
            "Issue" => GithubKind::Issue,
            "PullRequest" => GithubKind::Pull,
            _ => return Err(Error::Invalid),
        };
        if kind != item.kind
            || self.number != item.number.get()
            || !self
                .repository
                .name_with_owner
                .eq_ignore_ascii_case(&format!("{}/{}", item.owner, item.repo))
            || !identifier(&self.id)
            || self.title.trim().is_empty()
            || self.title.len() > 1024
            || self.title.chars().any(char::is_control)
            || !valid_stamp(&self.updated_at)
            || self.author.as_ref().is_some_and(|a| !valid_login(&a.login))
            || self.comments.nodes.len() > 20
        {
            return Err(Error::Invalid);
        }
        let reason = match self.state_reason.as_deref() {
            Some("COMPLETED") => Some("completed"),
            Some("NOT_PLANNED") => Some("not_planned"),
            Some("REOPENED") => Some("reopened"),
            None | Some("DUPLICATE") => None,
            _ => return Err(Error::Invalid),
        };
        let mut comments = self.comments.nodes;
        for (i, c) in comments.iter().enumerate() {
            if !identifier(&c.id)
                || comments[..i].iter().any(|other| other.id == c.id)
                || !valid_stamp(&c.created_at)
                || c.author.as_ref().is_some_and(|a| !valid_login(&a.login))
                || c.body_text.contains('\0')
                || github::parse(&c.url).as_ref() != Some(item)
                || !c
                    .url
                    .split_once("#issuecomment-")
                    .is_some_and(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(Error::Invalid);
            }
        }
        for c in &mut comments {
            c.body_text.truncate(c.body_text.floor_char_boundary(8192));
        }
        Ok(Remote {
            node: self.id,
            title: self.title,
            state,
            reason: reason.map(str::to_owned),
            draft: self.is_draft.unwrap_or(false),
            author: self.author.map(|a| a.login),
            updated: self.updated_at,
            comments,
            review_decision: self.review_decision,
        })
    }
}

pub struct Notification {
    pub thread: String,
    pub item: GithubItem,
    pub reason: String,
    pub title: String,
    pub updated: String,
}
#[derive(Deserialize)]
pub(crate) struct Thread {
    id: String,
    reason: String,
    updated_at: String,
    subject: Subject,
    repository: RestRepository,
}
#[derive(Deserialize)]
struct Subject {
    title: String,
    url: Option<String>,
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Deserialize)]
struct RestRepository {
    full_name: String,
}
impl Thread {
    pub(crate) fn notification(self) -> Result<Option<Notification>, Error> {
        if !matches!(
            self.reason.as_str(),
            "review_requested" | "mention" | "assign" | "comment" | "author" | "state_change"
        ) {
            return Ok(None);
        }
        let path = match self.subject.kind.as_str() {
            "PullRequest" => "pulls",
            "Issue" => "issues",
            _ => return Ok(None),
        };
        let Some(url) = self.subject.url else {
            return Ok(None);
        };
        let (owner, repo) = self
            .repository
            .full_name
            .split_once('/')
            .ok_or(Error::Invalid)?;
        if !github::valid_repo_part(owner) || !github::valid_repo_part(repo) {
            return Err(Error::Invalid);
        }
        let prefix = format!(
            "https://api.github.com/repos/{}/{path}/",
            self.repository.full_name
        );
        let num = url.strip_prefix(&prefix).ok_or(Error::Invalid)?;
        if !num.bytes().all(|b| b.is_ascii_digit())
            || self.id.len() > 64
            || self.id.is_empty()
            || !self.id.bytes().all(|b| b.is_ascii_digit())
            || !valid_stamp(&self.updated_at)
        {
            return Err(Error::Invalid);
        }
        let kind = if path == "pulls" { "pull" } else { "issues" };
        let item = github::parse(&format!(
            "https://github.com/{}/{kind}/{num}",
            self.repository.full_name
        ))
        .ok_or(Error::Invalid)?;
        let title = self.subject.title;
        if title.trim().is_empty() || title.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        Ok(Some(Notification {
            thread: self.id,
            item,
            reason: self.reason,
            title: title.chars().take(200).collect(),
            updated: self.updated_at,
        }))
    }
}
