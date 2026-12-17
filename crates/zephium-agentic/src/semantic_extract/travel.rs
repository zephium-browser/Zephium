//! Row-local travel facts from the same delivered read as the name.
use super::*;
use crate::{SemanticReadField, SemanticRole};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Fact {
    pub value: String,
    pub verbatim: Option<String>,
    pub sources: Vec<String>,
}

impl Fact {
    fn new(value: impl Into<String>, source: SemanticReadFragment<'_>) -> Self {
        Self {
            value: value.into(),
            verbatim: source.verbatim_text().map(str::to_owned),
            sources: vec![source.id().model_token()],
        }
    }
}

pub(super) type Facts = BTreeMap<&'static str, Option<Fact>>;

fn labelled_values<'a, 'r>(
    row: &'r [SemanticReadFragment<'a>],
    label: &'r str,
) -> impl Iterator<Item = SemanticReadFragment<'a>> + 'r
where
    'a: 'r,
{
    row.iter()
        .filter(move |f| {
            f.field() == SemanticReadField::AccessibleName && f.verbatim_text() == Some(label)
        })
        .filter_map(|name| {
            row.iter().copied().find(|f| {
                f.provenance().reference() == name.provenance().reference()
                    && f.field() == SemanticReadField::VisibleText
                    && f.verbatim_text().is_some()
            })
        })
}

fn labelled<'a>(row: &[SemanticReadFragment<'a>], label: &str) -> Option<SemanticReadFragment<'a>> {
    let mut values = labelled_values(row, label);
    let first = values.next()?;
    values
        .all(|other| other.verbatim_text() == first.verbatim_text())
        .then_some(first)
}

type Quote<'a> = (SemanticReadFragment<'a>, &'a str);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PriceKind {
    Earlier,
    Member,
    Subtotal,
    Nightly,
    Plain,
    Displayed,
    Total,
}

struct Offers<'a> {
    current: Option<Quote<'a>>,
    earlier: Option<Quote<'a>>,
    member: Option<Quote<'a>>,
    condition: Option<SemanticReadFragment<'a>>,
}

fn amount_key(value: &str) -> String {
    let digits = |c: char| c.is_ascii_digit();
    if let (Some(first), Some(last)) = (value.find(digits), value.rfind(digits)) {
        if let Some(number) = crate::semantic_money::canonical_amount(&value[first..=last]) {
            let marker = format!("{}{}", value[..first].trim(), value[last + 1..].trim());
            let code = match crate::semantic_money::sign_currencies(&marker) {
                [only] => *only,
                _ => &marker,
            };
            return format!("{code} {number}");
        }
    }
    value.split_whitespace().collect()
}

