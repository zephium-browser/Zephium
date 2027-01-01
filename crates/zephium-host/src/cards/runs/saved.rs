//! What a run found and read, kept in a folder of its own so that the same
//! run can be made again without asking any site or engine a second time.
//! Only in the check build, whose profile is thrown away, and only where it
//! is told to with `ZEPHIUM_CHECK_KEEP_RUNS`.

use super::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use zephium_product::workspace::Found;

/// The file for what was found for these words, or on this page.
pub(super) fn file(kept: &Path, kind: &str, of: &str) -> PathBuf {
    use sha2::Digest;
    let name = sha2::Sha256::digest(of.as_bytes());
    let name: String = name.iter().take(12).map(|b| format!("{b:02x}")).collect();
    kept.join(format!("{kind}-{name}.json"))
}

pub(super) fn told(found: &Found) -> Value {
    let passages = found.passages.iter().map(|p| json!([p.heading, p.text]));
    json!({"title": found.title, "dated": found.dated, "picture": found.picture,
        "shown": found.shown,
        "passages": passages.collect::<Vec<_>>()})
}

/// How long it took is kept with it, for a run waits for its pages.
pub(super) fn keep(kept: &Path, kind: &str, of: &str, began: Instant, is: Value) {
    let is = json!({"of": of, "ms": began.elapsed().as_millis() as u64, "is": is});
    if let Ok(bytes) = serde_json::to_vec_pretty(&is) {
        let _ = std::fs::write(file(kept, kind, of), bytes);
    }
}

#[cfg(feature = "pages-check")]
fn folder() -> Option<&'static Path> {
    static KEPT: std::sync::LazyLock<Option<PathBuf>> = std::sync::LazyLock::new(|| {
        let kept = PathBuf::from(std::env::var_os("ZEPHIUM_CHECK_KEEP_RUNS")?);
        std::fs::create_dir_all(&kept).ok()?;
        kept.is_absolute().then_some(kept)
    });
    KEPT.as_deref()
}

/// What was found for these words, a line for each.
#[cfg(feature = "pages-check")]
pub(super) fn searched(query: &str, began: Instant, found: &str) {
    if let Some(kept) = folder() {
        let lines: Vec<_> = found.lines().collect();
        keep(kept, "search", query, began, json!(lines));
    }
}

/// The engine's own page for these words, as the drawn scenes read it.
#[cfg(feature = "pages-check")]
pub(in crate::cards) fn results(query: &str, url: &url::Url, html: &str) {
    let Some(kept) = folder().map(|kept| kept.join("engine")) else {
        return;
    };
    let name: String = query
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .take(60)
        .collect();
    let is = json!({"url": url.as_str(), "snapshot": html});
    if std::fs::create_dir_all(&kept).is_ok() {
        let _ = std::fs::write(kept.join(format!("{name}.json")), is.to_string());
    }
}

/// What a page said, and whether it had to be opened for it.
#[cfg(feature = "pages-check")]
pub(super) fn read(url: &str, began: Instant, opened: bool, found: Option<&Found>) {
    let Some(kept) = folder() else {
        return;
    };
    let is = found.map_or(Value::Null, told);
    match opened {
        true => {
            keep(kept, "page", url, began, json!({"opens": true}));
            keep(kept, "real", url, began, is);
        }
        false => keep(kept, "page", url, began, is),
    }
}

/// What stands on the canvas, as the pictures of it are drawn from.
pub fn drawn(doc: &Document) -> Value {
    let mut said = doc.answer.blocks().iter().filter_map(|b| match &b.part {
        w::Part::Written { section } => {
            let section = serde_json::to_value(section).ok()?;
            let text = section.get("text").cloned();
            text.or_else(|| {
                let words = section.get("words")?.as_array()?;
                let words = words
                    .iter()
                    .filter_map(|w| w.as_str().or(w["text"].as_str()));
                Some(words.collect::<String>().into())
            })
        }
        _ => None,
    });
    let site = |url: &str| {
        let url = url::Url::parse(url).ok()?;
        let host = url.host_str()?;
        Some(host.trim_start_matches("www.").to_owned())
    };
    let sources = doc.sources.iter().map(|s| {
        let url = s.page.as_ref().map_or("", |(url, _)| url.as_str());
        json!({"site": site(url), "host": site(url), "url": url, "picture": s.picture()})
    });
    json!({"says": said.next(), "why": said.next(), "sources": sources.collect::<Vec<_>>(),
        "made": doc.answer.made(), "got": doc.answer.got(), "order": doc.answer.order(),
        "open": doc.answer.still_open()})
}
