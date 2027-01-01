//! What stands there in plain words, as it is seen and not as it was put up:
//! for whoever reads it once more before the person does.

use super::*;

/// As much as one reads to know what it is worth.
const MOST: usize = 7_000;
/// Of a text they asked for, this much tells what it is.
const TEXT: usize = 1_500;

fn add(out: &mut String, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        out.push_str("\n- ");
        out.push_str(text);
    }
}

/// What is there of these, one after the other.
fn joined(all: &[String], between: &str) -> String {
    let all = all.iter().filter(|one| !one.trim().is_empty());
    all.cloned().collect::<Vec<_>>().join(between)
}

fn called(name: &str, said: &str) -> String {
    match said.trim().is_empty() {
        true => String::new(),
        false => format!("{name}: {said}"),
    }
}

impl Board<'_> {
    pub(in crate::workspace) fn aloud(&self) -> String {
        let all = self.made.iter().map(|made| self.part(made));
        let all = all.collect::<Vec<_>>().join("\n\n");
        truncate(&all, MOST).0
    }

    /// What stands there, with what the page has where that is in another money.
    fn read(&self, cell: &Cell) -> Option<String> {
        let own = cell.text()?;
        Some(match self.in_theirs(own) {
            Some(theirs) => format!("{theirs} ({own} on the page)"),
            None => own.to_owned(),
        })
    }

    fn said(&self, value: &Value, made: &Made, item: Option<&Item>) -> String {
        let cell = self.value(value, Some(made), item);
        self.read(&cell).unwrap_or_default()
    }

    fn paid(&self, item: &Item, per: &str) -> String {
        match (self.read(&self.price(item)), per) {
            (None, _) => "no price".into(),
            (Some(price), "") => price,
            (Some(price), per) => format!("{price} {per}"),
        }
    }

    /// One of them with all that is told of it where it stands large.
    fn whole(&self, item: &Item, made: &Made) -> String {
        let away = self.away(made, item);
        let away = away.map(|(name, far)| called(&name, &distance(far)));
        let facts = item.facts.iter();
        let facts = facts.map(|(name, value)| called(name, &self.said(value, made, Some(item))));
        let facts = away.into_iter().chain(facts);
        let facts: Vec<_> = facts.collect();
        let rated = called("Rated", &self.said(&item.rating, made, Some(item)));
        joined(
            &[
                item.name.clone(),
                item.role.clone(),
                item.why.clone(),
                rated,
                joined(&facts, "; "),
            ],
            ". ",
        )
    }

    fn part(&self, made: &Made) -> String {
        let title = match made.title.is_empty() {
            true => made.what.name(),
            false => &made.title,
        };
        let mut out = format!("[{}] {title}", made.id);
        match &made.what {
            What::Choose(choose) => {
                let (per, taken) = (choose.per.as_str(), choose.taken);
                if let Some(item) = choose.items.get(taken) {
                    let price = self.paid(item.is(), per);
                    let whole = self.whole(item.is(), made);
                    add(
                        &mut out,
                        &format!("Large, as the one to take: {whole}. {price}"),
                    );
                }
                let others = choose.items.iter().enumerate();
                for (_, item) in others.filter(|(at, _)| *at != taken) {
                    let item = item.is();
                    let why = match item.why.is_empty() {
                        true => &item.role,
                        false => &item.why,
                    };
                    let small = [item.name.clone(), why.clone(), self.paid(item, per)];
                    add(&mut out, &format!("Small: {}", joined(&small, ". ")));
                }
            }
            What::Compare(compare) => {
                let taken = self.taken(made);
                for (at, item) in compare.items.iter().enumerate() {
                    let take = match taken == Some(at) {
                        true => "The one to take: ",
                        false => "",
                    };
                    let one = [item.name.clone(), item.role.clone(), item.why.clone()];
                    add(&mut out, &format!("{take}{}", joined(&one, ". ")));
                }
                for row in self.rows(made) {
                    let cells = row.cells.iter().map(|held| {
                        let said = self.read(&held.value).unwrap_or("nothing".into());
                        format!("{said}{}", if held.best { " (better)" } else { "" })
                    });
                    let cells: Vec<_> = cells.collect();
                    add(&mut out, &format!("{}: {}", row.name, cells.join(" | ")));
                }
            }
            What::Set(set) | What::Costs(set) => {
                for item in &set.items {
                    let costs = self.amount_of(made, item);
                    let costs = self.read(&costs).unwrap_or("no price".into());
                    let whole = self.whole(item.is(), made);
                    add(&mut out, &format!("{whole}. {costs}"));
                }
                let kit = self.kit(made);
                add(
                    &mut out,
                    &called("Together", &self.read(&kit.total).unwrap_or_default()),
                );
                if let Some((left, is_over)) = kit.left {
                    add(
                        &mut out,
                        &called(if is_over { "Too much by" } else { "Left" }, &left),
                    );
                }
                for (says, holds) in kit.checks {
                    let holds = match holds {
                        Some(true) => "yes",
                        Some(false) => "no",
                        None => "not known",
                    };
                    add(&mut out, &called(&says, holds));
                }
            }
            What::Thing(one) => {
                let item = one.item.is();
                let known = self.thing(item);
                let what = known.map(|thing| thing.what.clone()).unwrap_or_default();
                let price = self.price(item);
                let all = [
                    self.whole(item, made),
                    what,
                    self.read(&price).unwrap_or_default(),
                ];
                add(&mut out, &joined(&all, ". "));
            }
            What::Chart(chart) => {
                let (amounts, line) = self.amounts(made);
                for (amount, _) in amounts.iter().zip(&chart.rows) {
                    let said = self.read(&amount.value).unwrap_or("nothing".into());
                    add(&mut out, &called(&amount.name, &said));
                }
                add(&mut out, &line.map_or(String::new(), |line| line.says));
            }
            What::Control(control) => {
                let now = self.setting(control);
                add(
                    &mut out,
                    &format!("They can set it: {} {now}", control.says),
                );
            }
            What::Map(_) => {
                let places = self.places(made);
                let names: Vec<_> = places.into_iter().map(|place| place.item.name).collect();
                add(&mut out, &called("On a map", &names.join(", ")));
            }
            What::Curve(curve) => {
                let Some(course) = self.course(made) else {
                    return out;
                };
                let told = course.told(curve);
                told.iter().for_each(|line| add(&mut out, line));
            }
            What::Table(table) => {
                add(&mut out, &table.columns.join(", "));
                for row in &table.rows {
                    let cells = row.cells.iter().map(|cell| self.said(cell, made, None));
                    let cells: Vec<_> = cells.collect();
                    add(&mut out, &called(&row.name, &cells.join(", ")));
                }
            }
            What::Films(_) | What::Pictures(_) => {
                let all = self.shown(made).unwrap_or_default();
                let titles: Vec<_> = all.iter().map(|clip| clip.title.as_str()).collect();
                add(&mut out, &called("To look at", &titles.join("; ")));
            }
            What::Weather(ask) => {
                let when = format!("the weather of {}, {} to {}", ask.place, ask.from, ask.to);
                add(&mut out, &joined(&[when, ask.says.clone()], ". "));
            }
            What::Journey(journey) => {
                for way in &journey.ways {
                    let legs = way.legs.iter().map(|leg| {
                        let [leaves, lands] =
                            [&leg.leaves, &leg.lands].map(|at| self.said(at, made, None));
                        format!(
                            "{} {leaves} {} to {lands} {} {} {}",
                            leg.day, leg.from, leg.to, leg.takes, leg.stops
                        )
                    });
                    let legs = legs.collect::<Vec<_>>().join("; ");
                    let price = self.said(&way.price, made, None);
                    let all = [way.by.clone(), price, way.note.clone(), legs];
                    add(&mut out, &joined(&all, ". "));
                }
            }
            What::Days(days) => {
                for day in &days.days {
                    let stops = day.stops.iter().map(|stop| {
                        let open = called("open", &self.said(&stop.open, made, None));
                        let price = self.said(&stop.price, made, None);
                        let beside = joined(&[open, price], ", ");
                        joined(
                            &[
                                format!("{} {}", stop.at, stop.name).trim().to_owned(),
                                beside,
                                stop.why.clone(),
                            ],
                            ", ",
                        )
                    });
                    let stops = stops.collect::<Vec<_>>().join("; ");
                    let all = [day.date.clone(), day.name.clone(), day.about.clone(), stops];
                    add(&mut out, &joined(&all, ". "));
                }
            }
            What::Due(due) => {
                let set = if due.open {
                    " They can set that day."
                } else {
                    ""
                };
                add(&mut out, &format!("{}: {}.{set}", due.says, due.on));
                for falls in &due.then {
                    let on = due.day(falls).map_or(String::new(), |day| day.to_string());
                    add(
                        &mut out,
                        &called(
                            &on,
                            &joined(&[falls.name.clone(), falls.note.clone()], ". "),
                        ),
                    );
                }
            }
            What::Letter(letter) => {
                let text = truncate(&letter.body, TEXT).0;
                let all = [
                    called("To", &letter.to),
                    called("Subject", &letter.subject),
                    text,
                ];
                add(&mut out, &joined(&all, "\n"));
            }
            What::Works(works) => {
                add(&mut out, &called("Followed through", &works.example));
                for part in &works.parts {
                    add(&mut out, &called(&part.name, &part.what));
                }
                for step in &works.steps {
                    let all = [step.says.clone(), step.holds.clone()];
                    add(&mut out, &format!("Then {}", joined(&all, ". ")));
                }
            }
            What::FindOut(find) => {
                for asks in &find.questions {
                    let answers = asks.answers.iter().map(|reply| reply.says.as_str());
                    let answers = answers.collect::<Vec<_>>().join(" / ");
                    add(&mut out, &format!("Asks: {} {answers}", asks.asks));
                }
                for end in &find.ends {
                    add(&mut out, &format!("Then it is: {}. {}", end.says, end.does));
                }
            }
            What::Steps(steps) => {
                for step in &steps.steps {
                    let all = [step.does.clone(), step.how.clone(), step.code.clone()];
                    add(&mut out, &joined(&all, ". "));
                }
            }
        }
        out
    }
}