fn card_offers<'a>(row: &[SemanticReadFragment<'a>]) -> Offers<'a> {
    use PriceKind::*;
    let displayed = labelled(row, "Displayed price");
    let mut quotes = Vec::new();
    let mut member_notice = None;
    let mut extra_fees = false;
    for &f in row {
        if !matches!(
            f.field(),
            SemanticReadField::VisibleText | SemanticReadField::AccessibleName
        ) {
            continue;
        }
        let Some(text) = f.verbatim_text() else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        let amounts = crate::semantic_money::currency_amounts(text);
        if amounts.is_empty() && lower.contains("members-only price") {
            member_notice = Some(f);
        }
        extra_fees |= amounts.is_empty()
            && (lower.contains("excludes taxes") || lower.contains("taxes and fees not included"))
            || lower.trim_start().starts_with('+')
                && (lower.contains("tax") || lower.contains("fee"));
        let mut rest = text;
        for (index, &amount) in amounts.iter().enumerate() {
            let Some((before, after)) = rest.split_once(amount) else {
                break;
            };
            rest = after;
            let prefix = before.trim_end_matches([' ', ':']).to_ascii_lowercase();
            let suffix = after.trim_start().to_ascii_lowercase();
            let kind = if ["earlier price", "original price", "before discount", "was"]
                .iter()
                .any(|label| prefix.ends_with(label))
            {
                Earlier
            } else if [
                "member price",
                "members-only price",
                "members only",
                "member rate",
            ]
            .iter()
            .any(|label| prefix.ends_with(label))
                || suffix.starts_with("sign in for this")
                || suffix.starts_with("(members only)")
            {
                Member
            } else if prefix.ends_with("subtotal")
                || suffix.starts_with("before tax")
                || suffix.starts_with("excludes taxes")
                || suffix.starts_with("taxes and fees not included")
                || prefix.ends_with('+')
            {
                Subtotal
            } else if suffix.starts_with("per night")
                || suffix.starts_with("/night")
                || suffix.starts_with("/ night")
                || prefix.ends_with("nightly rate")
            {
                Nightly
            } else if suffix.starts_with("total")
                || prefix.ends_with("total")
                || suffix.starts_with("includes taxes and fees")
            {
                Total
            } else if displayed == Some(f) || (index > 0 && lower.contains("earlier price:")) {
                Displayed
            } else {
                Plain
            };
            quotes.push((kind, (f, amount)));
        }
    }
    // A numeric leaf and its enclosing label describe the same offer.
    let excluded: std::collections::BTreeSet<_> = quotes
        .iter()
        .filter(|(k, _)| matches!(k, Earlier | Member | Subtotal))
        .map(|(_, (_, v))| amount_key(v))
        .collect();
    let nightly: std::collections::BTreeSet<_> = quotes
        .iter()
        .filter(|(k, _)| *k == Nightly)
        .map(|(_, (_, v))| amount_key(v))
        .collect();
    let pick = |kind, unrestricted: bool| {
        let mut found = quotes
            .iter()
            .filter(|(k, (_, v))| {
                *k == kind
                    && (!unrestricted
                        || (!excluded.contains(&amount_key(v))
                            && (kind == Nightly || !nightly.contains(&amount_key(v)))))
            })
            .map(|(_, q)| *q);
        let first = found.next()?;
        Some(found.try_fold(first, |best, next| {
            (amount_key(best.1) == amount_key(next.1)).then_some(
                if next.0.verbatim_text()?.len() < best.0.verbatim_text()?.len() {
                    next
                } else {
                    best
                },
            )
        }))
    };
    let current = [Total, Displayed, Plain, Nightly]
        .into_iter()
        .find_map(|k| pick(k, true))
        .flatten();
    let explicit_member = pick(Member, false);
    let condition = member_notice.filter(|_| explicit_member.is_none());
    Offers {
        current: current.filter(|_| condition.is_none() && !extra_fees),
        earlier: pick(Earlier, false).flatten(),
        member: explicit_member.flatten().or(condition.and(current)),
        condition,
    }
}

fn property_link(
    link: SemanticReadFragment<'_>,
    row: &[SemanticReadFragment<'_>],
    title: Option<&str>,
) -> bool {
    if link.field() != SemanticReadField::LinkDestination {
        return false;
    }
    let Some(url) = link
        .content()
        .text()
        .and_then(|s| url::Url::parse(s.as_str()).ok())
    else {
        return false;
    };
    url.origin() == link.provenance().origin().as_url().origin()
        && (url.path().starts_with("/hotel/")
            || title.is_some_and(|title| {
                row.iter().any(|f| {
                    f.provenance().reference() == link.provenance().reference()
                        && f.verbatim_text()
                            .is_some_and(|name| booking_property_name(name) == title)
                })
            }))
}

/// A Booking property name with the link's trailing control annotation removed.
pub fn booking_property_name(name: &str) -> &str {
    let title = name.trim();
    let bare = title.trim_end_matches([')', '.']).trim_end();
    let suffixes = [
        "opens in new window",
        "opens in a new window",
        "opens in new tab",
        "opens in a new tab",
    ];
    let mut cleaned = title;
    for suffix in suffixes {
        if let Some((prefix, label)) = bare
            .len()
            .checked_sub(suffix.len())
            .and_then(|at| bare.split_at_checked(at))
        {
            if label.eq_ignore_ascii_case(suffix)
                && (prefix.is_empty() || prefix.ends_with([' ', ',', '(']))
            {
                cleaned = prefix.trim_end_matches([' ', ',', '(', '·', '–']);
                break;
            }
        }
    }
    cleaned
        .strip_suffix(", Property")
        .unwrap_or(cleaned)
        .trim_end()
}

fn card_title<'a>(row: &[SemanticReadFragment<'a>]) -> Option<SemanticReadFragment<'a>> {
    if let Some(title) = labelled(row, "Property title") {
        return Some(title);
    }
    let named = row.iter().copied().filter(|f| {
        matches!(
            f.field(),
            SemanticReadField::VisibleText | SemanticReadField::AccessibleName
        ) && f.verbatim_text().is_some_and(|s| !s.trim().is_empty())
    });
    named
        .filter_map(|f| {
            let rank = match f.role() {
                SemanticRole::Link
                    if f.verbatim_text()
                        .is_some_and(|s| booking_property_name(s) != s) =>
                {
                    0
                }
                SemanticRole::Heading => 1,
                SemanticRole::Link
                    if row.iter().any(|url| {
                        url.provenance().reference() == f.provenance().reference()
                            && property_link(*url, row, None)
                    }) =>
                {
                    2
                }
                _ => return None,
            };
            Some(((rank, f.field() != SemanticReadField::VisibleText), f))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, f)| f)
}

