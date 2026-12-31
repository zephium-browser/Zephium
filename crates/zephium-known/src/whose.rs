//! Whose a picture of the encyclopedia is: the maker and the licence that the
//! file itself names, and the file's page, where both can be read.

use std::collections::HashMap;

use futures_util::future::join_all;
use serde::Deserialize;
use url::Url;
use zephium_core::thing::Credit;

use crate::{
    net::{self, Failed, Net},
    wiki::{clip, plain},
};

/// The shared collection; other files belong to one encyclopedia.
const SHARED: &str = "commons";
const MAX_FILES: usize = 50;
const MAX_PLACES: usize = 3;
const MAX_MAKER: usize = 80;
const MAX_LICENCE: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct File {
    /// [`SHARED`], or the language of the encyclopedia that holds it.
    held: String,
    /// As the encyclopedia names it, with underscores.
    name: String,
}

impl File {
    /// The file behind a picture's address, which says where it is held:
    /// "/wikipedia/commons/…" or "/wikipedia/en/…".
    pub fn of(picture: &str, name: &str) -> Option<Self> {
        let address = Url::parse(picture).ok()?;
        let held = address.path_segments()?.nth(1)?;
        let plain = |held: &str| {
            !held.is_empty() && held.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        };
        (plain(held) && !name.is_empty() && !name.contains(['|', '#'])).then(|| Self {
            held: held.to_owned(),
            name: name.replace(' ', "_"),
        })
    }

    fn host(held: &str) -> String {
        if held == SHARED {
            "commons.wikimedia.org".to_owned()
        } else {
            format!("{held}.wikipedia.org")
        }
    }

    fn page(&self) -> String {
        let base = format!("https://{}/wiki", Self::host(&self.held));
        net::under(&base, &format!("File:{}", self.name))
            .map(String::from)
            .unwrap_or_default()
    }

    fn holder(&self) -> &'static str {
        if self.held == SHARED {
            "Wikimedia Commons"
        } else {
            "Wikipedia"
        }
    }

    /// Where the file could not be asked: its page still says whose it is.
    pub fn unnamed(&self) -> Credit {
        Credit::new(self.holder(), self.page())
    }
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    query: Query,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Query {
    normalized: Vec<Renamed>,
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Renamed {
    from: String,
    to: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Page {
    title: String,
    imageinfo: Vec<Info>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Info {
    extmetadata: Told,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Told {
    artist: Value,
    license_short_name: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Value {
    value: serde_json::Value,
}

impl Value {
    fn text(&self, most: usize) -> String {
        let text = self.value.as_str().unwrap_or_default();
        clip(&plain(text), most)
    }
}

/// Whose each of these files is, from one request to each place that holds
/// some of them. A file that could not be asked about is not in the answer.
pub(crate) async fn of(net: &Net, files: &[File]) -> HashMap<File, Credit> {
    let mut files: Vec<&File> = files.iter().collect();
    files.sort_unstable();
    files.dedup();
    let asked = files
        .chunk_by(|a, b| a.held == b.held)
        .take(MAX_PLACES)
        .map(|held| ask(net, &held[..held.len().min(MAX_FILES)]));
    join_all(asked)
        .await
        .into_iter()
        .flat_map(Result::unwrap_or_default)
        .collect()
}

async fn ask(net: &Net, files: &[&File]) -> Result<Vec<(File, Credit)>, Failed> {
    let Some(first) = files.first() else {
        return Ok(Vec::new());
    };
    let titles: Vec<String> = files.iter().map(|f| format!("File:{}", f.name)).collect();
    let url = net::url(
        &format!("https://{}/w/api.php", File::host(&first.held)),
        &[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("prop", "imageinfo"),
            ("iiprop", "extmetadata"),
            ("iiextmetadatafilter", "Artist|LicenseShortName"),
            ("iiextmetadatalanguage", "en"),
            ("titles", &titles.join("|")),
        ],
    )?;
    let reply: Reply = net.json(&url).await?.ok_or(Failed)?;
    // The answer writes titles with spaces, and the word for "File" as its
    // language has it.
    let bare = |title: &str| {
        title
            .split_once(':')
            .map_or("", |(_, name)| name)
            .to_owned()
    };
    let renamed: HashMap<String, String> = reply
        .query
        .normalized
        .iter()
        .map(|r| (bare(&r.from), bare(&r.to)))
        .collect();
    let told: HashMap<String, &Told> = reply
        .query
        .pages
        .iter()
        .filter_map(|page| Some((bare(&page.title), &page.imageinfo.first()?.extmetadata)))
        .collect();
    Ok(files
        .iter()
        .filter_map(|&file| {
            let title = renamed.get(&file.name).unwrap_or(&file.name);
            let told = told.get(title)?;
            let maker = told.artist.text(MAX_MAKER);
            let licence = told.license_short_name.text(MAX_LICENCE);
            let name = match (maker.is_empty(), licence.is_empty()) {
                (false, false) => format!("{maker}, {licence}"),
                (false, true) => maker,
                (true, false) => format!("{}, {licence}", file.holder()),
                (true, true) => return None,
            };
            Some((file.clone(), Credit::new(&name, file.page())))
        })
        .collect())
}
