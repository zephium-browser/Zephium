//! What Zephium's own service can add to a free search, and what it costs. The
//! prices and the balance are the service's word alone: what it does not say
//! is not offered.

use crate::*;
use serde::Deserialize;

/// One thing a person can add to a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extra {
    Products,
    Companies,
    People,
    Papers,
    Filings,
    /// Pictures, video, news, talk and places.
    Media,
}

impl Extra {
    pub const ALL: [Self; 6] = [
        Self::Products,
        Self::Companies,
        Self::People,
        Self::Papers,
        Self::Filings,
        Self::Media,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Products => "products",
            Self::Companies => "companies",
            Self::People => "people",
            Self::Papers => "papers",
            Self::Filings => "filings",
            Self::Media => "media",
        }
    }

    pub fn parts(self) -> &'static [Kind] {
        match self {
            Self::Products => &[Kind::Product],
            Self::Companies => &[Kind::Organization],
            Self::People => &[Kind::Person],
            Self::Papers => &[Kind::Paper],
            Self::Filings => &[Kind::Filing],
            Self::Media => &[Kind::Image, Kind::Video, Kind::News, Kind::Discussion],
        }
    }
}

impl Request {
    /// The free search alone, and what the service is asked for beside it.
    pub fn apart(&self) -> (Self, Option<Self>) {
        let mut free = self.clone();
        let Depth::With(extra) = self.depth else {
            return (free, None);
        };
        free.depth = Depth::Engine;
        let paid = Self {
            depth: Depth::Deeper,
            // The parts say it all; a mode would ask for more than was offered.
            mode: Mode::Everything,
            parts: extra.parts().to_vec(),
            ..self.clone()
        };
        (free, Some(paid))
    }
}

impl Subject {
    /// Puts what the service found with what the free search found. The free
    /// results keep their places.
    pub fn join(&mut self, added: Self) {
        let there = self.records();
        let records: Vec<Record> = added
            .hits()
            .iter()
            .flat_map(Hit::records)
            .filter(|r| !there.contains(&r.item.id) && self.request.accepts(r.item.kind))
            .take(MAX_ITEMS.saturating_sub(there.len()))
            .cloned()
            .collect();
        // What is there already is worth more than what no longer fits.
        let _ = self.append(records);
        if self.entity.is_none() && added.entity.is_some() {
            self.entity_at = self.hits().len();
            self.entity = added.entity;
        }
        self.failed.extend(added.failed);
        self.cost = added.cost;
    }

    /// The service did not bring what was asked of it.
    pub fn without(&mut self, extra: Extra) {
        self.failed
            .extend(extra.parts().iter().map(|part| (*part, true)));
    }

    /// Nothing of what was added came.
    pub fn lacks(&self, extra: Extra) -> bool {
        extra
            .parts()
            .iter()
            .all(|part| self.failures().contains_key(part))
    }

    fn records(&self) -> std::collections::HashSet<String> {
        self.hits()
            .iter()
            .flat_map(Hit::records)
            .map(|r| r.item.id.clone())
            .collect()
    }
}

/// An amount in the service's smallest units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Units(u64);

/// What is offered now, and what the person has left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offers {
    /// How many units are one credit.
    unit: u64,
    left: Units,
    offers: Vec<(Extra, Units)>,
}

#[derive(Deserialize)]
struct Told {
    credit_units: String,
    credits_remaining: String,
    sources: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct Source {
    id: String,
    parts: Vec<Kind>,
    units: String,
}

fn amount(text: &str) -> Option<u64> {
    let plain = !text.is_empty() && text.len() <= 18 && text.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

impl Offers {
    /// A source that is not known here, or whose price can't be read, is left
    /// out; the others stay.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 64 * 1024 {
            return Err(Error::Limit);
        }
        let told: Told = serde_json::from_slice(bytes).map_err(|_| Error::Protocol)?;
        let unit = amount(&told.credit_units).filter(|unit| *unit > 0);
        let left = amount(&told.credits_remaining);
        let (Some(unit), Some(left)) = (unit, left) else {
            return Err(Error::Protocol);
        };
        let mut offers: Vec<(Extra, Units)> = Vec::new();
        for source in told.sources.into_iter().take(64) {
            let Ok(source) = serde_json::from_value::<Source>(source) else {
                continue;
            };
            let extra = Extra::ALL.into_iter().find(|e| e.id() == source.id);
            // The price is that of these parts, so it says nothing of others.
            // One that doesn't run there now is not listed, nor paid for.
            let known = |extra: &Extra| {
                !source.parts.is_empty()
                    && source.parts.iter().all(|part| extra.parts().contains(part))
            };
            if let Some(extra) = extra.filter(known)
                && let Some(units) = amount(&source.units)
                && !offers.iter().any(|(there, _)| *there == extra)
            {
                offers.push((extra, Units(units)));
            }
        }
        Ok(Self {
            unit,
            left: Units(left),
            offers,
        })
    }