/// A mapper may propose only its shortlist. Join those proposals to the delivered
/// property cards and copy missing base rows through ordinary extraction admission.
pub(super) fn complete_booking_rows(
    fields: &[SemanticExtractionFieldSchema],
    read: &SemanticReadResult<'_>,
    items: Vec<RawRow>,
) -> Vec<Result<RawRow, SemanticRowDrop>> {
    let display = fields.iter().find(|f| {
        matches!(f.name(), "price" | "displayed_price")
            && f.kind() == SemanticExtractionValueKind::Text
    });
    let Some(display) = display.filter(|_| fields.first().is_some_and(|f| f.name() == "name"))
    else {
        return items.into_iter().map(Ok).collect();
    };
    let current = |f: SemanticReadFragment<'_>| {
        let p = f.provenance();
        p.frame().frame() == crate::FrameId::MAIN
            && p.observation() == read.observation()
            && p.observation_generation() == read.observation_generation()
            && p.sensitivity() == SemanticSensitivity::Public
            && p.fields_complete()
    };
    if read.property_cards.is_empty() {
        return items.into_iter().map(Ok).collect();
    }
    let mut cards: BTreeMap<_, Vec<_>> = read
        .property_cards
        .iter()
        .map(|root| (*root, Vec::new()))
        .collect();
    for &f in read.fragments().iter().filter(|f| current(**f)) {
        if let Some(row) = f.record_root().and_then(|root| cards.get_mut(&root)) {
            row.push(f);
        }
    }
    let mut proposed = BTreeMap::<_, Vec<RawRow>>::new();
    let mut rest = Vec::new();
    for item in items {
        let root = item
            .fields
            .iter()
            .find(|f| f.name == "name")
            .and_then(|f| match &f.value {
                RawValue::Text { sources, .. } => sources.first(),
                _ => None,
            })
            .and_then(|s| SemanticReadFragmentId::parse_model_token(s))
            .and_then(|id| read.fragment(id))
            .filter(|f| current(*f))
            .and_then(|f| f.record_root());
        if let Some(root) = root.filter(|root| cards.contains_key(root)) {
            proposed.entry(root).or_default().push(item);
        } else {
            rest.push(Err(SemanticRowDrop::CardBoundary));
        }
    }
    let mut result = Vec::new();
    for root in &read.property_cards {
        let row = &cards[root];
        if row.is_empty() {
            result.push(Err(SemanticRowDrop::ReadLimit));
            continue;
        }
        let mut mapped = proposed.remove(root).unwrap_or_default().into_iter();
        let mut item = mapped.next().unwrap_or(RawRow { fields: Vec::new() });
        let offers = card_offers(row);
        let price = offers.current;
        // Every price representation must describe the selected offer.
        item.fields.retain(|field| {
            if field.name == display.name() { return false; }
            if field.name == "price" {
                return matches!(&field.value, RawValue::Money {amount, currency, sources}
                    if price.is_some_and(|(fragment, value)| sources.contains(&fragment.id().model_token())
                        && crate::semantic_money::supports_money(value, amount, currency)));
            }
            true
        });
        let mut put = |name: &str, value, fragment: SemanticReadFragment<'_>| {
            item.fields.retain(|f| f.name != name);
            item.fields.push(RawField {
                name: name.into(),
                value: RawValue::Text {
                    value,
                    sources: vec![fragment.id().model_token()],
                },
            });
        };
        let title = card_title(row);
        if let Some(title) = title {
            let exact = title.verbatim_text().unwrap_or_default();
            let name = booking_property_name(exact);
            if !name.is_empty() {
                let cleaned = (name != exact && name.chars().count() >= 3).then(|| name.to_owned());
                put("name", cleaned, title);
            }
        }
        if let Some((price, amount)) = price {
            put(display.name(), Some(amount.into()), price);
        }
        if let Some(url_field) = fields
            .iter()
            .find(|f| f.kind() == SemanticExtractionValueKind::Url && !f.document_address())
        {
            let mut links = row.iter().copied().filter(|f| {
                property_link(
                    *f,
                    row,
                    title
                        .and_then(|t| t.verbatim_text())
                        .map(booking_property_name),
                )
            });
            if let Some(link) = links.next() {
                if links.all(|other| other.content() == link.content()) {
                    item.fields.retain(|f| f.name != url_field.name());
                    item.fields.push(RawField {
                        name: url_field.name().into(),
                        value: RawValue::Url {
                            value: None,
                            sources: vec![link.id().model_token()],
                        },
                    });
                }
            }
        }
        let candidate = if !item.fields.iter().any(|f| f.name == "name") {
            Err(SemanticRowDrop::MissingName)
        } else if price.is_none() && (display.required() || offers.member.is_none()) {
            Err(SemanticRowDrop::MissingPrice)
        } else {
            item.fields
                .sort_by_key(|f| fields.iter().position(|field| field.name() == f.name));
            Ok(item)
        };
        result.push(candidate);
        result.extend(mapped.map(|_| Err(SemanticRowDrop::DuplicateCard)));
    }
    result.extend(rest);
    result
}

