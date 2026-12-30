//! What a search found, in the words another model reads.
use super::*;
use zephium_search::{
    answers::{Answer, TemperatureUnit},
    Entity, Hit, Role, Subject, Value,
};

const ROWS: usize = 10;

/// The results that may be shown, in their order. Their numbers stay the same
/// however often the list is asked for.
pub(super) fn hits<'a>(subject: &'a Subject, web: &dyn Web) -> Vec<&'a Hit> {
    subject
        .hits()
        .iter()
        .filter(|hit| {
            let item = &hit.first.item;
            !zephium_search::is_result_redirect(&item.url)
                && safe(&item.title, 4096)
                && web.address(item.url.as_str()).is_some()
        })
        .collect()
}

pub(super) fn list(subject: &Subject, web: &dyn Web, name: &str, from: usize) -> Reply {
    let all = hits(subject, web);
    let mut items = Vec::new();
    if from == 0 {
        items.extend(subject.entity().map(thing));
        items.extend(subject.answers().iter().filter_map(answer).take(4));
    }
    let rows = all.iter().enumerate().skip(from).take(ROWS);
    items.extend(rows.map(|(i, hit)| row(subject, hit, format!("{name}.{}", i + 1))));
    let mut reply = Reply {
        said: vec![if all.is_empty() {
            format!("Search {name} found nothing to open.")
        } else {
            format!(
                "Search {name}, {}. open takes an id and reads it.",
                look::count(all.len(), "result")
            )
        }],
        items,
        ..Reply::default()
    };
    if from + ROWS < all.len() {
        reply.more = Some(format!("read {name} from {}", from + ROWS + 1));
    }
    reply
}

fn row(subject: &Subject, hit: &Hit, id: String) -> Item {
    let item = &hit.first.item;
    let mut facts = vec![item.url.as_str().trim_end_matches('/').to_owned()];
    if let Some((money, _)) = hit.price() {
        facts.push(zephium_search::price(money).to_string());
    }
    facts.extend(
        item.published
            .as_deref()
            .map(|d| d.chars().take(16).collect()),
    );
    match subject.recognition(hit).map(|r| r.0) {
        Some(Role::Official) => facts.push("official site".into()),
        Some(Role::Part) => facts.push("on the official site".into()),
        Some(Role::Discussion) => facts.push("discussion".into()),
        _ => {}
    }
    Item {
        id,
        kind: String::new(),
        title: item.title.clone(),
        facts: facts.join(", "),
        text: item
            .text
            .as_deref()
            .filter(|t| safe(t, 8192))
            .map(|t| line(t, 180))
            .unwrap_or_default(),
    }
}

/// The thing itself: what it is and what is known of it.
fn thing(e: &Entity) -> Item {
    let facts = e.facts.iter().filter_map(|f| {
        let value = match &f.value {
            Value::Money(m) => zephium_search::price(m).to_string(),
            Value::Text(t) => t.clone(),
            Value::Number(n) => n.to_string(),
            Value::Flag(yes) => if *yes { "yes" } else { "no" }.into(),
            Value::Series { .. } => return None,
        };
        let unit = f.unit.as_deref().unwrap_or_default();
        Some(format!("{}: {value} {unit}", f.name).trim_end().to_owned())
    });
    Item {
        kind: "about".into(),
        title: e.name.clone(),
        facts: facts.take(8).collect::<Vec<_>>().join(", "),
        text: e.text.clone().unwrap_or_default(),
        ..Item::default()
    }
}

