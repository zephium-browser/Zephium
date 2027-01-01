//! The functions that put blocks up. This list is all that anybody who works
//! on a canvas is given, from within or from outside.

use super::*;
use serde_json::{json, Value as Json};

pub struct ToolSpec {
    pub name: &'static str,
    pub description: String,
    pub schema: Json,
}

/// What came of a call, for whoever made it.
pub struct Told {
    pub made: Made,
    /// What was left out or stands as a guess, and why.
    pub notes: Vec<String>,
}

const LINE: usize = 160;
const MANY: usize = 12;

fn object(props: Json, required: &str) -> Json {
    json!({
        "type":"object","properties":props,"additionalProperties":false,
        "required":required.split_whitespace().collect::<Vec<_>>()
    })
}

fn list(items: &Json) -> Json {
    json!({"type":"array","items":items})
}

pub fn tools() -> Vec<ToolSpec> {
    let string = json!({"type":"string"});
    let number = json!({"type":"number"});
    let integer = json!({"type":"integer","minimum":1});
    let value = json!({"type":["string","number"],"description":"As the page writes it, \"30 h\", or a sum over names, \"= card.price * people\". \" in h\" at its end says what it comes to, where that is not what goes in"});
    let better = json!({"enum":["more","less"]});
    let kind = json!({"enum":["ware","place","person","house","film","book","music","game","program","dish","living","thing"]});
    let thing = |more: &[(&str, Json)]| {
        let mut props = json!({
            "id":{"type":"string","description":"One word that sums and other blocks call it"},
            "name":{"type":"string","description":"As those who know it call it, whole"},
            "kind":kind,
            "page":{"type":"integer","minimum":1,"description":"The page it was seen on. Its own site before one that only tells of it"},
            "price":value,
            "why":{"type":"string","description":"Why this one for them, up to ten words"},
            "near":{"type":"string","description":"The town, for a place"},
            "facts":{"type":"object","additionalProperties":{"type":["string","number"]},"description":"What sums, checks and measures need: {\"Length\":\"304 mm\"}. Each by the one or two words a person would say: Open and not Closing day, Known for and not Signature"}
        });
        for (name, schema) in more {
            props[*name] = schema.clone();
        }
        object(props, "name")
    };
    let role = (
        "role",
        json!({"type":"string","description":"What it is here for, one to three words"}),
    );
    let count = (
        "count",
        json!({"type":["string","number"],"description":"How many, or \"= people\""}),
    );
    let part = thing(&[
        role.clone(),
        count.clone(),
        (
            "others",
            json!({"type":"array","maxItems":5,"items":thing(&[]),"description":"What could stand in its place: they swap it themselves and the sums follow"}),
        ),
    ]);
    let check = object(
        json!({"says":string,"holds":{"type":"string","description":"A condition over names: card.length <= case.room"}}),
        "says holds",
    );
    let mut out = vec![];
    let mut add = |name: &'static str, description: &str, props: Json, required: &str| {
        let mut props = props;
        props["id"] =
            json!({"type":"string","description":"One word. The same id again takes its place"});
        props["title"] = json!({"type":"string","description":"What it shows, two to five words"});
        props["of"] = json!({"type":"string","description":"The id of the block, or of the thing in one, that this says more of"});
        out.push(ToolSpec {
            name,
            description: description.into(),
            schema: object(props, &format!("id {required}")),
        });
    };
    add(
        "thing",
        "One thing by itself, seen first: what it is, what it costs, where it is. Its picture and what is generally known of it come by themselves.",
        json!({"item":thing(&[])}),
        "item",
    );
    add(
        "set",
        "Things that make one whole: the parts of a machine, a kit, a meal, what a party needs. The sum, what is left of the limit and whether they go together are worked out. Give the parts that hang on taste or price two or three others.",
        json!({"items":list(&part),"limit":{"type":"string","description":"What they have for it, as they said it"},"checks":list(&check)}),
        "items",
    );
    let cost = thing(&[role, count]);
    add(
        "costs",
        "Amounts that add up to one, without pictures: a bill, a month, what a trip comes to. A price can be a sum: \"= stay.price * nights\".",
        json!({"items":list(&cost),"limit":string}),
        "items",
    );
    let then = |says: &str| json!({"type":"string","description":says});
    let from = then("Only for towns and regions, YYYY-MM-DD: the first day they are there. How warm it is and how often it rains then comes by itself for each");
    let to = then("The last day");
    let reach = then("Where they have to get to from each of these places: the one place they named themselves, such as where they work or arrive, by its own name and never an address. How far each is from it is worked out, and a map shows them all");
    let measure = object(
        json!({"name":{"type":"string","description":"As in facts, or Price. What it means in use, one to three words: \"One charge\", not \"mAh\". Never what is compared"},"better":better,"best":{"type":"string","description":"The id of the one that is better in it, where that is no figure"},"value":{"type":"string","description":"Only where it is worked out for each: \"= item.price + item.fee * months\""}}),
        "name",
    );
    add(
        "compare",
        "Two to five things held against each other by what decides for them, three to six measures, and always where it is one or the other. Both are seen, with the same rows between them and the better one of each marked. Each value stands in the facts of its thing, one to six words or a figure, and every thing answers every measure. why is when one would take it. take is the id of the one to take, or \"least Price\", \"most Battery\" where that follows from what they set.",
        json!({"items":list(&thing(&[])),"by":list(&measure),"take":string,"per":{"type":"string","description":"What the price is for, as it is said behind it: \"a night\", \"a main dish\""},"from":from,"to":to,"reach":reach}),
        "items by take",
    );
    let rating = (
        "rating",
        json!({"type":["string","number"],"description":"What guests or buyers say, as the page writes it: \"9.1\""}),
    );
    add(
        "choose",
        "Three or four of a kind that one looks at to settle on one: where to sleep, where to eat, which phone, which gift. Each is one they can take as it stands there, by its full name: the model in the shop, the hotel, the street or part of town. A kind of thing is a reason for one and nothing to take. Of two, put up a compare. The first is the one you would take. It stands large, with its picture, what it costs and why it is right for them. The others stand small under it for changing their mind, so the why of those is one line, as one says it to a friend: what it is or has that the first has not, \"Closer to the station, with a kitchen\", \"Half the price, a duller screen\". Never \"Choose for\" or \"Choose it for\". Every why holds against what stands beside it: none is cheap or leaves money where another costs less. One without such a reason is left out. Give each its price, for what it costs is always asked. Give each two to four facts, the same for all, in a few words. First what they need it for, by the names you gave that at the beginning, and each says how good it is at that: \"Photos\": \"sharp by day, weak at night\", \"Easy to use\": \"three large keys, no menus\". Not what it is or has. Never what stands on every page of a shop and settles nothing here. They take another themselves, and id.price in a sum is the one that is taken. Then no compare over the same things.",
        json!({"items":list(&thing(&[rating, (
            "role",
            json!({"type":"string","description":"Where it is, or what sets it apart, two to four words"}),
        )])),"per":{"type":"string","description":"What the price is for, as it is said behind it: \"a night\", \"a main dish\""},"from":from,"to":to,"reach":reach}),
        "items",
    );
    let bar = object(
        json!({"name":string,"value":value,"page":integer}),
        "name value",
    );
    add(
        "chart",
        "Amounts of one kind against each other. line is what they have to reach or stay under, a figure or a sum with a control in it: what passes is lit.",
        json!({"rows":list(&bar),"line":value,"line_says":string,"better":better}),
        "rows",
    );
    let course = object(
        json!({"name":{"type":"string","description":"What goes there, one to three words"},"start":{"type":["string","number"],"description":"Where it begins: a figure or a sum over names"},"each":{"type":"string","description":"The sum for every next step, with was for the step before and at for the number of the step: \"= was + fee.price\", \"= was * 1.05 + save\", \"= was - pays\""},"points":{"type":"array","items":{"type":["string","number"]},"description":"Only where a page gives the figures of every step, and then without start and each"},"page":integer}),
        "name",
    );
    add(
        "curve",
        "How an amount goes from step to step, one to three lines: what two ways cost month by month and from when the other one is cheaper, a loan that melts, savings that grow, weeks of training, a figure over the years. They read every step off it, and where two lines meet is marked. With a control in its sums it bends as they move that.",
        json!({"lines":list(&course),"upto":{"type":"integer","minimum":2,"maximum":60},"step":{"type":"string","description":"What one step is: \"Month\", \"Year\", \"Week\""},"names":{"type":"array","items":string,"description":"What each step is called, where points has them: \"2020\""}}),
        "lines step",
    );
    let row = object(
        json!({"name":string,"cells":{"type":"array","items":{"type":["string","number"]},"description":"One for each column, a figure or up to four words, in their order"},"page":integer}),
        "name cells",
    );
    add(
        "table",
        "Six to forty of a kind with the same few things said of each, to find theirs in or to put in another order: trains of a day, foods, countries, results, sizes. They sort it by any column. Never for two to five things, which are compared, nor for what would fit in a sentence.",
        json!({"columns":{"type":"array","items":string,"description":"Two to five, one or two words each, the first for the names"},"rows":list(&row)}),
        "columns rows",
    );
    add(
        "control",
        "Something only they know or may want otherwise, that others hang on: people, nights, memory, km a year. Every sum with its id in it follows when they move it. Put it up before what uses it. choices instead of min and max for two to five ways, counted from 0.",
        json!({"says":string,"unit":string,"min":number,"max":number,"step":number,"value":number,"choices":list(&string)}),
        "says value",
    );
    add(
        "map",
        "Where things are, on a map: all places of the blocks in shows, and more in items. Only where where it is matters.",
        json!({"shows":{"type":"array","items":string,"description":"Ids of days and choose blocks"},"items":list(&thing(&[]))}),
        "",
    );
    let day = json!({"type":"string","description":"YYYY-MM-DD"});
    add(
        "weather",
        "The weather of a place on given days. Further ahead than ten days it is what these days are usually like.",
        json!({"place":string,"from":day,"to":day,"says":{"type":"string","description":"What it means for them, up to ten words"}}),
        "place from to",
    );
    let leg = object(
        json!({"day":string,"leaves":string,"from":string,"lands":string,"to":string,"takes":string,"stops":{"type":"string","description":"Direct, or where one changes"}}),
        "day leaves from lands to",
    );
    let way = object(
        json!({"id":string,"by":string,"price":value,"note":{"type":"string","description":"For whom and what that is"},"page":integer,"legs":list(&leg)}),
        "by price legs",
    );
    add(
        "journey",
        "Flights, trains, ferries as tickets, the one to take first.",
        json!({"ways":list(&way)}),
        "ways",
    );
    let stop = object(
        json!({"at":{"type":"string","description":"10:00, or Evening"},"name":string,"why":{"type":"string","description":"Why there and then, up to eight words"},"open":{"type":"string","description":"When it is open that day, as a page says it: 10:00–18:00. Look it up for every place with doors"},"page":integer,"price":value,"near":string,"seen":{"type":"boolean","description":"True for a real place that has a name of its own"}}),
        "name",
    );
    let days = object(
        json!({"date":day,"name":string,"about":{"type":"string","description":"What that day is about, two to four words, never a sentence"},"stops":list(&stop)}),
        "stops",
    );
    add(
        "days",
        "A course of days or weeks: a journey, a week of meals, a way to learn or train something. With place and dates the weather comes by itself, and with stops that are places their pictures and a map of them.",
        json!({"place":string,"days":list(&days)}),
        "days",
    );
    let node = object(
        json!({"id":string,"name":string,"what":{"type":"string","description":"What it does, up to eight words"},"more":{"type":"string","description":"Two or three sentences for whoever opens it"},"group":string,"page":integer}),
        "id name what",
    );
    let link = object(
        json!({"from":string,"to":string,"says":{"type":"string","description":"What goes there, one to three words, up to 20 letters: \"the question\", \"weights\". Longer is not drawn"}}),
        "from to",
    );
    let moment = object(
        json!({"at":{"type":"string","description":"The id of a part, or \"a > b\" for what goes from a to b"},"says":string,"holds":{"type":"string","description":"What is there at that moment, word for word"}}),
        "at says",
    );
    add(
        "works",
        "How something works or hangs together: four to ten parts, what goes from one to the next, and one real case they can follow through it. Only say what leads to what. Loops and several ways are fine.",
        json!({"parts":list(&node),"ways":list(&link),"example":string,"steps":list(&moment)}),
        "parts ways",
    );
    let reply = object(
        json!({"says":string,"to":{"type":"string","description":"The id of the next question or of an end"}}),
        "says to",
    );
    let question = object(
        json!({"id":string,"asks":string,"how":{"type":"string","description":"How they find that out, where they have to look"},"answers":list(&reply)}),
        "id asks answers",
    );
    let end = object(
        json!({"id":string,"says":string,"does":{"type":"string","description":"What to do, one to three sentences"},"page":integer}),
        "id says does",
    );
    add(
        "find_out",
        "Where the cause or the right one is not clear yet: one question at a time that they can answer by looking, each answer leading on, until they know what to do. The one that settles most comes first.",
        json!({"questions":list(&question),"ends":list(&end)}),
        "questions ends",
    );
    let step = object(
        json!({"does":{"type":"string","description":"What to do, up to ten words"},"how":{"type":"string","description":"One line, up to sixteen words: how, or how to see that it is right. Nothing where that is plain"},"code":{"type":"string","description":"What they type, paste or send, word for word"},"page":integer}),
        "does",
    );
    add(
        "steps",
        "How to do something, two to seven steps in their order: a repair, a dish, a setting, a fix in code. Each is something one does, never \"identify\", \"consider\" or \"prepare\". Only for what they do with their hands or at a keyboard.",
        json!({"steps":list(&step)}),
        "steps",
    );
    let about = json!({"about":{"type":"string","description":"What they should see, in the three to seven plain words one searches for, in the language that has the best of it. Not the name of one film or one page"}});
    add(
        "films",
        "Where a few minutes of watching say more than words: something done by hand, a movement, a place or a machine in use, a talk. Two to four films come by themselves, the best large, and play from there. Beside the steps and not in their place.",
        about.clone(),
        "about",
    );
    add(
        "pictures",
        "Where one has to see several of something to know or to choose: how an illness looks on a leaf, a haircut, a style, a colour on a wall. Six to eight come by themselves. Not for things that stand there already with a picture of their own.",
        about,
        "about",
    );
    let falls = object(
        json!({"months":integer,"days":integer,"name":{"type":"string","description":"What is then, two to six words: \"Your money is due\", \"Send the second letter\", \"Hand it to the court\""},"note":{"type":"string","description":"What they do on that day if nothing came, or what it costs, up to twelve words"},"page":integer}),
        "name",
    );
    add(
        "due",
        "Days that count from one: when something is due, until when they can still do it, and what comes next if nothing happens. The app works the dates out. on only if they said that day; else they set it themselves, and every other day follows. ahead if it is still to come. months and days both count from that first day. The page is the one that says how long it may take.",
        json!({"says":{"type":"string","description":"What happened or happens on the first day, as they would say it, two to five words: \"You moved out\""},"on":day,"ahead":{"type":"boolean"},"then":list(&falls)}),
        "says then",
    );
    add(
        "letter",
        "A text they asked you to write: a letter, a mail, a message, a speech, a script. Or, without asked, the one they have to send to get what they came for: up to a hundred words, to whom, in the language of whoever reads it. Whole and ready to send: what they said stands in it, what only they know as [what belongs there], in the language of the letter. Never to explain or report something.",
        json!({"asked":{"type":"string","description":"The words with which they asked for a text, copied from what they said"},"to":string,"subject":string,"body":string}),
        "body",
    );
    out
}