fn structured_product_offer<'a>(
    page: &[SemanticReadFragment<'a>],
    name: &str,
) -> Option<(&'static str, SemanticReadFragment<'a>, &'a str, bool)> {
    let mut matched = None;
    for fragment in labelled_values(page, "Page facts") {
        for item in fragment.verbatim_text()?.split(" ;; ") {
            let mut fields = item.split(" | ");
            if fields.next()?.strip_prefix("product: ") != Some(name) {
                continue;
            }
            let Some(price) = fields.find_map(|s| s.strip_prefix("price: ")) else {
                continue;
            };
            let Some(amount) = crate::semantic_money::single_currency_amount(price) else {
                continue;
            };
            let from = price.starts_with("from ");
            if matched.is_some_and(|(_, _, prior, basis)| {
                amount_key(prior) != amount_key(amount) || from != basis
            }) {
                return None;
            }
            matched = Some(("Page facts", fragment, amount, from));
        }
    }
    matched
}

fn product_facts<'a>(page: &[SemanticReadFragment<'a>], name: &str) -> Facts {
    let mut facts = Facts::new();
    if labelled(page, "Product title").and_then(|f| f.verbatim_text()) != Some(name) {
        return facts;
    }
    for field in [
        "availability",
        "offer_basis",
        "price",
        "displayed_price",
        "current_price",
        "cost",
        "amount",
    ] {
        facts.insert(field, None);
    }
    let quote = ["Product offer", "Other seller offer"]
        .into_iter()
        .find_map(|label| {
            let mut selected = None;
            for fragment in labelled_values(page, label) {
                let text = fragment.verbatim_text()?;
                let lower = text.to_ascii_lowercase();
                if [
                    "earlier price:",
                    "list price:",
                    "/mo",
                    "per month",
                    "installment",
                ]
                .iter()
                .any(|marker| lower.contains(marker))
                {
                    continue;
                }
                let Some(amount) = crate::semantic_money::single_currency_amount(text) else {
                    continue;
                };
                let from = lower
                    .split(|c: char| !c.is_alphabetic())
                    .any(|word| word == "from");
                if let Some((_, _, previous, was_from)) = selected {
                    if amount_key(previous) != amount_key(amount) {
                        if label == "Other seller offer" {
                            continue;
                        }
                        return None;
                    }
                    if was_from {
                        continue;
                    }
                }
                selected = Some((label, fragment, amount, from));
            }
            selected
        })
        .or_else(|| structured_product_offer(page, name));
    if let Some((label, fragment, amount, from)) = quote {
        for field in [
            "price",
            "displayed_price",
            "current_price",
            "cost",
            "amount",
        ] {
            facts.insert(
                field,
                Some(Fact {
                    verbatim: Some(amount.to_owned()),
                    ..Fact::new(amount, fragment)
                }),
            );
        }
        let basis = match (label == "Other seller offer", from) {
            (true, true) => "other sellers from",
            (true, false) => "other seller",
            (false, true) => "starting price",
            (false, false) => "current offer",
        };
        facts.insert("offer_basis", Some(Fact::new(basis, fragment)));
    } else {
        let mut availability = labelled(page, "Product availability");
        for fragment in labelled_values(page, "Product availability") {
            let Some(text) = fragment.verbatim_text() else {
                continue;
            };
            let lower = text.to_ascii_lowercase();
            if [
                "cannot",
                "can't",
                "unable",
                "unavailable",
                "out of stock",
                "not available",
                "not deliver",
                "not ship",
                "doesn’t ship",
                "doesn't ship",
                "no featured offers",
            ]
            .iter()
            .any(|s| lower.contains(s))
            {
                availability = Some(fragment);
                break;
            }
        }
        if let Some(fragment) = availability {
            facts.insert(
                "availability",
                fragment
                    .verbatim_text()
                    .map(|text| Fact::new(text, fragment)),
            );
        }
    }
    facts
}

