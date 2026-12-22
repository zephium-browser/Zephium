use super::{conversion::number, link, text, Url, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub name: String,
    pub pictures: Vec<Url>,
    pub offers: Vec<Offer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub shop: String,
    pub price: String,
    pub url: Url,
}

pub(super) fn read(row: &Value) -> Option<Product> {
    let price = text(row, "price", 64)?;
    let currency = [
        "$", "€", "£", "¥", "₹", "₩", "US$", "CA$", "A$", "USD", "EUR", "GBP", "JPY", "CAD", "AUD",
        "CHF", "INR", "KRW", "PLN", "zł", "CZK", "Kč",
    ];
    if !currency.into_iter().any(|unit| {
        price
            .strip_prefix(unit)
            .or_else(|| price.strip_suffix(unit))
            .is_some_and(|s| {
                let amount = s.trim();
                amount.starts_with(|c: char| c.is_ascii_digit()) && number(amount)
            })
    }) {
        return None;
    }
    let offer = Offer {
        shop: text(row, "shop", 160)?,
        price,
        url: super::action(row)?,
    };
    Some(Product {
        name: text(row, "name", 256)?,
        pictures: link(row, "picture").into_iter().collect(),
        offers: vec![offer],
    })
}