/// What the results page answers by itself.
fn answer(a: &Answer) -> Option<Item> {
    let item = |title: String, facts: String| {
        Some(Item {
            kind: "answer".into(),
            title,
            facts,
            ..Item::default()
        })
    };
    match a {
        Answer::Weather(w) => {
            let unit = match w.unit {
                TemperatureUnit::Celsius => "C",
                TemperatureUnit::Fahrenheit => "F",
            };
            let days = w.days.iter().take(5).map(|d| {
                let sky = d.condition.as_deref().unwrap_or_default();
                format!("{} {} to {} {unit} {sky}", d.name, d.low, d.high)
            });
            let now = format!("{}: {} {unit}, {}", w.place, w.temperature, w.condition);
            item(now, days.collect::<Vec<_>>().join("; "))
        }
        Answer::Time(t) => item(
            format!("{} in {}", t.clock, t.place),
            t.date.clone().unwrap_or_default(),
        ),
        Answer::Conversion(c) => item(
            format!("{} {} = {} {}", c.from, c.from_unit, c.to, c.to_unit),
            String::new(),
        ),
        Answer::Calculation(c) => item(format!("{} = {}", c.expression, c.result), String::new()),
        Answer::Definition(d) => item(
            d.word.clone(),
            d.meanings
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
        ),
        Answer::Panel(p) => item(
            p.name.clone(),
            p.facts
                .iter()
                .take(8)
                .map(|f| format!("{}: {}", f.label, f.value))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Answer::Product(p) => item(
            p.name.clone(),
            p.offers
                .iter()
                .take(5)
                .map(|o| format!("{} at {}", o.price, o.shop))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Answer::Translation(t) => {
            let facts = [t.sound.clone(), t.language.clone()];
            let facts = facts.into_iter().flatten().collect::<Vec<_>>();
            item(t.said.clone(), facts.join(", "))
        }
        Answer::Flights(flights) => {
            let days = flights.there.into_iter().chain(flights.back);
            let days = days.map(|day| day.to_string()).collect::<Vec<_>>();
            let all = flights.all.iter().map(|one| {
                let told = [&one.stops, &one.time].into_iter().flatten().cloned();
                let told = told.collect::<Vec<_>>().join(", ");
                format!("{} from {} ({told})", one.airline, one.price)
            });
            let title = format!("Flights {}", days.join(" to "));
            item(title, all.collect::<Vec<_>>().join("; "))
        }
        Answer::Wares(all) => {
            let all = all.iter().map(|one| format!("{}: {}", one.name, one.price));
            item("Sold".into(), all.collect::<Vec<_>>().join("; "))
        }
        Answer::Places(all) => {
            let one = |place: &zephium_search::answers::Place| {
                let told = [&place.rating, &place.kind, &place.costs, &place.street];
                let told = told.into_iter().flatten().cloned().collect::<Vec<_>>();
                format!("{} ({})", place.name, told.join(", "))
            };
            let all = all.iter().map(one).collect::<Vec<_>>();
            item("Places near by".into(), all.join("; "))
        }
        Answer::Meets(all) => {
            let one = |m: &zephium_search::answers::Meet| {
                let side = |i: usize| {
                    let side = &m.sides[i];
                    format!(
                        "{} {}",
                        side.name,
                        side.score.as_deref().unwrap_or_default()
                    )
                };
                let when = [&m.day, &m.time, &m.state, &m.cup].into_iter().flatten();
                let when = when.cloned().collect::<Vec<_>>().join(", ");
                format!("{} - {} ({when})", side(0).trim_end(), side(1).trim_end())
            };
            let title = all.first().map(&one)?;
            item(
                title,
                all.iter().skip(1).map(one).collect::<Vec<_>>().join("; "),
            )
        }
        Answer::Market(m) => {
            let facts = m
                .facts
                .iter()
                .map(|(name, value)| format!("{name}: {value}"));
            item(
                format!("{} {}, {} ({})", m.price, m.unit, m.change, m.percent),
                m.when
                    .clone()
                    .into_iter()
                    .chain(facts)
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        }
        Answer::Table(t) => {
            let one = |row: &zephium_search::answers::TableRow| {
                let values = t.columns.iter().zip(&row.values);
                let values = values.map(|(name, value)| format!("{name} {value}"));
                let values = values.collect::<Vec<_>>().join(", ");
                format!("{}. {} ({values})", row.place, row.name)
            };
            let title = match t.name.is_empty() {
                true => "Standings",
                false => &t.name,
            };
            let rows = t.rows.iter().map(one).collect::<Vec<_>>();
            item(title.into(), rows.join("; "))
        }
        Answer::Video(_)
        | Answer::TopStory(_)
        | Answer::Pictures(_)
        | Answer::RelatedQuestion(_)
        | Answer::Instead(_) => None,
    }
}