pub(super) fn facts<'a>(
    read: &SemanticReadResult<'a>,
    identity: SemanticReadFragment<'a>,
) -> Facts {
    let mut facts = Facts::new();
    let source = identity.provenance();
    let Some(host) = source.origin().as_url().domain() else {
        return facts;
    };
    let public = || {
        read.fragments().iter().copied().filter(|f| {
            let p = f.provenance();
            p.frame() == source.frame()
                && p.observation() == source.observation()
                && p.snapshot() == source.snapshot()
                && p.sensitivity() == SemanticSensitivity::Public
                && p.fields_complete()
        })
    };
    let row: Vec<_> = public()
        .filter(|f| {
            f.provenance().reference() == source.reference()
                || identity.record_root().is_some() && identity.record_root() == f.record_root()
        })
        .collect();
    if (host == "amazon.com" || host.ends_with(".amazon.com"))
        && source.frame().frame() == crate::FrameId::MAIN
        && identity.record_root().is_none()
    {
        if let Some(name) = identity.verbatim_text() {
            facts.extend(product_facts(
                &public()
                    .filter(|f| f.record_root().is_none())
                    .collect::<Vec<_>>(),
                name,
            ));
        }
    }
    let legs = outbound(&row, identity, public());
    if legs.is_some() || host == "google.com" || host.ends_with(".google.com") {
        facts.insert("legs", legs);
    }
    if host != "booking.com"
        && !host.ends_with(".booking.com")
        && !(source.frame().frame() == crate::FrameId::MAIN
            && identity
                .record_root()
                .is_some_and(|root| read.property_cards.contains(&root)))
    {
        return facts;
    }
    let labelled = |label: &str| labelled(&row, label);
    let visible: Vec<_> = row
        .iter()
        .copied()
        .filter(|f| f.field() == SemanticReadField::VisibleText)
        .collect();
    let offers = card_offers(&row);
    let price = offers.current;
    facts.insert(
        "before_discount",
        offers.earlier.map(|(f, value)| Fact::new(value, f)),
    );
    facts.insert(
        "members_only",
        offers.member.map(|(f, value)| {
            let mut fact = Fact::new(value, f);
            if let Some(condition) = offers.condition {
                fact.sources.push(condition.id().model_token());
            }
            fact
        }),
    );
    for name in ["price", "displayed_price"] {
        facts.insert(
            name,
            price.map(|(fragment, value)| Fact {
                verbatim: Some(value.to_owned()),
                ..Fact::new(value, fragment)
            }),
        );
    }
    facts.insert(
        "currency",
        offers
            .current
            .or(offers.member)
            .and_then(|(fragment, value)| {
                let marker = value.trim_matches(|c: char| {
                    c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '.')
                });
                let currency = match crate::semantic_money::sign_currencies(marker) {
                    [only] => *only,
                    [] if crate::semantic_money::valid_currency(marker) => marker,
                    _ => return None,
                };
                Some(Fact::new(currency, fragment))
            }),
    );
    let amount = price.map(|(_, amount)| amount);
    let offer = price.or(offers.member);
    let price = offer.map(|(fragment, _)| fragment);
    let duration = labelled("Stay duration").or_else(|| {
        let index = visible.iter().position(|f| Some(*f) == price)?;
        let mut adjacent = index
            .checked_sub(1)
            .into_iter()
            .chain([index + 1])
            .filter_map(|i| visible.get(i).copied())
            .filter(|f| f.verbatim_text().is_some_and(duration_line));
        let single = adjacent.next()?;
        adjacent.next().is_none().then_some(single)
    });
    let mut basis = basis(offer, duration);
    if let Some(fact) = &mut basis {
        if !fact.value.contains("taxes and fees included") {
            if let Some(tax) = visible.iter().find(|f| {
                f.verbatim_text()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Includes taxes and fees"))
            }) {
                fact.value.push_str(", taxes and fees included");
                fact.sources.push(tax.id().model_token());
                fact.verbatim = None;
            }
        }
    }
    facts.insert(
        "nightly_rate",
        basis.as_ref().and_then(|basis| {
            let value = nightly_rate(amount?, &basis.value)?;
            Some(Fact {
                value,
                verbatim: None,
                sources: basis.sources.clone(),
            })
        }),
    );
    facts.insert("price_basis", basis);
    let place = visible.iter().find_map(|&f| {
        let (kind, area) = f.verbatim_text()?.split_once(" · ")?;
        let known_kind = matches!(
            kind.trim().to_ascii_lowercase().as_str(),
            "hostel"
                | "hotel"
                | "aparthotel"
                | "apartment"
                | "guest house"
                | "bed and breakfast"
                | "resort"
        );
        (known_kind && !area.is_empty() && !area.contains(" · ")).then_some((kind, area, f))
    });
    for (field, label) in [
        ("property_type", "Property type"),
        ("area", "Property area"),
    ] {
        let value = labelled(label)
            .and_then(|f| Some(Fact::new(f.verbatim_text()?, f)))
            .or_else(|| {
                place.map(|(kind, area, f)| Fact::new(if field == "area" { area } else { kind }, f))
            });
        facts.insert(field, value);
    }
    let badge = labelled("Guest review score").or_else(|| {
        visible.iter().copied().find(|f| {
            f.verbatim_text().is_some_and(|text| {
                text.to_ascii_lowercase().contains("review")
                    && (text.contains("/10") || text.to_ascii_lowercase().starts_with("scored "))
            })
        })
    });
    facts.insert(
        "guest_rating",
        badge.and_then(|f| Some(Fact::new(rating(f.verbatim_text()?)?, f))),
    );
    for (alias, key) in [("rating", "guest_rating"), ("kind", "property_type")] {
        facts.insert(alias, facts.get(key).cloned().flatten());
    }
    facts
}