/// As long as a letter may be that nobody asked for and that has to be sent.
const SENT: usize = 1100;

/// So much is read beside a step. Beyond it, it is a text.
const HOW: usize = 180;

/// Ends some prose with the last whole sentence that has room. One that is
/// longer by itself stays.
fn shorten(text: &mut String, most: usize) {
    if text.len() <= most {
        return;
    }
    let ends = text.match_indices(". ").map(|(at, _)| at + 1);
    let fits = |at: &usize| *at <= most;
    let end = ends.clone().take_while(fits).last().or(ends.clone().next());
    if let Some(end) = end {
        text.truncate(end);
    }
}

/// Whether a function of this name puts something up.
pub fn is_block(name: &str) -> bool {
    static NAMES: std::sync::LazyLock<Vec<&str>> =
        std::sync::LazyLock::new(|| tools().iter().map(|t| t.name).collect());
    NAMES.contains(&name)
}

/// Takes a call apart, holds what it says against what was read, and says
/// what of it does not stand. What is wrong altogether comes back as words
/// for whoever called.
pub fn call(name: &str, args: &Json, seen: Evidence) -> std::result::Result<Told, String> {
    if !is_block(name) {
        return Err(format!("there is no block called {name}"));
    }
    let mut args = args.clone();
    let map = args.as_object_mut().ok_or("a block is told as an object")?;
    map.insert("block".into(), name.into());
    let mut made: Made = serde_json::from_value(args).map_err(|e| e.to_string())?;
    made.id = key(&made.id);
    if made.id.is_empty() || made.id.len() > 48 {
        return Err("give it an id of one word".into());
    }
    made.of = made.of.split('.').map(key).collect::<Vec<_>>().join(".");
    made.what = match made.what {
        What::Choose(choose) if choose.items.len() == 2 => What::Compare(choose.of_two()),
        what => what,
    };
    made.shape()?;
    if let What::Letter(letter) = &made.what {
        let plain = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let asked = plain(&letter.asked);
        let is_asked = asked.len() > 2 && plain(seen.words).contains(&asked);
        if !is_asked && (letter.to.trim().is_empty() || letter.body.len() > SENT) {
            return Err("They asked for no text. Only what they have to send stands as one: to somebody, and no longer than a hundred words. Show all else in the other parts.".into());
        }
    }
    made.hold(&seen);
    made.worth(&seen)?;
    Ok(Told {
        made,
        notes: seen.notes(),
    })
}

