//! A watch uses the same result identity and the same two page readings as the map.
use crate::{Hit, Money, PageFailure, Pictures, Subject};
use serde::{Deserialize, Serialize};
use url::Url;
use zephium_map::{doc::Role, glance, Doc, DocLimits, PageKey, Wall};
use zephium_map_driver::media;

pub(crate) const LIMITS: DocLimits = DocLimits {
    article_content: true,
    ..DocLimits::SITE_PAGE
};
/// The most things with a price read from one page.
const MAX_NAMED: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriceReading {
    Result,
    ProductPage,
    Guide,
}

impl Hit {
    pub fn fits(&self, refine: &crate::Refine) -> bool {
        let item = &self.first.item;
        if let Some(site) = &refine.site {
            let wanted = site.to_ascii_lowercase();
            let host = item.url.host_str().unwrap_or_default();
            if host != wanted && !host.strip_suffix(&wanted).is_some_and(|s| s.ends_with('.')) {
                return false;
            }
        }
        if let Some(since) = &refine.since {
            let published = item
                .published
                .as_deref()
                .and_then(|s| s.get(..10))
                .and_then(|d| d.parse::<zephium_core::product::Date>().ok());
            if published.is_none() || published < since.parse().ok() {
                return false;
            }
        }
        refine.price_max.as_ref().is_none_or(|max| {
            self.result_price().is_some_and(|price| {
                price.currency == max.currency && at_most(&price.amount, &max.amount)
            })
        })
    }

    pub fn result_price(&self) -> Option<Money> {
        self.price()
            .map(|(price, _)| price.clone())
            .or_else(|| crate::price::shop_price(&self.first.item))
    }

    pub fn page_identity(&self) -> Option<String> {
        Some(
            PageKey::from_url(&self.first.item.url)
                .ok()?
                .page_match()
                .as_str()
                .to_owned(),
        )
    }
}

// Exact comparison for decimal prices, including different scales.
fn at_most(price: &str, limit: &str) -> bool {
    fn parts(n: &str) -> (usize, &str, &str) {
        let (whole, fraction) = n.split_once('.').unwrap_or((n, ""));
        let whole = whole.trim_start_matches('0');
        (whole.len(), whole, fraction.trim_end_matches('0'))
    }
    !price.starts_with('-') && !limit.starts_with('-') && parts(price) <= parts(limit)
}

impl Subject {
    pub fn at_address(&self, address: &str) -> Option<&Hit> {
        self.hits()
            .iter()
            .find(|h| h.first.item.url.as_str() == address)
    }
}

impl Pictures {
    pub async fn watched_price(
        &self,
        url: &Url,
        product: Option<String>,
    ) -> Result<(Money, PriceReading), PageFailure> {
        let expected = url.clone();
        media::read_destination(&self.io, &self.robots, url, LIMITS, move |doc| {
            if doc.page() != &expected {
                return Err(PageFailure::External);
            }
            read_price(doc, product.as_deref())
        })
        .await
    }
}

fn read_price(doc: &Doc, product: Option<&str>) -> Result<(Money, PriceReading), PageFailure> {
    if let Some(wall) = zephium_map::site::access_wall(doc) {
        return Err(wall.into());
    }
    if asks_for_a_person(&doc.head().title)
        || doc
            .nodes()
            .iter()
            .filter(|n| !n.hidden)
            .take(32)
            .any(|n| asks_for_a_person(&n.text))
    {
        return Err(Wall::Challenge.into());
    }
    let Some(product) = product else {
        return own_price(doc)
            .map(|p| (p, PriceReading::ProductPage))
            .ok_or(PageFailure::Missing);
    };
    let wanted = zephium_core::home::normalized(product);
    let mut prices = doc
        .nodes()
        .iter()
        .filter(|n| matches!(n.role, Role::Heading { .. } | Role::ListItem))
        .filter(|n| !n.hidden && n.text.len() <= 600)
        .filter_map(|n| crate::price::named(&n.text, doc.page()))
        .take(MAX_NAMED)
        .filter(|(_, name, _)| zephium_core::home::normalized(name) == wanted)
        .map(|(.., price)| price);
    let one = prices.next().ok_or(PageFailure::Missing)?;
    if prices.any(|p| p != one) {
        return Err(PageFailure::Unreadable);
    }
    Ok((one, PriceReading::Guide))
}