fn nightly_rate(amount: &str, basis: &str) -> Option<String> {
    let basis = basis.split(',').next()?;
    let nights: u128 = if basis == "per night" {
        1
    } else {
        let (count, unit) = basis.strip_prefix("total for ")?.split_once(' ')?;
        if !matches!(unit, "night" | "nights") {
            return None;
        }
        count.parse().ok()?
    };
    let digit = |c: char| c.is_ascii_digit();
    let start = amount.find(digit)?;
    let end = amount.rfind(digit)? + 1;
    let number = crate::semantic_money::canonical_amount(&amount[start..end])?;
    let (whole, fraction) = number.split_once('.').unwrap_or((&number, ""));
    if nights == 0 || fraction.len() > 2 {
        return None;
    }
    let cents = whole.parse::<u128>().ok()? * 100
        + fraction.parse::<u128>().unwrap_or(0) * if fraction.len() == 1 { 10 } else { 1 };
    let average = (cents + nights / 2) / nights;
    let value = if average.is_multiple_of(100) {
        (average / 100).to_string()
    } else {
        format!("{}.{:02}", average / 100, average % 100)
    };
    let prefix = &amount[..start];
    let prefix = if prefix.chars().any(char::is_alphabetic) {
        prefix
    } else {
        prefix.trim_end()
    };
    Some(format!("{prefix}{value}{} per night", &amount[end..]))
}