fn within(what: &str, n: usize, least: usize, most: usize) -> std::result::Result<(), String> {
    match (least..=most).contains(&n) {
        true => Ok(()),
        false => Err(format!("{what}: {least} to {most}, not {n}")),
    }
}

fn line(text: &mut String) {
    *text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.len() > LINE {
        let cut = truncate(text, LINE).0;
        let end = cut.rfind(' ').unwrap_or(cut.len());
        *text = format!("{}…", cut[..end].trim_end_matches([',', ';', '.']));
    }
}

impl Made {
    /// "Gràcia, Barcelona — Lesseps near the park" is no name on a map: it is
    /// Gràcia, or where two of them are there, Lesseps.
    fn call_places_by_their_names(&mut self) {
        let parts = |item: &Item| -> Option<(String, String)> {
            let is_place = item.kind == Some(Kind::Place);
            let at = [" — ", " – "]
                .iter()
                .find_map(|dash| item.name.split_once(dash));
            let (name, more) = at.filter(|_| is_place)?;
            let more = more.split(" near ").next().unwrap_or(more);
            Some((name.trim().to_owned(), more.trim().to_owned()))
        };
        let names: Vec<_> = self
            .items()
            .iter()
            .map(|i| parts(i).map_or(i.name.clone(), |p| p.0))
            .collect();
        let mut changed = vec![];
        for item in self.items_mut() {
            let Some((name, more)) = parts(item) else {
                continue;
            };
            let is_one = names.iter().filter(|other| **other == name).count() == 1;
            let town = name.rsplit_once(',').map(|(_, town)| town.trim());
            let name = match (is_one || more.is_empty(), town) {
                (true, _) => name,
                (false, Some(town)) if !more.contains(',') => format!("{more}, {town}"),
                (false, _) => more,
            };
            changed.push((std::mem::replace(&mut item.name, name.clone()), name));
        }
        if let What::Compare(compare) = &mut self.what
            && let Some((_, name)) = changed.iter().find(|(had, _)| *had == compare.take)
        {
            compare.take = name.clone();
        }
    }

