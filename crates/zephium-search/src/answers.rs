mod calculation;
mod conversion;
mod definition;
mod flight;
mod market;
mod meet;
mod panel;
mod pictures;
mod place;
mod product;
mod question;
mod story;
mod table;
mod time;
mod translation;
mod video;
mod ware;
mod weather;

use crate::{address, check_results_url, Error, ResultsPage, Wall};
use serde_json::Value;
use url::Url;
use zephium_core::search::SearchEngine;

pub use calculation::Calculation;
pub use conversion::{Conversion, ConversionKind};
pub use definition::Definition;
pub use flight::{leads_on, Flight, Flights};
pub use market::Market;
pub use meet::{Meet, Side};
pub(crate) use panel::is_house;
pub use panel::{Fact, Panel, PanelKind, Person, Spot, Watch};
pub use pictures::Seen;
pub use place::Place;
pub use product::{Offer, Product};
pub use story::TopStory;
pub use table::{Table, TableRow};
pub use time::LocalTime;
pub use translation::Translation;
pub use video::Video;
pub(crate) use ware::from_page;
pub use ware::{only_page_shows, Ware};
pub use weather::{Blow, Day, Hour, Sky, TemperatureUnit, Weather};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Weather(Weather),
    Time(LocalTime),
    Conversion(Conversion),
    Calculation(Calculation),
    Definition(Definition),
    Translation(Translation),
    Flights(Flights),
    Places(Vec<Place>),
    Wares(Vec<Ware>),
    Panel(Box<Panel>),
    Product(Product),
    Video(Video),
    TopStory(TopStory),
    Pictures(Vec<Seen>),
    Meets(Vec<Meet>),
    Market(Market),
    Table(Table),
    RelatedQuestion(String),
    /// The words the engine searched for in place of those it was given.
    Instead(String),
}

impl Answer {
    /// Whether this answers the words by itself, so a page on which no results
    /// could be read is still worth showing. Related questions, pictures of
    /// other things and offers are not.
    pub(crate) fn stands_alone(&self) -> bool {
        matches!(
            self,
            Self::Weather(_)
                | Self::Time(_)
                | Self::Conversion(_)
                | Self::Calculation(_)
                | Self::Definition(_)
                | Self::Translation(_)
                | Self::Flights(_)
                | Self::Places(_)
                | Self::Meets(_)
                | Self::Market(_)
                | Self::Table(_)
                | Self::Panel(_)
        )
    }
}

pub fn read_answers(page: &ResultsPage, query: &str) -> crate::Result<Vec<Answer>> {
    if query.len() > 2048
        || page.url.as_str().len() > 8192
        || page.truncated
        || page.html.len() > zephium_map_driver::MAX_RESULTS_SOURCE_BYTES
    {
        return Ok(Vec::new());
    }
    match check_results_url(SearchEngine::Google, &page.url, query) {
        Ok(()) => {}
        Err(crate::PageFailure::Consent) => return Err(Error::Wall(Wall::Consent)),
        Err(_) => return Ok(Vec::new()),
    }
    let html = &page.html;
    let html = html.strip_prefix(crate::source::FILLING).unwrap_or(html);
    if html.starts_with("<main><p>Before you continue</p></main>") {
        return Err(Error::Wall(Wall::Consent));
    }
    let mut queries = page.url.query_pairs().filter(|(key, _)| key == "q");
    if queries.nth(1).is_some()
        || page
            .url
            .query_pairs()
            .any(|(key, value)| key == "udm" || key == "tbm" && value != "nws")
        || !html.starts_with("<main>")
    {
        return Ok(Vec::new());
    }
    let Some((_, tail)) = html.split_once("</main><!--answers:") else {
        return Ok(Vec::new());
    };
    let Some((json, rest)) = tail.split_once("-->") else {
        return Ok(Vec::new());
    };
    if json.len() > 128 * 1024
        || json.contains(['<', '>'])
        || !(rest.is_empty() || rest.starts_with("<!--outline:") && rest.ends_with("-->"))
    {
        return Ok(Vec::new());
    }
    let Ok(Value::Array(rows)) = serde_json::from_str(json) else {
        return Ok(Vec::new());
    };
    if rows.len() > 40 {
        return Ok(Vec::new());
    }
    let mut answers: Vec<Answer> = Vec::new();
    for row in &rows {
        let Some(answer) = read(row, query) else {
            continue;
        };
        if let Answer::Product(product) = &answer
            && let Some(Answer::Product(existing)) = answers
                .iter_mut()
                .find(|item| matches!(item, Answer::Product(found) if found.name == product.name))
        {
            for picture in &product.pictures {
                if !existing.pictures.contains(picture) {
                    existing.pictures.push(picture.clone());
                }
            }
            for offer in &product.offers {
                if !existing.offers.contains(offer) {
                    existing.offers.push(offer.clone());
                }
            }
        } else if !answers.contains(&answer) {
            answers.push(answer);
        }
    }
    Ok(answers)
}