fn duration_line(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if matches!(lower.trim(), "per night" | "total" | "nightly") {
        return true;
    }
    let words: Vec<_> = lower.split_whitespace().collect();
    if let ["total", "for", count, "night" | "nights"] | ["for", count, "night" | "nights"] =
        words.as_slice()
    {
        return count.parse::<u16>().is_ok_and(|n| n > 0);
    }
    let [n, unit, people, adults] = words.as_slice() else {
        return false;
    };
    n.parse::<u16>().is_ok()
        && matches!(*unit, "night," | "nights,")
        && people.parse::<u16>().is_ok()
        && matches!(*adults, "adult" | "adults")
}

fn basis(price: Option<Quote<'_>>, duration: Option<SemanticReadFragment<'_>>) -> Option<Fact> {
    let (price, amount) = price?;
    let text = price.verbatim_text()?;
    let amounts = crate::semantic_money::currency_amounts(text);
    let mut words = text.to_ascii_lowercase();
    if amounts.len() > 1 {
        let (before, after) = text.split_once(amount)?;
        let end = amounts.iter().find(|other| after.contains(**other));
        let suffix = end
            .and_then(|next| after.split_once(next))
            .map_or(after, |(left, _)| left);
        let prefix = before
            .trim_end_matches([' ', ':'])
            .split_whitespace()
            .next_back()
            .unwrap_or("");
        words = format!("{prefix} {suffix}").to_ascii_lowercase();
        let occupancy: Vec<_> = text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .collect();
        for group in occupancy.windows(4) {
            if let [count, "night" | "nights", people, "adult" | "adults"] = group {
                if count.parse::<u16>().is_ok() && people.parse::<u16>().is_ok() {
                    words.push_str(&format!(" {count} nights"));
                }
            }
        }
    }
    let duration_words = duration
        .and_then(|f| f.verbatim_text())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let nightly = |s: &str| {
        ["per night", "/night", "/ night", "nightly"]
            .iter()
            .any(|label| s.contains(label))
    };
    let total = words
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w == "total");
    let mut fact = Fact::new(String::new(), price);
    if let Some(duration) = duration {
        fact.sources.push(duration.id().model_token());
    }
    if nightly(&words) || nightly(&duration_words) {
        if total || duration_words.split_whitespace().any(|w| w == "total") {
            return None;
        }
        fact.value = "per night".into();
    } else {
        let words = format!("{duration_words} {words}");
        let mut previous = "";
        let mut nights = None;
        for word in words.split_whitespace() {
            if matches!(
                word.trim_matches(|c: char| !c.is_alphabetic()),
                "night" | "nights"
            ) {
                if let Ok(n) = previous.parse::<u16>() {
                    if n == 0 || nights.replace(n).is_some_and(|prior| prior != n) {
                        return None;
                    }
                }
            }
            previous = word;
        }
        fact.value = match nights {
            Some(1) => "total for 1 night".into(),
            Some(n) => format!("total for {n} nights"),
            None if total || duration_words.split_whitespace().any(|w| w == "total") => {
                "total".into()
            }
            None => return None,
        };
    }
    if words.contains("includes taxes and fees")
        || duration_words.contains("includes taxes and fees")
    {
        fact.value.push_str(", taxes and fees included");
    }
    fact.verbatim = [Some(price), duration]
        .into_iter()
        .flatten()
        .filter_map(|f| f.verbatim_text())
        .find(|s| s.eq_ignore_ascii_case(&fact.value))
        .map(str::to_owned);
    Some(fact)
}

