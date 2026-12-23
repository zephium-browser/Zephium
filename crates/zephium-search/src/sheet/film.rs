//! A clip whose own address is known has a sharper still than the one that
//! lies in a page of results. Whoever asks for it tells the site which one.

use super::Clip;
use url::Url;
use zephium_core::search::SearchEngine;

/// Where the site of the films keeps their stills.
const STILLS: &str = "https://i.ytimg.com/vi/";

impl Clip {
    /// Its still sharp enough for a card.
    pub fn sharper(&self) -> Option<Url> {
        still_of(&self.url)
    }
}

/// Where the still of the film at `film` is, if its site keeps one.
pub fn still_of(film: &Url) -> Option<Url> {
    let host = film.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = film.path();
    let id = match host {
        "youtu.be" => path.strip_prefix('/')?.to_owned(),
        "youtube.com" | "m.youtube.com" => match path.strip_prefix("/shorts/") {
            Some(id) => id.to_owned(),
            None if path == "/watch" => {
                let mut pairs = film.query_pairs();
                pairs.find(|(key, _)| key == "v")?.1.into_owned()
            }
            None => return None,
        },
        _ => return None,
    };
    let mut bytes = id.bytes();
    let is_id = id.len() == 11 && bytes.all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    // Kept for every film. It is 480 wide, with a black band over and under
    // the film's own shape, which a place in that shape cuts off.
    is_id.then(|| Url::parse(&format!("{STILLS}{id}/hqdefault.jpg")).ok())?
}

/// Whether a still that is in view may be asked for there. The engine of the
/// same house knows the search already. With any other one only those that the
/// person turns to are asked for.
pub fn may_sharpen(engine: Option<SearchEngine>, is_pointed: bool) -> bool {
    is_pointed || engine == Some(SearchEngine::Google)
}

#[test]
fn only_a_known_film_has_a_sharper_still() {
    let still = |url: &str| {
        let clip = Clip {
            id: "c".into(),
            url: Url::parse(url).unwrap(),
            title: "How to tie a tie".into(),
            by: "Ada Moor".into(),
            site: "YouTube".into(),
            icon: None,
            when: None,
            length: None,
            picture: None,
        };
        clip.sharper().map(|url| url.to_string())
    };
    let there = Some("https://i.ytimg.com/vi/aB3-_fgHiJk/hqdefault.jpg".to_owned());
    assert_eq!(
        still("https://www.youtube.com/watch?v=aB3-_fgHiJk&t=9"),
        there
    );
    assert_eq!(still("https://www.youtube.com/shorts/aB3-_fgHiJk"), there);
    assert_eq!(still("https://youtu.be/aB3-_fgHiJk"), there);
    for url in [
        "https://www.youtube.com/watch?v=../../other",
        "https://www.youtube.com/@adamoor",
        "https://www.youtube.com/watch",
        "https://youtube.com.example/watch?v=aB3-_fgHiJk",
        "https://www.google.com/goto?url=CAESlAEBxCJF17scUkzSzwe_",
        "https://vimeo.com/76979871",
    ] {
        assert_eq!(still(url), None, "{url}");
    }
    assert!(may_sharpen(Some(SearchEngine::Google), false));
    assert!(!may_sharpen(Some(SearchEngine::DuckDuckGo), false));
    assert!(!may_sharpen(None, false));
    assert!(may_sharpen(Some(SearchEngine::DuckDuckGo), true));
}