    /// Whether there is enough of it, and not more than one can look at.
    fn shape(&mut self) -> std::result::Result<(), String> {
        line(&mut self.title);
        let named = |name: &str| match name.trim().is_empty() {
            true => Err("everything needs a name".to_owned()),
            false => Ok(()),
        };
        for item in self.items_mut() {
            let mut ok = Ok(());
            item.all_mut(&mut |item| {
                line(&mut item.name);
                line(&mut item.why);
                line(&mut item.role);
                item.facts.truncate(MANY);
                if ok.is_ok() {
                    ok = named(&item.name);
                }
            });
            ok?;
            within("others", item.others.len(), 0, 5)?;
            item.now = 0;
        }
        self.call_places_by_their_names();
        match &mut self.what {
            What::Thing(_) => {}
            What::Set(set) | What::Costs(set) => {
                within("items", set.items.len(), 1, 16)?;
                within("checks", set.checks.len(), 0, 6)?;
                for check in &set.checks {
                    zephium_search::formula::parse_named(&check.holds)?;
                }
            }
            What::Compare(compare) => {
                within("items", compare.items.len(), 2, 5)?;
                within("by", compare.by.len(), 1, 8)?;
                line(&mut compare.per);
                (compare.taken, compare.known) = (None, false);
            }
            What::Choose(choose) => {
                within("items", choose.items.len(), 2, 5)?;
                line(&mut choose.per);
                choose.taken = 0;
            }
            What::Map(map) => {
                map.shows.iter_mut().for_each(|id| *id = key(id));
                within("shows and items", map.shows.len() + map.items.len(), 1, 24)?;
            }
            What::Chart(chart) => within("rows", chart.rows.len(), 1, 24)?,
            What::Control(control) => {
                if !control.choices.is_empty() {
                    within("choices", control.choices.len(), 2, 6)?;
                    let last = control.choices.len() as i64 - 1;
                    (control.min, control.max) = (0, last * ONE as i64);
                    control.step = ONE as i64;
                }
                if control.min >= control.max {
                    return Err("a control needs a min below its max, or choices".into());
                }
                if control.step <= 0 {
                    control.step = ONE as i64;
                }
                let value = control.value;
                control.set(value);
            }
            What::Curve(curve) => {
                within("lines", curve.lines.len(), 1, 3)?;
                line(&mut curve.step);
                curve.names.iter_mut().for_each(line);
                for one in &mut curve.lines {
                    line(&mut one.name);
                    if one.points.is_empty() {
                        within("upto", usize::from(curve.upto), 2, 60)?;
                        let Value::Sum { sum, .. } = &one.each else {
                            return Err("each is a sum such as \"= was + fee.price\"".into());
                        };
                        zephium_search::formula::parse_named(sum)?;
                    } else {
                        within("points", one.points.len(), 2, 61)?;
                    }
                }
            }
            What::Table(table) => {
                within("columns", table.columns.len(), 2, 6)?;
                within("rows", table.rows.len(), 3, 48)?;
                table.columns.iter_mut().for_each(line);
                let cells = table.columns.len() - 1;
                for row in &mut table.rows {
                    line(&mut row.name);
                    row.cells.resize(cells, Value::said(""));
                }
            }
            What::Films(show) | What::Pictures(show) => {
                line(&mut show.about);
                let want = show.clone().want(&What::Films(Show::default()));
                if !want.valid() {
                    return Err("about is three to seven words one searches for".into());
                }
            }
            What::Weather(ask) => {
                let want = Want::Weather {
                    place: ask.place.clone(),
                    from: ask.from.clone(),
                    to: ask.to.clone(),
                };
                if !want.valid() {
                    return Err("name one place and up to sixteen days, YYYY-MM-DD".into());
                }
                line(&mut ask.says);
            }
            What::Journey(journey) => {
                within("ways", journey.ways.len(), 1, 6)?;
                journey.taken = 0;
                for way in &journey.ways {
                    within("legs", way.legs.len(), 1, 4)?;
                }
            }
            What::Days(days) => {
                within("days", days.days.len(), 1, 31)?;
                for day in &mut days.days {
                    within("stops", day.stops.len(), 0, 10)?;
                    line(&mut day.about);
                    day.stops.iter_mut().for_each(|s| line(&mut s.why));
                }
            }
            What::Works(works) => {
                within("parts", works.parts.len(), 2, 14)?;
                let ids: Vec<_> = works.parts.iter().map(|p| p.id.as_str()).collect();
                let there = |id: &str| match ids.contains(&id) {
                    true => Ok(()),
                    false => Err(format!("no part is called {id}")),
                };
                for way in &works.ways {
                    there(&way.from)?;
                    there(&way.to)?;
                }
                let ways = &works.ways;
                for step in &works.steps {
                    match step.at.split_once('>') {
                        None => there(step.at.trim())?,
                        Some((a, b)) => {
                            let (a, b) = (a.trim(), b.trim());
                            if !ways.iter().any(|w| w.from == a && w.to == b) {
                                return Err(format!("nothing goes from {a} to {b}"));
                            }
                        }
                    }
                }
            }
            What::FindOut(find) => {
                within("questions", find.questions.len(), 1, 16)?;
                within("ends", find.ends.len(), 1, 16)?;
                find.said.clear();
                for question in &find.questions {
                    within("answers", question.answers.len(), 2, 5)?;
                    for reply in &question.answers {
                        let leads = find.questions.iter().any(|q| q.id == reply.to)
                            || find.ends.iter().any(|e| e.id == reply.to);
                        if !leads {
                            return Err(format!("nothing is called {}", reply.to));
                        }
                    }
                }
            }
            What::Steps(steps) => {
                within("steps", steps.steps.len(), 2, 12)?;
                for step in &mut steps.steps {
                    line(&mut step.does);
                    shorten(&mut step.how, HOW);
                }
            }
            What::Due(due) => {
                within("then", due.then.len(), 1, 4)?;
                line(&mut due.says);
                for falls in &mut due.then {
                    line(&mut falls.name);
                    line(&mut falls.note);
                }
                if due.then.iter().all(|falls| falls.page.is_none()) {
                    return Err("how long it may take is a rule: give the page that says it".into());
                }
                due.then.sort_by_key(|falls| (falls.months, falls.days));
                if due.first().is_none() {
                    (due.open, due.on) = (true, jiff::Zoned::now().date().to_string());
                }
            }
            What::Letter(letter) => {
                if letter.body.trim().is_empty() || letter.body.len() > 16 * 1024 {
                    return Err("a letter needs its words".into());
                }
            }
        }
        Ok(())
    }