    pub fn all(&self) -> impl Iterator<Item = Extra> + '_ {
        self.offers.iter().map(|(extra, _)| *extra)
    }
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty()
    }
    fn price_of(&self, extra: Extra) -> Option<Units> {
        let offer = self.offers.iter().find(|(there, _)| *there == extra);
        offer.map(|(_, units)| *units)
    }
    pub fn has(&self, extra: Extra) -> bool {
        self.price_of(extra).is_some()
    }
    pub fn is_free(&self, extra: Extra) -> bool {
        self.price_of(extra) == Some(Units(0))
    }
    pub fn affords(&self, extra: Extra) -> bool {
        self.price_of(extra).is_some_and(|price| price <= self.left)
    }

    /// In credits, never rounded down: "15", "0.2".
    pub fn price(&self, extra: Extra) -> Option<String> {
        self.price_of(extra)
            .map(|Units(units)| self.credits(units, true))
    }
    /// In credits, never rounded up.
    pub fn left(&self) -> String {
        self.credits(self.left.0, false)
    }

    fn credits(&self, units: u64, up: bool) -> String {
        let (units, unit) = (u128::from(units), u128::from(self.unit));
        let tenths = if up {
            (units * 10).div_ceil(unit)
        } else {
            units * 10 / unit
        };
        let digits = (tenths / 10).to_string();
        let mut whole = String::new();
        for (i, digit) in digits.char_indices() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                whole.push(',');
            }
            whole.push(digit);
        }
        match (whole, tenths % 10) {
            (whole, 0) => whole,
            (whole, tenth) => format!("{whole}.{tenth}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(unit: &str, left: &str, sources: serde_json::Value) -> Result<Offers> {
        let body = serde_json::json!({
            "credit_units": unit, "credits_remaining": left, "sources": sources
        });
        Offers::read(&serde_json::to_vec(&body).unwrap())
    }

    #[test]
    fn prices_are_divided_by_what_the_service_says_and_never_rounded_away() {
        let offers = told(
            "1000",
            "412990",
            serde_json::json!([
                {"id":"products","parts":["product"],"units":"15000"},
                {"id":"papers","parts":["paper"],"units":"150"},
                {"id":"filings","parts":["filing"],"units":"0"}
            ]),
        )
        .unwrap();
        assert_eq!(offers.price(Extra::Products).unwrap(), "15");
        assert_eq!(offers.price(Extra::Papers).unwrap(), "0.2");
        assert!(offers.is_free(Extra::Filings) && !offers.is_free(Extra::Papers));
        assert_eq!(offers.left(), "412.9");
        let rich = told("1000", "1250400000", serde_json::json!([])).unwrap();
        assert_eq!(rich.left(), "1,250,400");
        let other = told(
            "10",
            "149",
            serde_json::json!([{"id":"products","parts":["product"],"units":"150"}]),
        )
        .unwrap();
        assert_eq!(other.price(Extra::Products).unwrap(), "15");
        assert!(!other.affords(Extra::Products));
    }

    #[test]
    fn what_can_not_be_read_is_not_offered() {
        let offers = told(
            "1000",
            "5000",
            serde_json::json!([
                {"id":"products","parts":["product"]},
                {"id":"people","parts":["person"],"units":"-7"},
                {"id":"companies","parts":["organization","web"],"units":"7000"},
                {"id":"weather","parts":["weather"],"units":"1"},
                "papers",
                {"id":"papers","parts":["paper"],"units":"1000"}
            ]),
        )
        .unwrap();
        assert_eq!(offers.all().collect::<Vec<_>>(), [Extra::Papers]);
        for (unit, left) in [("0", "1"), ("", "1"), ("1000", "many"), ("1e3", "1")] {
            assert!(told(unit, left, serde_json::json!([])).is_err());
        }
    }

    fn found(request: Request, part: &str, ids: &[&str]) -> Subject {
        let items: Vec<_> = ids
            .iter()
            .map(|id| {
                serde_json::json!({"id":id,"kind":part,"url":format!("https://{id}.example.org/"),
                "site":{"name":"Shop"},"title":id,"facts":[],"keep":"session"})
            })
            .collect();
        let start = serde_json::json!({"search":"one","expect":[part]});
        let page = serde_json::json!({"part":part,"items":items});
        let body = format!(
            "event: start\ndata: {start}\n\nevent: items\ndata: {page}\n\n\
             event: done\ndata: {{\"cost\":{{}}}}\n\n"
        );
        replay(request, [body.as_bytes()], |_| {}).unwrap()
    }

    #[test]
    fn what_is_added_comes_after_the_free_results_and_only_its_parts_are_asked_for() {
        let mut whole = Request::new("quiet headphones", Mode::Everything);
        whole.depth = Depth::With(Extra::Products);
        let (free, paid) = whole.apart();
        let paid = paid.unwrap();
        assert!(free.depth == Depth::Engine && free.parts.is_empty());
        assert_eq!(
            (paid.mode, &paid.parts[..]),
            (Mode::Everything, &[Kind::Product][..])
        );
        let mut subject = found(free, "web", &["a", "b"]);
        subject.join(found(paid.clone(), "product", &["b", "c"]));
        let ids: Vec<_> = subject
            .hits()
            .iter()
            .map(|h| h.first.item.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "b", "c"]);
        // It has a place of its own, and is no page like the others.
        let sheet = crate::Sheet::new(&subject);
        let names = |pages: &[crate::Page]| -> Vec<String> {
            pages.iter().map(|page| page.title.clone()).collect()
        };
        assert_eq!(names(&sheet.pages), ["a", "b"]);
        assert_eq!(sheet.brought_by, Some(Extra::Products));
        assert_eq!(sheet.brought.len(), 1);
        assert_eq!(sheet.brought[0].page.title, "c");
        // Alone it is what was found.
        let alone = crate::Sheet::new(&found(paid.clone(), "product", &["c"]));
        assert_eq!(names(&alone.pages), ["c"]);
        assert!(alone.brought_by.is_none());
        assert!(!subject.lacks(Extra::Products));
        subject.without(Extra::Products);
        assert!(subject.lacks(Extra::Products));
        let mut plain = whole;
        plain.depth = Depth::Engine;
        assert!(plain.apart().1.is_none());
    }
}
