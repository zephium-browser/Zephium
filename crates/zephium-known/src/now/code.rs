//! A question in code, answered by Stack Overflow: the accepted answer, else
//! the best, of the best matching question. Its words are CC BY-SA, so the
//! author and the licence are named.

use serde::Deserialize;
use zephium_core::thing::{Credit, Fact, Said};

use crate::{
    net::{self, Failed, Net},
    say::Tongue,
    wiki::{clip, plain},
};

const API: &str = "https://api.stackexchange.com/2.3";
const HOST: &str = "api.stackexchange.com";
const SITE: &str = "https://stackoverflow.com";
const MAX_STEPS: usize = 12;
const MAX_TEXT: usize = 600;
const MAX_CODE: usize = 2000;

#[derive(Deserialize)]
struct Reply<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    /// Seconds the site asks to be left alone.
    #[serde(default)]
    backoff: u64,
}

#[derive(Deserialize)]
struct Question {
    question_id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    accepted_answer_id: Option<u64>,
}

#[derive(Deserialize)]
struct Answer {
    answer_id: u64,
    #[serde(default)]
    is_accepted: bool,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    body: String,
    #[serde(default)]
    content_license: String,
    #[serde(default)]
    owner: Owner,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Owner {
    display_name: String,
}

async fn ask<T: for<'de> Deserialize<'de>>(
    net: &Net,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Vec<T>, Failed> {
    let base = [
        ("site", "stackoverflow"),
        ("order", "desc"),
        ("pagesize", "5"),
    ];
    let query: Vec<(&str, &str)> = base.iter().chain(query).copied().collect();
    let url = net::url(&format!("{API}/{path}"), &query)?;
    let reply: Reply<T> = net.json(&url).await?.ok_or(Failed)?;
    if reply.backoff > 0 {
        net.rest(HOST, reply.backoff);
    }
    Ok(reply.items)
}

pub(super) async fn answered(
    net: &Net,
    words: &str,
    tongue: Tongue,
) -> Result<Option<Fact>, Failed> {
    let search = [("sort", "relevance"), ("answers", "1"), ("q", words)];
    let mut questions: Vec<Question> = ask(net, "search/advanced", &search).await?;
    // One whose asker accepted an answer, among the closest.
    let at = questions
        .iter()
        .take(3)
        .position(|q| q.accepted_answer_id.is_some())
        .unwrap_or(0);
    if at >= questions.len() {
        return Ok(None);
    }
    let question = questions.swap_remove(at);
    let path = format!("questions/{}/answers", question.question_id);
    let mut answers: Vec<Answer> =
        ask(net, &path, &[("sort", "votes"), ("filter", "withbody")]).await?;
    let at = answers.iter().position(|a| a.is_accepted).unwrap_or(0);
    if at >= answers.len() {
        return Ok(None);
    }
    let answer = answers.swap_remove(at);
    let steps = steps(&answer.body);
    let Some(first) = steps.first() else {
        return Ok(None);
    };
    let what = if answer.is_accepted {
        tongue.pick(
            "accepted answer",
            "zaakceptowana odpowiedź",
            "akzeptierte Antwort",
        )
    } else {
        tongue.pick("best answer", "najlepsza odpowiedź", "beste Antwort")
    };
    let score = tongue.pick("score", "punkty", "Punkte");
    let url = format!("{SITE}/a/{}", answer.answer_id);
    let licence = Some(clip(&answer.content_license, 20))
        .filter(|licence| !licence.is_empty())
        .unwrap_or_else(|| "CC BY-SA".to_owned());
    let author = clip(&plain(&answer.owner.display_name), 60);
    Ok(Some(Fact {
        name: clip(&plain(&question.title), 200),
        is: clip(&first.text, 200),
        also: format!("{what}, {score} {}", answer.score),
        url: url.clone(),
        from: vec![
            Credit::new(&format!("{author}, {licence}"), url),
            Credit::new(
                "Stack Overflow",
                format!("{SITE}/q/{}", question.question_id),
            ),
        ],
        steps,
        ..Fact::default()
    }))
}

/// An answer's page as pieces of words and code, in order.
fn steps(body: &str) -> Vec<Said> {
    let mut steps = Vec::new();
    let mut rest = body;
    while !rest.is_empty() && steps.len() < MAX_STEPS {
        let code = rest.find("<pre").unwrap_or(rest.len());
        let (text, after) = rest.split_at(code);
        for block in text.split("</p>").flat_map(|b| b.split("</li>")) {
            let block = clip(&plain(block), MAX_TEXT);
            if !block.is_empty() && steps.len() < MAX_STEPS {
                steps.push(Said {
                    text: block,
                    code: false,
                });
            }
        }
        let end = after.find("</pre>").unwrap_or(after.len());
        let (block, after) = after.split_at(end);
        let block = as_written(block);
        if !block.is_empty() && steps.len() < MAX_STEPS {
            steps.push(Said {
                text: block,
                code: true,
            });
        }
        rest = after.strip_prefix("</pre>").unwrap_or_default();
    }
    steps
}

/// Code with its lines and spaces kept: only the tags go.
fn as_written(block: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in block.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    let mut out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    if out.len() > MAX_CODE {
        let end = out.floor_char_boundary(MAX_CODE);
        let end = out[..end].rfind('\n').unwrap_or(end);
        out.truncate(end);
        out.push_str("\n…");
    }
    out.trim_matches('\n').to_owned()
}