    /// Holds every figure against what was read.
    /// The money this is in: what another amount in it says, what they said,
    /// or what most of the pages have.
    fn money(&self, seen: &Evidence) -> Option<String> {
        let all = self.items().iter().flat_map(Item::all);
        let limit = match &self.what {
            What::Set(set) | What::Costs(set) => Some(&set.limit),
            _ => None,
        };
        let own = all.map(|i| &i.price).chain(limit);
        if let Some(own) = own.filter_map(|v| value::priced(v.words())).next() {
            return Some(own.unit);
        }
        if let Some(theirs) = asked::amounts(seen.words).next() {
            return Some(theirs.unit);
        }
        let mut most: Vec<(usize, String)> = vec![];
        for amount in seen.sources.iter().flat_map(|s| asked::amounts(&s.text)) {
            match most.iter_mut().find(|(_, unit)| *unit == amount.unit) {
                Some((n, _)) => *n += 1,
                None => most.push((1, amount.unit)),
            }
        }
        most.into_iter()
            .max_by_key(|(n, _)| *n)
            .map(|(_, unit)| unit)
    }

    /// An answer to what they need says how good it is at that, and another
    /// one stands there for a reason or not at all.
    fn choose_between(&mut self, handed_back: &[String], seen: &Evidence) {
        let What::Choose(choose) = &mut self.what else {
            return;
        };
        for item in &mut choose.items {
            let is = worth::stems(&format!("{} {}", item.name, item.role));
            let name = item.name.clone();
            item.facts.retain(|(what, value)| {
                let figures = value.words().bytes().any(|b| b.is_ascii_digit());
                let said = worth::stems(value.words());
                let again = said.iter().filter(|word| is.contains(*word)).count();
                let echo = !figures && again > 0 && again * 3 >= said.len() * 2;
                if echo {
                    seen.note(format!("{name}, {what}: left out, for it only says once more what it is, and not how good it is at that"));
                }
                !echo
            });
        }
        let first = choose.items.first().map(|item| item.name.clone());
        choose.items.retain(|item| {
            let nothing = item.price.is_empty() && item.facts.is_empty();
            let goes =
                nothing && handed_back.contains(&item.name) && first.as_ref() != Some(&item.name);
            if goes {
                seen.note(format!(
                    "{}: left out, for nothing says what would make them take it instead",
                    item.name
                ));
            }
            !goes
        });
    }

