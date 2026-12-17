pub const MAX_GITHUB_LINKS_PER_TASK: usize = 4;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Hash)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GithubKind {
    Issue,
    Pull,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GithubState {
    Open,
    Closed,
    Merged,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GithubField {
    Title,
    State,
    Comment,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Hash)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct GithubItem {
    pub owner: String,
    pub repo: String,
    pub kind: GithubKind,
    pub number: std::num::NonZeroU32,
}
pub fn valid_repo_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with(['.', '-'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}
pub fn parse(input: &str) -> Option<GithubItem> {
    if input.len() > 4096 || input.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let path = input
        .strip_prefix("https://github.com/")?
        .split('#')
        .next()?;
    let mut parts = path.strip_suffix('/').unwrap_or(path).split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if !valid_repo_part(owner) || !valid_repo_part(repo) {
        return None;
    }
    let kind = match parts.next()? {
        "issues" => GithubKind::Issue,
        "pull" => GithubKind::Pull,
        _ => return None,
    };
    let n = parts.next()?;
    if !n.bytes().all(|b| b.is_ascii_digit())
        || !matches!(parts.next(), None | Some("files"))
        || parts.next().is_some()
    {
        return None;
    }
    Some(GithubItem {
        owner: owner.to_ascii_lowercase(),
        repo: repo.to_ascii_lowercase(),
        kind,
        number: n.parse().ok()?,
    })
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct GithubBadge {
    pub kind: GithubKind,
    pub state: Option<GithubState>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct GithubLinkView {
    pub id: String,
    pub item: GithubItem,
    pub title: String,
    pub state: Option<GithubState>,
    pub draft: bool,
    pub author: Option<String>,
    #[serde(default, with = "crate::tasks::decimal::optional")]
    #[cfg_attr(feature="ipc-types",specta(type=Option<String>))]
    pub synced_at: Option<i64>,
    pub error: Option<GithubError>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GithubError {
    Auth,
    NotFound,
    Forbidden,
    Rate,
    Offline,
    Invalid,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_origin_and_path() {
        for suffix in ["", "/", "#discussion", "/files", "/files#diff"] {
            let item = parse(&format!(
                "https://github.com/Org/re.po/pull/4294967295{suffix}"
            ))
            .unwrap();
            assert_eq!(
                (item.owner.as_str(), item.kind, item.number.get()),
                ("org", GithubKind::Pull, u32::MAX)
            );
        }
        for url in [
            "https://github.com.evil.com/o/r/issues/1",
            "https://a@github.com/o/r/issues/1",
            "https://github.com:443/o/r/issues/1",
            "https://github.com/o/r/issues/0",
            "https://github.com/o/r/issues/4294967296",
            "https://github.com/о/r/issues/1",
            "http://github.com/o/r/issues/1",
            "https://github.com/o/r/pulls/1",
            "https://github.com/o/r/issues/+1",
            "https://github.com/o/r/issues/1?q",
            "https://github.com/o/r/../issues/1",
            "https://github.com/o/-r/issues/1",
            "https://github.com/%6f/r/issues/1",
        ] {
            assert!(parse(url).is_none(), "{url}")
        }
    }
}