fn read(row: &Value, query: &str) -> Option<Answer> {
    Some(match row.get("kind")?.as_str()? {
        "weather" => Answer::Weather(weather::read(row, query)?),
        "time" => Answer::Time(time::read(row)?),
        "units" => Answer::Conversion(conversion::read(row, ConversionKind::Units)?),
        "currency" => Answer::Conversion(conversion::read(row, ConversionKind::Currency)?),
        "sum" => Answer::Calculation(calculation::read(row)?),
        "definition" => Answer::Definition(definition::read(row)?),
        "translation" => Answer::Translation(translation::read(row)?),
        "flights" => Answer::Flights(flight::read(row)?),
        "places" => Answer::Places(place::read(row)?),
        "goods" => Answer::Wares(ware::read(row)?),
        "panel" => Answer::Panel(Box::new(panel::read(row)?)),
        "product" => Answer::Product(product::read(row)?),
        "video" => Answer::Video(video::read(row)?),
        "story" => Answer::TopStory(story::read(row)?),
        "matches" => Answer::Meets(meet::read(row)?),
        "market" => Answer::Market(market::read(row)?),
        "table" => Answer::Table(table::read(row, query)?),
        "pictures" => Answer::Pictures(pictures::read(row)?),
        "question" => Answer::RelatedQuestion(question::read(row)?),
        "instead" => Answer::Instead(text(row, "words", 512)?),
        _ => return None,
    })
}

fn text(row: &Value, key: &str, max: usize) -> Option<String> {
    let raw = row.get(key)?.as_str()?;
    if raw.len() > max || raw.contains(['<', '>', '\u{fffd}']) {
        return None;
    }
    let clean = zephium_map::shown(raw, max)?;
    (clean == raw.split_whitespace().collect::<Vec<_>>().join(" ")).then_some(clean)
}

// Session links are actions only, never pictures or official-site evidence.
fn action(row: &Value) -> Option<Url> {
    let raw = row.get("url")?.as_str()?;
    if raw.len() <= 2048
        && (raw.starts_with("/goto?") || raw.starts_with("https://www.google.com/goto?"))
        && !raw.contains(|c: char| c.is_control() || c.is_whitespace())
    {
        let url = SearchEngine::Google.search("q")?.join(raw).ok()?;
        return crate::is_result_redirect(&url).then_some(url);
    }
    link(row, "url")
}

fn link(row: &Value, key: &str) -> Option<Url> {
    let raw = row.get(key)?.as_str()?;
    if raw.len() > 2048
        || !raw.starts_with("https://")
        || raw.contains(['\\', '<', '>'])
        || raw.contains(|c: char| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let source = Url::parse(raw).ok()?;
    let url = zephium_map::results::result_link(SearchEngine::Google, &source)?;
    (url.scheme() == "https"
        && url.domain()?.contains('.')
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && address(&url))
    .then_some(url)
}

fn items<'a, T>(
    row: &'a Value,
    key: &str,
    max: usize,
    parse: impl Fn(&'a Value) -> Option<T>,
) -> Vec<T> {
    row.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(max)
        .filter_map(parse)
        .collect()
}