fn rating(text: &str) -> Option<String> {
    let (text, parenthesized) = match text
        .trim()
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('('))
    {
        Some((score, reviews)) if score.trim_end().ends_with("/10") => (
            score,
            Some(reviews.trim().replace(',', "").parse::<u32>().ok()?),
        ),
        _ => (text, None),
    };
    let words: Vec<_> = text.split_whitespace().collect();
    let mut scores = words.iter().enumerate().filter_map(|(i, word)| {
        if words
            .get(i + 1)
            .is_some_and(|next| next.to_ascii_lowercase().starts_with("review"))
        {
            return None;
        }
        if i >= 2 && words[i - 2..i] == ["out", "of"] && *word == "10" {
            return None;
        }
        let number = word
            .trim_matches(['(', ')', ':'])
            .trim_end_matches("/10")
            .replace(',', ".");
        if !number.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
            return None;
        }
        number
            .parse::<f32>()
            .ok()
            .filter(|n| (1.0..=10.0).contains(n))
            .map(|_| number)
    });
    let score = scores.next()?;
    if scores.any(|other| other != score) {
        return None;
    }
    let count = words.windows(2).find_map(|w| {
        w[1].to_ascii_lowercase()
            .starts_with("review")
            .then(|| {
                w[0].trim_start_matches('(')
                    .replace(',', "")
                    .parse::<u32>()
                    .ok()
            })
            .flatten()
    });
    Some(match count.or(parenthesized) {
        Some(n) => format!("{score}/10 ({n})"),
        None => format!("{score}/10"),
    })
}

fn outbound<'a>(
    row: &[SemanticReadFragment<'a>],
    identity: SemanticReadFragment<'a>,
    page: impl Iterator<Item = SemanticReadFragment<'a>>,
) -> Option<Fact> {
    let direction = page
        .filter(|f| {
            f.role() == SemanticRole::Heading
                && f.region() == identity.region()
                && f.id() < identity.id()
        })
        .filter_map(|f| {
            let text = f.verbatim_text()?.to_ascii_lowercase();
            [
                "departing flights",
                "outbound flights",
                "returning flights",
                "return flights",
            ]
            .iter()
            .find(|label| text.contains(**label))
            .map(|label| (f, *label))
        })
        .last()?;
    if direction.1.starts_with("return") {
        return None;
    }
    let mut fare = None;
    let mut schedule = None;
    let mut single_times = Vec::new();
    for &fragment in row {
        let Some(text) = fragment.verbatim_text() else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        if lower.contains("returning flight")
            || lower.contains("return flight")
            || lower.contains("inbound")
        {
            return None;
        }
        let times: Vec<_> = text
            .split(|c: char| !c.is_ascii_digit() && c != ':')
            .filter(|w| {
                w.split_once(':').is_some_and(|(h, m)| {
                    !h.is_empty()
                        && h.len() <= 2
                        && h.parse::<u8>().is_ok_and(|v| v < 24)
                        && m.len() == 2
                        && m.parse::<u8>().is_ok_and(|v| v < 60)
                })
            })
            .collect();
        match times.as_slice() {
            [] => {}
            [one] => {
                if single_times.last().is_none_or(|(time, _)| time != one) {
                    single_times.push((*one, fragment));
                }
            }
            [start, end]
                if schedule
                    .as_ref()
                    .is_none_or(|(s, e, _)| (s, e) == (start, end)) =>
            {
                schedule = Some((*start, *end, fragment));
            }
            _ => return None,
        }
        if lower.contains("round trip") || lower.contains("round-trip") {
            fare = Some(fragment);
        }
    }
    let mut fact = Fact::new("outbound only", fare?);
    fact.sources.push(direction.0.id().model_token());
    match (schedule, single_times.as_slice()) {
        (Some((start, end, pair)), singles)
            if singles.len() <= 2
                && singles
                    .iter()
                    .all(|(time, _)| *time == start || *time == end) =>
        {
            fact.sources.push(pair.id().model_token())
        }
        (None, [(_, start), (_, end)]) => fact
            .sources
            .extend([start.id().model_token(), end.id().model_token()]),
        _ => return None,
    }
    fact.sources.sort();
    fact.sources.dedup();
    fact.verbatim = None;
    Some(fact)
}
