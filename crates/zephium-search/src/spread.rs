//! All pictures or all videos of what was searched for, where the page of
//! results only has the first of them.

use crate::{contract::address, Kind, Picture, Request, Subject};
use serde::Deserialize;
use std::sync::Arc;
use url::Url;

/// More than this nobody looks through.
const MOST: usize = 100;
const BEGINS: &str = "</main><!--wall:";

#[derive(Clone)]
pub struct Spread {
    pub kind: Kind,
    pub pieces: Vec<Piece>,
    /// What was found with them, for the way to each.
    pub subject: Arc<Subject>,
}

/// One picture or video of it.
#[derive(Clone)]
pub struct Piece {
    pub id: String,
    /// The page it is on, where that is known.
    pub url: Option<Url>,
    pub title: String,
    pub site: String,
    /// A few of its words, where it is something to read.
    pub said: Option<String>,
    /// What is known of it where it is a video.
    pub clip: Option<Arc<crate::Clip>>,
    /// As small as it stands beside the others, with the size of the whole.
    pub picture: Option<Picture>,
    /// The picture itself, where its site has it.
    pub full: Option<Url>,
    /// How many points that one is wide.
    pub wide: Option<u32>,
    /// Its colour, for the time until it is there.
    pub tint: Option<[u8; 3]>,
}

impl Piece {
    pub fn of_clip(clip: &crate::Clip) -> Self {
        Self {
            id: clip.id.clone(),
            url: Some(clip.url.clone()),
            title: clip.title.clone(),
            site: clip.site.clone(),
            said: None,
            clip: Some(Arc::new(clip.clone())),
            picture: clip.picture.clone(),
            full: None,
            wide: None,
            tint: None,
        }
    }

    /// Something that happened, a thing that is sold or a place to go, with
    /// what is asked first of such a one.
    pub fn of_page(page: &crate::Page) -> Self {
        let told = page.price.clone().into_iter().chain(page.rated());
        let told: Vec<String> = told.collect();
        let clip = crate::Clip {
            id: page.id.clone(),
            url: page.url.clone(),
            title: page.title.clone(),
            by: told.join(" · "),
            site: page.site.clone(),
            icon: page.icon.clone(),
            when: page.when.clone().or_else(|| page.open.clone()),
            length: None,
            picture: page.picture.clone(),
        };
        Self {
            said: page.text.clone(),
            ..Self::of_clip(&clip)
        }
    }

    /// One the page of results has already.
    pub fn of_shot(shot: &crate::Shot) -> Self {
        let (url, title) = shot.page.clone().unzip();
        let host = url.as_ref().and_then(Url::host_str).unwrap_or_default();
        Self {
            id: shot.id.clone(),
            site: host.trim_start_matches("www.").to_owned(),
            title: title.unwrap_or_else(|| shot.name.clone()),
            url,
            said: None,
            clip: None,
            picture: Some(shot.picture.clone()),
            full: None,
            wide: None,
            tint: None,
        }
    }

    /// Whether both show the same.
    pub fn is(&self, other: &Self) -> bool {
        let same = |of: fn(&Self) -> Option<&Url>| of(self).is_some() && of(self) == of(other);
        let picture = |piece: &Self| piece.picture.as_ref().map(|p| p.url.clone());
        same(|piece| piece.url.as_ref())
            || picture(self).is_some() && picture(self) == picture(other)
            || self.clip.is_some() && self.title == other.title
    }

    /// How wide it is for its height.
    pub fn shape(&self) -> f32 {
        let size = self.picture.as_ref().and_then(|p| p.width.zip(p.height));
        let size = size.filter(|(w, h)| *w > 0 && *h > 0);
        size.map_or(1.5, |(w, h)| w as f32 / h as f32)
    }
}

#[derive(Deserialize)]
struct Raw {
    picture: String,
    width: u32,
    height: u32,
    url: String,
    title: String,
    #[serde(default)]
    site: String,
    #[serde(default)]
    full: Option<String>,
    #[serde(default)]
    tint: Option<String>,
}

fn public(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let is_good = address(&url) && zephium_public_fetch::guard::public_target(&url);
    is_good.then_some(url)
}

/// The pictures a page of pictures told of.
pub(crate) fn pieces(html: &str) -> Vec<Piece> {
    let Some((_, tail)) = html.split_once(BEGINS) else {
        return Vec::new();
    };
    let Some(json) = tail.strip_suffix("-->") else {
        return Vec::new();
    };
    let Ok(all) = serde_json::from_str::<Vec<Raw>>(json) else {
        return Vec::new();
    };
    let words = |s: &str, most: usize| {
        let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
        line.chars().take(most).collect::<String>()
    };
    let piece = |raw: Raw| {
        // No picture is that slim, and none that small is one to look at.
        let shape = raw.width as f32 / raw.height.max(1) as f32;
        if raw.width.min(raw.height) < 120 || !(0.25..=4.).contains(&shape) {
            return None;
        }
        let picture = Url::parse(&raw.picture).ok()?;
        let tint = raw.tint.and_then(|tint| {
            let mut parts = tint.split(',').map(|part| part.parse().ok());
            Some([parts.next()??, parts.next()??, parts.next()??])
        });
        Some(Piece {
            id: picture.to_string(),
            url: Some(public(&raw.url)?),
            title: words(&raw.title, 300),
            site: words(&raw.site, 100),
            said: None,
            clip: None,
            picture: (picture.scheme() == "https").then_some(Picture {
                url: picture,
                width: Some(raw.width),
                height: Some(raw.height),
                shape: None,
            }),
            full: raw.full.and_then(|full| public(&full)),
            wide: Some(raw.width),
            tint,
        })
    };
    let mut out: Vec<Piece> = Vec::new();
    for piece in all.into_iter().filter_map(piece) {
        if out.len() < MOST && !out.iter().any(|there| there.id == piece.id) {
            out.push(piece);
        }
    }
    out
}

/// What all of its pictures are asked for by. A name that something else has
/// too would bring the pictures of that.
pub fn pictures_of(request: &Request, sort: crate::form::Sort) -> String {
    // Whoever says so already says it well.
    if crate::wants(&request.query).is_some() {
        return request.query.clone();
    }
    match sort {
        crate::form::Sort::App => format!("{} app", request.query),
        crate::form::Sort::Game => format!("{} game", request.query),
        _ => request.query.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_shown_and_opened_is_a_piece() {
        let one = |picture: &str, url: &str, width: u32| {
            format!(
                r#"{{"picture":"{picture}","width":{width},"height":600,"url":"{url}","title":" A  stone ","site":"Stones","full":"https://10.0.0.1/a.jpg","tint":"1,2,300"}}"#
            )
        };
        let good = "https://pictures.example.com/a.jpg";
        let all = [
            one(good, "https://stones.example.com/a", 900),
            one(good, "https://stones.example.com/b", 900),
            one("https://p.example.com/b.jpg", "http://127.0.0.1/", 900),
            one("https://p.example.com/c.jpg", "javascript:alert(1)", 900),
            one("https://p.example.com/d.jpg", "https://a.example.com/", 40),
        ];
        let page = |all: &str| format!("<main></main><!--wall:[{all}]-->");
        let found = pieces(&page(&all.join(",")));
        assert_eq!(found.len(), 1);
        let piece = &found[0];
        assert_eq!((piece.title.as_str(), piece.shape()), ("A stone", 1.5));
        assert_eq!((piece.full.clone(), piece.tint), (None, None));
        assert!(pieces("<main></main>").is_empty());
        assert!(pieces(&page("{")).is_empty());
    }
}