/// What the page itself says that the thing it sells costs.
fn own_price(doc: &Doc) -> Option<Money> {
    let mut price = None;
    for fact in &glance::result(doc).facts {
        let (amount, currency) = match fact {
            glance::Fact::Price { amount, currency } => (amount, currency),
            glance::Fact::PriceRange { low, currency, .. } if price.is_none() => (low, currency),
            _ => continue,
        };
        price = Some(Money {
            amount: amount.as_str().to_owned(),
            currency: currency.as_str().to_owned(),
        });
    }
    price
}

fn asks_for_a_person(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "you’re human",
        "you're human",
        "you are human",
        "not a robot",
        "unusual traffic",
    ]
    .iter()
    .any(|w| text.contains(w))
}

impl Pictures {
    pub async fn allows_watch(&self, url: &Url) -> bool {
        self.robots.allows(&self.io, url).await
    }

    /// Keep a bounded, visible excerpt. A missing or ambiguous status never
    /// counts as evidence that the associated task finished.
    pub async fn watched_text(&self, url: &Url) -> Result<Vec<String>, PageFailure> {
        let expected = url.clone();
        media::read_destination(&self.io, &self.robots, url, LIMITS, move |doc| {
            if doc.page() != &expected {
                return Err(PageFailure::External);
            }
            if let Some(wall) = zephium_map::site::access_wall(doc) {
                return Err(wall.into());
            }
            let mut left = 32768usize;
            let lines: Vec<_> = doc
                .nodes()
                .iter()
                .filter(|n| {
                    !n.hidden
                        && matches!(
                            n.role,
                            Role::Heading { .. }
                                | Role::Paragraph
                                | Role::Text
                                | Role::ListItem
                                | Role::Cell
                        )
                })
                .map(|n| n.text.trim())
                .filter(|s| !s.is_empty() && s.len() <= 1024)
                .take(128)
                .take_while(|s| {
                    left = left.saturating_sub(s.len());
                    left > 0
                })
                .map(String::from)
                .collect();
            if lines.is_empty() {
                return Err(PageFailure::Unreadable);
            }
            Ok(lines)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recorded(html: &str, name: Option<&str>) -> Result<(Money, PriceReading), PageFailure> {
        let url = Url::parse("https://example.com/coffee").unwrap();
        let doc = Doc::from_html(&url, html.as_bytes(), None, LIMITS).unwrap();
        read_price(&doc, name)
    }
    #[test]
    fn archived_links_keep_the_watch_filters_without_private_metadata() {
        let mut request = crate::Request::new("morning press", crate::Mode::Shopping);
        request.parts = vec![crate::Kind::Product];
        request.refine.site = Some("example.com".into());
        let saved = serde_json::json!({"v":2,"mode":"shopping","request":request,
            "records":[{"Link":{"title":"Press","url":"https://otherexample.com/b"}}]});
        let restored = Subject::restore(&request.query, &saved.to_string()).unwrap();
        assert_eq!(restored.request(), &request);
        assert!(!restored.hits()[0].fits(&request.refine));
        assert!(at_most("0099.90", "99.9"));
        assert!(!at_most("100.01", "100"));
    }

    #[test]
    fn prices_follow_the_named_item_and_stop_at_a_challenge() {
        let name = Some("Morning Press");
        let before = "<h2>Best overall: Morning Press ($299.95)</h2>";
        let after = "<ol><li>Travel Press $19</li><li>Morning Press – $239</li></ol>";
        let (price, method) = recorded(before, name).unwrap();
        assert_eq!(
            (price.amount.as_str(), price.currency.as_str(), method),
            ("299.95", "USD", PriceReading::Guide)
        );
        assert_eq!(recorded(after, name).unwrap().0.amount, "239");
        assert!(recorded(after, Some("Evening Press")).is_err());
        assert_eq!(
            recorded(
                "<h2>Morning Press $199</h2><h2>Morning Press $299</h2>",
                name
            ),
            Err(PageFailure::Unreadable)
        );
        let meta = r#"<script type="application/ld+json">{"@type":"Product","offers":{"price":"105.95","priceCurrency":"USD"}}</script>"#;
        assert_eq!(recorded(meta, None).unwrap().0.amount, "105.95");
        assert_eq!(
            recorded(&format!("{meta}<h1>Verify you're human</h1>"), None),
            Err(PageFailure::Challenge)
        );
    }
}
