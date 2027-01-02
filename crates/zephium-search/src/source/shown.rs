//! The pictures a results page shows of what was searched for. They lie with
//! the engine itself, so reading them tells nobody else anything.

use crate::*;
use url::Url;
use zephium_core::search::SearchEngine;
use zephium_map::{doc, Doc};

/// The most that are ever shown.
const MOST: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// What the page says it is a picture of, if it says so.
    pub name: String,
    pub picture: Url,
    /// The result it belongs to.
    pub of: Option<Url>,
}

/// A small picture that came with the page itself, encoded as it was there.
#[derive(Clone, PartialEq, Eq)]
pub struct Still {
    /// What it is asked for by. Nothing lies there.
    pub url: Url,
    pub bytes: std::sync::Arc<[u8]>,
}

impl std::fmt::Debug for Still {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Still({} bytes)", self.bytes.len())
    }
}

impl Still {
    pub(crate) fn new(of: &Url, encoded: &str) -> Option<Self> {
        use base64::Engine as _;
        let encoded = ["image/jpeg", "image/png", "image/webp"]
            .iter()
            .find_map(|mime| encoded.strip_prefix("data:")?.strip_prefix(mime))?
            .strip_prefix(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        let mut url = of.clone();
        url.set_fragment(Some("still"));
        Some(Self {
            url,
            bytes: bytes.into(),
        })
    }
}

pub(crate) fn own(engine: SearchEngine, url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let numbered = |before: &str, after: &str| {
        host.strip_prefix(before)
            .and_then(|h| h.strip_suffix(after))
            .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    url.scheme() == "https"
        && match engine {
            SearchEngine::Google => {
                numbered("encrypted-tbn", ".gstatic.com")
                    || numbered("lh", ".googleusercontent.com")
                    || host == "ssl.gstatic.com"
                        && url.path().starts_with("/onebox/media/sports/logos/")
            }
            // Its other addresses are the marks of the sites.
            SearchEngine::DuckDuckGo => {
                host == "external-content.duckduckgo.com" && url.path().starts_with("/iu/")
            }
            _ => false,
        }
}

/// Whether this is a copy that an engine keeps for its own page only.
pub fn is_kept_for_itself(url: &Url) -> bool {
    own(SearchEngine::DuckDuckGo, url)
}

pub(super) fn read(engine: SearchEngine, doc: &Doc) -> Vec<Shown> {
    let nodes = doc.nodes();
    let mut out: Vec<Shown> = Vec::new();
    for node in nodes.iter().filter(|n| n.role == doc::Role::Image) {
        let Some(picture) = node.image_source.as_ref().filter(|u| own(engine, u)) else {
            continue;
        };
        let of = node
            .parent
            .and_then(|i| nodes.get(i as usize))
            .and_then(|p| p.destination.clone());
        let name = page_title(&node.name);
        if out.iter().any(|s| s.picture == *picture) || of.is_none() && name.is_empty() {
            continue;
        }
        out.push(Shown {
            name,
            picture: picture.clone(),
            of,
        });
        if out.len() == MOST {
            break;
        }
    }
    out
}
