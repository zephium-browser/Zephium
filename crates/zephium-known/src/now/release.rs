//! The newest release of a program and what changed in it, from GitHub. A
//! bare name is taken for the best known repository of that very name.

use serde::Deserialize;
use zephium_core::thing::{Credit, Fact};

use super::MAX_ROWS;
use crate::{
    about,
    net::{self, Failed, Net},
    say::Tongue,
    wiki::{clip, plain},
};

const API: &str = "https://api.github.com";
const SITE: &str = "https://github.com/";
/// Fewer stars than this and a repository of the name may be anybody's.
const KNOWN_BY: u64 = 1000;
const MAX_LINE: usize = 200;

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    items: Vec<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    name: String,
    full_name: String,
    #[serde(default)]
    stargazers_count: u64,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
}

/// "owner/repo" of a name, or of itself.
async fn repository(net: &Net, asked: &str) -> Result<Option<(String, String)>, Failed> {
    if let Some((owner, repo)) = asked.split_once('/') {
        let fits = about::part(owner) && about::part(repo);
        return Ok(fits.then(|| (owner.to_owned(), repo.to_owned())));
    }
    if !about::part(asked) {
        return Ok(None);
    }
    let query = format!("{asked} in:name");
    let url = net::url(
        &format!("{API}/search/repositories"),
        &[("q", &query), ("sort", "stars"), ("per_page", "5")],
    )?;
    let found: Found = net.json(&url).await?.ok_or(Failed)?;
    Ok(found
        .items
        .into_iter()
        .filter(|r| r.name.eq_ignore_ascii_case(asked) && r.stargazers_count >= KNOWN_BY)
        .find_map(|r| {
            let (owner, repo) = r.full_name.split_once('/')?;
            (about::part(owner) && about::part(repo)).then(|| (owner.to_owned(), repo.to_owned()))
        }))
}

/// The points of what changed, as plain lines.
pub(super) fn changes(body: &str) -> Vec<String> {
    let mut points: Vec<String> = Vec::new();
    let mut open = false;
    for line in body.lines().take(400) {
        let point = line.trim_start();
        match point
            .strip_prefix("- ")
            .or_else(|| point.strip_prefix("* "))
        {
            Some(point) => {
                points.push(point.to_owned());
                open = true;
            }
            // An indented line goes on with the point above it.
            None if open && line.starts_with(' ') && !point.is_empty() => {
                if let Some(last) = points.last_mut() {
                    last.push(' ');
                    last.push_str(point);
                }
            }
            None => open = false,
        }
    }
    points
        .iter()
        .map(|point| clip(&plain(&told(point)), MAX_LINE))
        .filter(|line| !line.is_empty())
        .collect()
}

/// A point without its markup: a link is told by its words, and the numbers
/// of the issues it closes are left out.
fn told(point: &str) -> String {
    let mut out = String::new();
    let mut rest = point;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((words, after)) = after.split_once("](") else {
            break;
        };
        let Some((_, after)) = after.split_once(')') else {
            break;
        };
        out.push_str(before);
        out.push_str(words);
        rest = after;
    }
    out.push_str(rest);
    let out = out.replace(['*', '`'], "");
    let number = |word: &str| {
        let word = word.trim_matches(['(', ')', '[', ']', ',', ':', '.']);
        word.strip_prefix('#')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    out.split_whitespace()
        .filter(|word| !number(word))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) async fn newest(net: &Net, asked: &str, tongue: Tongue) -> Result<Option<Fact>, Failed> {
    let Some((owner, repo)) = repository(net, asked).await? else {
        return Ok(None);
    };
    let url = net::url(&format!("{API}/repos/{owner}/{repo}/releases/latest"), &[])?;
    let Some(release) = net.json::<Release>(&url).await? else {
        return Ok(None);
    };
    if !release.html_url.starts_with(SITE) {
        return Ok(None);
    }
    let day = release
        .published_at
        .as_deref()
        .and_then(|at| at.get(..10)?.parse::<jiff::civil::Date>().ok());
    let also = day.map_or_else(String::new, |day| {
        let word = tongue.pick("released", "wydanie z", "erschienen am");
        format!("{word} {}", tongue.date(day))
    });
    let label = tongue.pick("Repository", "Repozytorium", "Repository");
    let mut rows = vec![(label.to_owned(), format!("{owner}/{repo}"))];
    rows.extend(
        changes(release.body.as_deref().unwrap_or_default())
            .into_iter()
            .take(MAX_ROWS - 1)
            .map(|line| (String::new(), line)),
    );
    Ok(Some(Fact {
        name: repo,
        is: clip(&release.tag_name, 60),
        also,
        rows,
        url: release.html_url.clone(),
        from: vec![Credit::new("GitHub", release.html_url)],
        ..Fact::default()
    }))
}