    fn hold(&mut self, seen: &Evidence) {
        let mut handed_back = vec![];
        for item in self.items_mut() {
            item.all_mut(&mut |item| {
                let name = item.name.clone();
                for (what, value) in &mut item.facts {
                    if value.tell_only_what_is_known() {
                        seen.note(format!("{name}, {what}: left out where it says only that nothing is known of it"));
                    }
                }
                item.facts.retain(|(_, value)| !value.is_empty());
                let said = !item.why.is_empty();
                item.why = value::known_part(&item.why).unwrap_or_default();
                worth::said_plainly(&mut item.why);
                if said && item.why.is_empty() {
                    handed_back.push(name);
                }
            });
        }
        // What is said of two alike helps nobody to choose between them.
        let said: Vec<String> = self.items().iter().map(|i| i.why.clone()).collect();
        for item in self.items_mut() {
            let of = said.iter().filter(|why| **why == item.why);
            if !item.why.is_empty() && of.count() > 1 {
                seen.note(format!(
                    "{}, why: left out where another says the same",
                    item.name
                ));
                item.why.clear();
            }
        }
        let there = |page: &mut Option<Citation>| {
            *page = page.filter(|n| seen.page(*n).is_some());
        };
        let aside = matches!(self.what, What::Costs(_));
        let usual = self.money(seen);
        let usual = usual.as_deref();
        for item in self.items_mut() {
            item.all_mut(&mut |item| {
                there(&mut item.page);
                let (name, page) = (item.name.clone(), item.page);
                item.price.in_money(page, usual, seen);
                item.price.found(&name, page, seen, aside);
                item.rating.on_page(&format!("{name}, rating"), page, seen);
                for (what, value) in &mut item.facts {
                    value.found(&format!("{name}, {what}"), page, seen, aside);
                }
                if let Some(own) = seen.own(&name) {
                    let facts = item.facts.iter_mut().map(|(_, value)| value);
                    let all = facts.chain([&mut item.price]);
                    all.for_each(|value| value.rests_on(own, seen));
                }
            });
        }
        self.choose_between(&handed_back, seen);
        match &mut self.what {
            What::Set(set) | What::Costs(set) => {
                set.limit.in_money(Some(THEIRS), usual, seen);
                set.limit.found("limit", Some(THEIRS), seen, true);
            }
            What::Chart(chart) => {
                for row in &mut chart.rows {
                    there(&mut row.page);
                    row.value.found(&row.name, row.page, seen, false);
                }
                chart.rows.retain(|row| !row.value.is_empty());
            }
            What::Journey(journey) => {
                for way in &mut journey.ways {
                    there(&mut way.page);
                    way.price.in_money(way.page, usual, seen);
                    way.price.found(&way.by, way.page, seen, false);
                    for leg in &mut way.legs {
                        leg.leaves.found(&way.by, way.page, seen, false);
                        leg.lands.found(&way.by, way.page, seen, false);
                    }
                }
            }
            What::Days(days) => {
                for stop in days.days.iter_mut().flat_map(|d| &mut d.stops) {
                    there(&mut stop.page);
                    stop.price.in_money(stop.page, usual, seen);
                    stop.price.found(&stop.name, stop.page, seen, false);
                    stop.open
                        .on_page(&format!("{}, open", stop.name), stop.page, seen);
                    if let Some(own) = seen.own(&stop.name) {
                        stop.open.rests_on(own, seen);
                        stop.price.rests_on(own, seen);
                    }
                }
            }
            What::Works(works) => works.parts.iter_mut().for_each(|p| there(&mut p.page)),
            What::FindOut(find) => find.ends.iter_mut().for_each(|e| there(&mut e.page)),
            What::Steps(steps) => steps.steps.iter_mut().for_each(|s| there(&mut s.page)),
            _ => {}
        }
    }
}
