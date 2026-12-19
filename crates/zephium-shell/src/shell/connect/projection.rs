use super::*;
use search::{Face, Figure, Found, Picture, Topic};
use zephium_search::{Fact, Kind, Role, Subject, Value};

pub(in crate::shell) fn value(fact: &Fact) -> String {
    let mut value = match &fact.value {
        Value::Text(t) => t.clone(),
        Value::Money(m) => format!("{} {}", m.amount, m.currency),
        Value::Number(n) => n.to_string(),
        Value::Flag(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Series { points } => points
            .last()
            .map(|(day, v)| format!("{v} · {day}"))
            .unwrap_or_default(),
    };
    if let Some(unit) = &fact.unit {
        value.push(' ');
        value.push_str(unit);
    }
    value
}
pub(super) fn figures<'a>(facts: impl Iterator<Item = &'a Fact>) -> Vec<Figure> {
    facts
        .filter(|f| f.source.is_some())
        .take(4)
        .map(|f| (f.name.clone().into(), value(f).into()))
        .collect()
}
pub(super) fn found(subject: &Subject) -> Vec<Found> {
    let mut rows = Vec::new();
    let mut offers = HashMap::<&str, Vec<Figure>>::new();
    for h in subject
        .hits()
        .iter()
        .filter(|h| h.first.item.kind == Kind::Offer)
    {
        let i = &h.first.item;
        if let Some(price) = i.facts.iter().find(|f| f.name == "Price") {
            for id in &i.about {
                offers
                    .entry(id)
                    .or_default()
                    .push((i.site.name.clone().into(), value(price).into()));
            }
        }
    }
    for (index, hit) in subject.hits().iter().take(120).enumerate() {
        let item = &hit.first.item;
        let title: SharedString = item.title.clone().into();
        let text: SharedString = hit
            .records()
            .filter_map(|r| r.item.text.as_deref())
            .last()
            .unwrap_or_default()
            .chars()
            .take(650)
            .collect::<String>()
            .into();
        let facts = || hit.records().flat_map(|r| &r.item.facts);
        let fact = |name: &str| facts().find(|f| f.name.eq_ignore_ascii_case(name));
        let field = |name: &str| fact(name).map(value).unwrap_or_default();
        let pic = item.picture.as_ref().map(|pic| Picture {
            image: None,
            width: pic.width.unwrap_or(320),
            height: pic.height.unwrap_or(200),
        });
        let picture = || {
            pic.clone().unwrap_or(Picture {
                image: None,
                width: 320,
                height: 200,
            })
        };
        let mut topic = None;
        let face = match item.kind {
            Kind::Image if pic.is_some() => Face::Image {
                title,
                picture: picture(),
            },
            Kind::Video => Face::Video {
                title,
                picture: picture(),
                channel: item.site.name.clone().into(),
                length: field("Duration").into(),
            },
            Kind::News => {
                topic = Some(Topic::News);
                Face::News {
                    title,
                    picture: pic.clone(),
                    age: item.published.clone().unwrap_or_default().into(),
                }
            }
            Kind::Discussion => Face::Discussion {
                title,
                replies: field("Replies").parse().ok(),
                quote: text,
            },
            Kind::Person => Face::Person {
                name: title,
                role: fact("Role").map_or(text, |f| value(f).into()),
                place: field("Company").into(),
                picture: pic.clone(),
            },
            Kind::Organization => Face::Company {
                name: title,
                line: text,
                ticker: fact("Ticker").map(|f| value(f).into()),
                figures: figures(facts()),
                series: vec![],
            },
            Kind::Product => Face::Product {
                title,
                price: field("Price").into(),
                was: fact("List price").map(|f| value(f).into()),
                rating: field("Rating")
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (0.0..=5.).contains(v))
                    .zip(field("Reviews").parse().ok()),
                picture: picture(),
                offers: offers.remove(item.id.as_str()).unwrap_or_default(),
            },
            Kind::Offer => Face::Web {
                title: format!("{} · {}", field("Price"), title).into(),
                text: field("Delivery").into(),
            },
            Kind::Filing => {
                topic = Some(Topic::Documents);
                Face::Web {
                    title: format!("Filing · {title}").into(),
                    text: item.published.clone().unwrap_or_default().into(),
                }
            }
            Kind::Series => {
                let data = facts().find_map(|f| match &f.value {
                    Value::Series { points } => Some((f, points)),
                    _ => None,
                });
                let series = data
                    .map(|(_, points)| {
                        points
                            .iter()
                            .filter_map(|(_, n)| n.parse::<f32>().ok().filter(|v| v.is_finite()))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut stats = vec![];
                if let Some((f, pts)) = data
                    && let (Some(a), Some(b)) = (pts.first(), pts.last())
                {
                    stats.push((f.name.clone().into(), format!("{} – {}", a.0, b.0).into()));
                }
                if let Some(day) = fact("Price").and_then(|f| f.as_of.as_ref()) {
                    stats.push(("As of".into(), day.clone().into()));
                }
                stats.extend(figures(
                    facts().filter(|f| matches!(f.name.as_str(), "Exchange" | "Volume")),
                ));
                let price = if let Some(f) = fact("Price") {
                    if matches!(f.value, Value::Money(_)) {
                        value(f)
                    } else {
                        format!("{} {}", value(f), field("Currency"))
                    }
                } else {
                    data.and_then(|(_, p)| p.last())
                        .map(|(_, n)| n.clone())
                        .unwrap_or_default()
                };
                Face::Quote {
                    name: title,
                    ticker: field("Ticker").into(),
                    price: price.into(),
                    change: field("Change %")
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite()),
                    series,
                    figures: stats,
                }
            }
            Kind::Paper => Face::Paper {
                title,
                authors: facts()
                    .filter(|f| f.name == "Author")
                    .map(value)
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
                venue: item.site.name.clone().into(),
                cited: field("Citations").parse().ok(),
                text,
            },
            _ => {
                let role = subject.recognition(hit).map(|(r, _)| r);
                topic = Some(
                    if field("Format") == "PDF"
                        || item.url.path().to_ascii_lowercase().ends_with(".pdf")
                    {
                        Topic::Documents
                    } else if role == Some(Role::Related) || field("Collection") == "Developer" {
                        Topic::Related
                    } else if role == Some(Role::Discussion)
                        || item.url.path().contains("/comments/")
                    {
                        Topic::Discussions
                    } else if role == Some(Role::Independent)
                        || role.is_none() && hit.first.rank > 1
                    {
                        Topic::Independent
                    } else {
                        Topic::Sources
                    },
                );
                Face::Web { title, text }
            }
        };
        let mut row = Found::new(
            index as u64 + 1,
            item.url.to_string(),
            item.site.name.clone(),
            None,
            face,
        );
        row.topic = topic;
        if topic == Some(Topic::Sources) && hit.first.rank == 1 {
            row.weight = 0.9;
            row.picture = pic;
        }
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_search::{replay, Mode, Request};
    // Public loopback responses, trimmed to three per part. Session ids,
    // request ids and addresses with query strings were removed.
    #[test]
    fn recorded_streams_keep_their_sources_and_image_links_separate() {
        for (query, bytes) in [
            (
                "gpui rust",
                include_bytes!("../../../../zephium-search/tests/fixtures/gpui.sse").as_slice(),
            ),
            (
                "rust programming language",
                include_bytes!("../../../../zephium-search/tests/fixtures/rust.sse").as_slice(),
            ),
            (
                "lunar eclipse",
                include_bytes!("../../../../zephium-search/tests/fixtures/lunar.sse").as_slice(),
            ),
        ] {
            let mut ids = Vec::new();
            let subject = replay(
                Request::new(query, Mode::Everything),
                bytes.chunks(31),
                |s| {
                    let now = found(s)
                        .into_iter()
                        .map(|f| (f.id, f.url))
                        .collect::<Vec<_>>();
                    assert!(now.starts_with(&ids));
                    ids = now;
                },
            )
            .unwrap();
            assert!(ids.len() >= 6);
            let image = subject
                .hits()
                .iter()
                .find(|h| h.first.item.kind == Kind::Image)
                .unwrap();
            let item = &image.first.item;
            let card = p::CardId::generate();
            let pos = p::Bounds {
                x: 40,
                y: 20,
                width: 480,
                height: 390,
            };
            let p::Intent::Open {
                content: p::Open::Batch(kept),
                ..
            } = subject.image_link(card, &item.id, pos).unwrap()
            else {
                panic!()
            };
            assert!(
                matches!(&kept[0],(p::Open::Page{url,..},Some(b)) if *b==pos && url==item.picture.as_ref().unwrap().url.as_str())
            );
            let p::Intent::SearchFinished { results, .. } = subject.archive(card).unwrap() else {
                panic!()
            };
            assert!(!results.contains(item.picture.as_ref().unwrap().url.as_str()));
            assert_eq!(subject.charge().as_deref(), Some("No charge"));
        }
    }
}
