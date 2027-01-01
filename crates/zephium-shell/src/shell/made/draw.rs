//! What stands in each block, from what is known of it to the part that is
//! drawn. Nothing is worked out here.

use super::*;
use zephium_core::thing::{self, Kind};
use zephium_host::cards::runs::blocks::{about, Amount, Cell, Item, Place, Planned};
use zephium_host::cards::runs::regional;
use zephium_ui::parts::answer::{Dial, Setting};
use zephium_ui::parts::block::*;
use zephium_ui::parts::found::Shelf;
use zephium_ui::sign::Sign;

const TILE: f32 = 240.;
const TILES: f32 = 12.;
/// A control, and a block of figures or words.
const DIAL: f32 = 288.;
const PLAIN: f32 = 520.;
const LETTER: f32 = 600.;
/// Steps for the hands, with room for films along them.
const BY_HAND: f32 = 500.;
const ONE: f32 = 440.;
const MEASURE: f32 = 148.;
const COLUMN: f32 = 236.;
const DAY: f32 = 256.;
const DAYS: f32 = 28.;
const SKY: f32 = 76.;
const DRAWING: f32 = 1040.;

fn sign(sky: thing::Sky) -> Sign {
    use thing::Sky;
    match sky {
        Sky::Clear => Sign::Today,
        Sky::Broken => Sign::CloudSun,
        Sky::Cloudy => Sign::Cloud,
        Sky::Rain => Sign::Rain,
        Sky::Snow => Sign::Snow,
        Sky::Storm => Sign::Storm,
        Sky::Fog => Sign::Fog,
    }
}

/// "2027-03-12" as one says it: "Fri 12", or with its month.
fn day(date: &str, whole: bool) -> Option<String> {
    let date: jiff::civil::Date = date.get(..10)?.parse().ok()?;
    let shown = date.strftime(if whole { "%a %-d %B" } else { "%a %-d" });
    Some(shown.to_string())
}

/// Whether most of what stands in a column of a table are amounts. The first
/// one holds the names.
pub(super) fn is_of_figures(table: &blocks::Table, column: usize) -> bool {
    mostly(table, column, |cell| match cell {
        blocks::Value::Said { text, .. } => {
            blocks::figure(text).is_some() || blocks::lasts(text).is_some()
        }
        blocks::Value::Sum { .. } => true,
    })
}

/// Whether it is money or time, of which one wants to give little.
pub(super) fn is_spent(table: &blocks::Table, column: usize) -> bool {
    mostly(table, column, |cell| match cell {
        blocks::Value::Said { text, .. } => {
            blocks::priced(text).is_some() || blocks::lasts(text).is_some()
        }
        blocks::Value::Sum { .. } => false,
    })
}

fn mostly(table: &blocks::Table, column: usize, is: impl Fn(&blocks::Value) -> bool) -> bool {
    let Some(at) = column.checked_sub(1) else {
        return false;
    };
    let cells = table.rows.iter().filter_map(|row| row.cells.get(at));
    let (yes, no): (Vec<_>, Vec<_>) = cells.filter(|cell| !cell.is_empty()).partition(|c| is(c));
    yes.len() > no.len()
}

fn starts_with_a_figure(text: &str) -> bool {
    let after = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let figure = after.split_whitespace().next().unwrap_or_default();
    figure.starts_with(|c: char| c.is_ascii_digit())
}

/// Whether these follow each other day by day. Weeks that begin on a date are
/// called by their names.
fn by_day(days: &[blocks::Day]) -> bool {
    let date = |d: &blocks::Day| d.date.get(..10)?.parse::<jiff::civil::Date>().ok();
    let dates: Option<Vec<_>> = days.iter().map(date).collect();
    dates.is_some_and(|dates| {
        let mut two = dates.windows(2);
        two.all(|two| two[0].tomorrow().is_ok_and(|next| next == two[1]))
    })
}

fn val(cell: &Cell) -> Val {
    match cell {
        Cell::None => Val::None,
        Cell::Coming => Val::Coming,
        // What nobody vouches for says so itself.
        Cell::Is { text, guess, .. } if *guess && starts_with_a_figure(text) => {
            Val::Is(format!("about {}", regional(text)).into())
        }
        Cell::Is { text, .. } => Val::Is(regional(text).into()),
    }
}

/// Words of whoever put it up, with the figures in them as they are read here.
fn told(text: &str) -> SharedString {
    regional(text).into()
}

/// Whose word a price is, with the price as they have it.
fn with_own(mut of: Whose, own: SharedString) -> Whose {
    if !own.is_empty() {
        of.name = format!("{own}  \u{b7}  {}", of.name).into();
    }
    of
}

fn page(cell: &Cell) -> Option<u16> {
    match cell {
        Cell::Is { page, .. } => page.filter(|n| *n > 0),
        _ => None,
    }
}

/// Any of the parts, drawn or only measured.
enum Drawn {
    Kit(Kit),
    Compare(Compare),
    Duel(Duel),
    Amounts(Amounts),
    Sky(Sky),
    Tickets(Tickets),
    Days(Days),
    Works(Works),
    Choice(Choice),
    Places(Places),
    Fork(Fork),
    Letter(Letter),
    Steps(Steps),
    One(One),
    Films(Films),
    Pictures(Pictures),
    Curve(Curve),
    Table(Table),
    Due(Due),
    Dial(Dial, bool),
}

impl Drawn {
    fn size(&self, cx: &App) -> (f32, f32) {
        match self {
            Self::Kit(it) => (it.wide, it.height(cx)),
            Self::Compare(it) => (it.wide, it.height(cx)),
            Self::Duel(it) => (Duel::WIDE, it.height(cx)),
            Self::Amounts(it) => (it.wide, it.height()),
            Self::Sky(it) => (it.wide, it.height()),
            Self::Tickets(it) => (it.wide, it.height()),
            Self::Days(it) => (it.wide, it.height(cx)),
            Self::Works(it) => it.size(cx),
            Self::Choice(it) => (Choice::WIDE, it.height(cx)),
            Self::Places(it) => (it.wide, it.height()),
            Self::Fork(it) => (it.wide, it.height(cx)),
            Self::Letter(it) => (it.wide, it.height(cx)),
            Self::Steps(it) => (it.wide, it.height(cx)),
            Self::One(it) => (it.wide, it.height(cx)),
            Self::Films(it) => (it.wide(), it.height(cx)),
            Self::Pictures(it) => (Pictures::WIDE, it.height()),
            Self::Curve(it) => (Curve::WIDE, it.height()),
            Self::Table(it) => (it.wide, it.height()),
            Self::Due(it) => (it.wide(), it.height(cx)),
            Self::Dial(_, choice) => (DIAL, if *choice { 60. } else { 76. }),
        }
    }

    fn element(self, s: Scale) -> AnyElement {
        match self {
            Self::Kit(it) => it.into_any_element(),
            Self::Compare(it) => it.into_any_element(),
            Self::Duel(it) => it.into_any_element(),
            Self::Amounts(it) => it.into_any_element(),
            Self::Sky(it) => it.into_any_element(),
            Self::Tickets(it) => it.into_any_element(),
            Self::Days(it) => it.into_any_element(),
            Self::Works(it) => it.into_any_element(),
            Self::Choice(it) => it.into_any_element(),
            Self::Places(it) => it.into_any_element(),
            Self::Fork(it) => it.into_any_element(),
            Self::Letter(it) => it.into_any_element(),
            Self::Steps(it) => it.into_any_element(),
            Self::One(it) => it.into_any_element(),
            Self::Films(it) => it.into_any_element(),
            Self::Pictures(it) => it.into_any_element(),
            Self::Curve(it) => it.into_any_element(),
            Self::Table(it) => it.into_any_element(),
            Self::Due(it) => it.into_any_element(),
            Self::Dial(it, _) => div().w(s.at(DIAL)).child(it).into_any_element(),
        }
    }
}

/// The place kept for a part that is announced, as wide as it will be and
/// about as high, so that nothing moves when it comes.
pub(super) fn to_come(planned: &Planned, grand: bool, s: Scale) -> ToCome {
    let pieces = |n: usize| {
        let wide = n as f32 * TILE + (n as f32 - 1.) * TILES;
        (Form::Tiles(n), wide)
    };
    let days = 4. * DAY + 3. * DAYS;
    let (form, wide) = match &*planned.block {
        "choose" => (Form::First(3), Choice::WIDE),
        "set" => match planned.many {
            0 | 1 => pieces(4),
            many => pieces(columns(many, 5)),
        },
        "thing" => (Form::Tiles(1), ONE),
        "days" => (Form::Columns(4), days),
        "journey" | "weather" => (Form::Lines(2), PLAIN),
        "map" => (Form::Ground, super::ground::SIZE.0),
        "films" | "pictures" => (Form::First(2), Pictures::WIDE),
        "table" => (Form::Lines(7), PLAIN),
        "due" => (Form::Columns(3), PLAIN),
        "curve" => (Form::Ground, Curve::WIDE),
        "works" => (Form::Drawing, DRAWING),
        "compare" => (Form::Lines(5), Duel::WIDE),
        "steps" if !grand => (Form::Lines(4), BY_HAND),
        "steps" | "find_out" => (Form::Lines(4), LETTER),
        _ => (Form::Lines(4), PLAIN),
    };
    ToCome {
        title: planned.title.clone().into(),
        form,
        wide,
        scale: s,
    }
}

/// How many stand beside each other so that no row is left with one.
fn columns(count: usize, most: usize) -> usize {
    match count {
        0..=3 => count.max(1),
        4 => 4.min(most),
        5 | 6 => 3,
        7 | 8 => 4.min(most),
        9 => 3,
        _ => 5.min(most),
    }
}

/// How many pages are looked at for the picture of one thing.
const PAGES: usize = 3;

impl MadeView {
    pub(super) fn size(&self, made: &Made, cx: &App) -> (f32, f32) {
        let stills: Vec<Still> = self
            .seen_things(made)
            .map(|from| self.waits(&from))
            .collect();
        self.drawn(made, &stills, None, Scale(1.), cx).size(cx)
    }

    /// Whether there will be a picture there, before there is one.
    fn waits(&self, from: &(Vec<From>, bool)) -> Still {
        match from {
            (list, coming) if *coming || self.may_show(list) => Still::Coming,
            _ => Still::None,
        }
    }

    pub(super) fn draw(&mut self, at: usize, s: Scale, cx: &mut Context<Self>) -> AnyElement {
        let made = self.made[at].clone();
        if matches!(made.what, What::Map(_)) {
            self.prepare(&made, cx);
        }
        let things: Vec<_> = self.seen_things(&made).collect();
        // Of what is sold one sees all of it.
        let is_sold = |item: &Item| item.is().kind == Some(thing::Kind::Ware);
        let whole = made.items().iter().any(is_sold);
        let stills = things
            .iter()
            .map(|(list, coming)| match self.may_show(list) {
                false if *coming => Still::Coming,
                _ => self.look(list, whole, cx),
            });
        let stills: Vec<_> = stills.collect();
        let does = self.does(&made.id, cx);
        self.drawn(&made, &stills, does, s, cx).element(s)
    }

    /// Where the pictures of a block are looked for, in the order its things
    /// stand, and whether one may still come.
    pub(super) fn seen_things<'a>(
        &'a self,
        made: &'a Made,
    ) -> impl Iterator<Item = (Vec<From>, bool)> + 'a {
        let map = matches!(made.what, What::Map(_));
        let known = matches!(&made.what, What::Compare(compare) if compare.known);
        let items = made.items().iter().filter(move |_| !map && !known);
        let items = items.map(|item| self.pictures_of(item.is(), true));
        // What is on a map looks there as it does where it stands.
        let placed = map.then(|| self.board().places(made)).into_iter().flatten();
        let placed = placed.map(|place| self.pictures_of(&place.item, false));
        let stops = match &made.what {
            What::Days(days) => days.days.as_slice(),
            _ => &[],
        };
        let place = match &made.what {
            What::Days(days) => days.place.as_str(),
            _ => "",
        };
        let stops = stops
            .iter()
            .flat_map(|d| &d.stops)
            .map(move |stop| match stop.seen {
                true => self.pictures_of(&stop.item(place), false),
                false => (vec![], false),
            });
        let clips = self.board().shown(made).unwrap_or_default();
        let clips = clips.iter().map(|clip| {
            let all = clip.pictures.iter().map(From::of);
            (all.collect(), false)
        });
        items.chain(stops).chain(placed).chain(clips)
    }

    /// Only what shows this very thing: a page about it alone, whichever of
    /// those that were read, and what is generally known of it. A page about
    /// many shows any of them, and one would see the wrong hotel.
    fn pictures_of(&self, item: &Item, streets: bool) -> (Vec<From>, bool) {
        let board = self.board();
        let own = item.page.and_then(|n| usize::from(n).checked_sub(1));
        let own = own.and_then(|n| self.sources.get(n));
        let pages = own.into_iter().chain(&self.sources);
        let pages = pages.filter(|s| !s.entered && self.alone(&s.title, &item.name));
        let mut out: Vec<_> = pages
            .filter_map(|s| s.url.as_ref())
            .map(|url| From::Page(url.to_string()))
            .collect();
        let mut seen = HashSet::new();
        out.retain(|from| seen.insert(from.clone()));
        out.truncate(PAGES);
        let known = board.thing(item).into_iter().flat_map(|t| &t.pictures);
        let known = known.cloned().map(From::Picture);
        // Where nobody has a picture of a place, one sees where it is.
        let at = board.thing(item).and_then(|t| t.at);
        let around = at.filter(|_| streets).map(|(lat, lon)| From::Around {
            at: [lat, lon].map(|part| format!("{part:.5}")),
            dark: self.dark,
        });
        out.splice(0..0, board.seen(item).iter().map(From::of));
        // A page that tells of a city shows whatever it is about: a plane, a
        // chart. A page that sells a thing shows the thing.
        match item.kind {
            Some(Kind::Place | Kind::Person | Kind::Living) => {
                out.splice(0..0, known);
            }
            _ => out.extend(known),
        }
        out.extend(around);
        (out, board.seen_comes(item))
    }

    /// Whether a page with this title is about this one and none beside it.
    fn alone(&self, title: &str, name: &str) -> bool {
        let items = self.made.iter().flat_map(|made| made.items());
        let mut others = items.map(|i| i.is().name.as_str());
        about(title, name)
            && !blocks::ranks(title)
            && !others.any(|o| !about(o, name) && about(title, o))
    }

    fn drawn(
        &self,
        made: &Made,
        stills: &[Still],
        does: Option<Does>,
        s: Scale,
        cx: &App,
    ) -> Drawn {
        let board = self.board();
        // What is paid in another money stands in theirs, and as the page has
        // it small beside it.
        let val = |cell: &Cell| match board.theirs(cell) {
            Some(theirs) => Val::Is(regional(&theirs).into()),
            None => val(cell),
        };
        let own = |cell: &Cell| -> SharedString {
            let is_other = board.theirs(cell).is_some();
            let own = cell.text().filter(|_| is_other).map(regional);
            own.unwrap_or_default().into()
        };
        let name: SharedString = made.title.clone().into();
        let still = |n: usize| stills.get(n).cloned().unwrap_or(Still::None);
        let amount = |a: &Amount, page: Option<u16>| zephium_ui::parts::block::Amount {
            name: a.name.clone().into(),
            icon: self.whose(page).icon,
            value: val(&a.value),
            part: a.part,
            passes: a.passes,
            ..Default::default()
        };
        match &made.what {
            What::Set(set) | What::Costs(set) => {
                let plain = matches!(made.what, What::Costs(_));
                let worked = board.kit(made);
                let cols = columns(set.items.len(), 5) as f32;
                let wide = if plain {
                    PLAIN - 60.
                } else {
                    cols * TILE + (cols - 1.) * TILES
                };
                let piece = |(i, item): (usize, &Item)| {
                    let is = item.is();
                    let price = board.price(is);
                    let from = page(&price).or(is.page);
                    let count = board.value(&item.count, Some(made), Some(is));
                    let count = count.text().filter(|c| *c != "1").map(str::to_owned);
                    let times = |price: Val| match (&count, price) {
                        (Some(n), Val::Is(price)) => Val::Is(format!("{n} × {price}").into()),
                        (_, price) => price,
                    };
                    let why = match (plain, &count) {
                        (true, Some(_)) if is.why.is_empty() => val_text(&times(val(&price))),
                        (true, Some(_)) => {
                            format!("{}  ·  {}", val_text(&times(val(&price))), is.why)
                        }
                        _ => is.why.clone(),
                    };
                    let (called, code) = blocks::called(&is.name);
                    Piece {
                        role: item.role.clone().into(),
                        name: called.into(),
                        code: code.into(),
                        why: told(&why),
                        price: match plain {
                            true => val(&board.amount_of(made, item)),
                            false => times(val(&price)),
                        },
                        of: with_own(self.whose(from), own(&price)),
                        picture: still(i),
                        among: (item.now, item.others.len() + 1),
                        wide: TILE,
                        high: 0.,
                        shelf: Shelf::default(),
                        id: i,
                        does: does.clone(),
                        scale: s,
                    }
                };
                let left = worked.left.as_ref().map(|(amount, over)| {
                    let theirs = board.in_theirs(amount);
                    let amount = regional(theirs.as_deref().unwrap_or(amount));
                    format!("{amount} {}", if *over { "over" } else { "left" })
                });
                // What is left is less than that while one of them has no price.
                let unpriced = match worked.unpriced {
                    0 => None,
                    1 => Some("one has no price yet".to_owned()),
                    n => Some(format!("{n} have no price yet")),
                };
                let beside: Vec<_> = left.into_iter().chain(unpriced).collect();
                Drawn::Kit(Kit {
                    name,
                    sum: Sum {
                        says: "in all".into(),
                        comes_to: val(&worked.total),
                        left: beside.join(", ").into(),
                        over: worked.left.is_some_and(|(_, over)| over),
                    },
                    pieces: set.items.iter().enumerate().map(piece).collect(),
                    shares: if set.items.len() > 1 {
                        worked.shares
                    } else {
                        vec![]
                    },
                    checks: { worked.checks.into_iter() }
                        .map(|(says, holds)| Check {
                            says: says.into(),
                            holds,
                        })
                        .collect(),
                    plain,
                    over: None,
                    wide,
                    scale: s,
                })
            }
            What::Compare(compare) => {
                let of = compare.items.iter().enumerate().map(|(i, item)| Held {
                    name: blocks::called(&item.name).0.into(),
                    code: blocks::called(&item.name).1.into(),
                    note: match item.role.is_empty() {
                        true => told(&item.why),
                        false => told(&item.role),
                    },
                    why: told(&item.why),
                    picture: still(i),
                    icon: self.whose(item.page).icon,
                });
                let rows = board.rows(made).into_iter().map(|row| Measure {
                    loud: blocks::key(&row.name) == "price",
                    name: row.name.into(),
                    cells: { row.cells.iter() }
                        .map(|cell| Measured {
                            value: val(&cell.value),
                            note: own(&cell.value),
                            part: cell.part,
                            best: cell.best,
                            ..Measured::default()
                        })
                        .collect(),
                });
                let of: Vec<_> = of.collect();
                let rows: Vec<_> = rows.collect();
                if let Ok(mut of) = <[Held; 2]>::try_from(of.clone()) {
                    // A hole beside a picture says that something is missing.
                    if of.iter().any(|held| held.picture.is_none()) {
                        of.iter_mut().for_each(|held| held.picture = Still::None);
                    }
                    return Drawn::Duel(Duel {
                        name,
                        of,
                        by: rows,
                        per: told(&compare.per),
                        taken: board.taken(made),
                        does,
                        wide: Duel::WIDE,
                        scale: s,
                    });
                }
                Drawn::Compare(Compare {
                    id: 0,
                    name,
                    of,
                    by: rows,
                    taken: board.taken(made),
                    wide: MEASURE + COLUMN * compare.items.len() as f32,
                    does,
                    scale: s,
                })
            }
            What::Choose(choose) => {
                let pick = |(i, item): (usize, &Item)| {
                    let price = board.price(item);
                    let sky = board.sky_of(&choose.items, &choose.then, i).into_iter();
                    let facts = item.facts.iter().map(|(name, value)| {
                        (name.clone(), board.value(value, Some(made), Some(item)))
                    });
                    let away = board.away(made, item);
                    let away = away.map(|(name, far)| {
                        let text = blocks::distance(far);
                        let value = Cell::Is {
                            text,
                            page: None,
                            guess: false,
                        };
                        (name, value)
                    });
                    let facts = sky
                        .chain(away)
                        .chain(facts)
                        .map(|(name, value)| (name.into(), val(&value)));
                    let (called, code) = blocks::called(&item.name);
                    Pick {
                        name: called.into(),
                        code: code.into(),
                        role: told(&item.role),
                        why: told(&item.why),
                        rating: val(&board.value(&item.rating, None, Some(item))),
                        of: self.whose(page(&price).or(item.page)),
                        price: val(&price),
                        own: own(&price),
                        facts: facts.collect(),
                        picture: still(i),
                    }
                };
                Drawn::Choice(Choice {
                    name,
                    all: choose.items.iter().enumerate().map(pick).collect(),
                    per: choose.per.clone().into(),
                    taken: choose.taken,
                    does,
                    scale: s,
                })
            }
            What::Map(_) => Drawn::Places(self.map(made, name, stills, does, s)),
            What::Curve(curve) => {
                let course = board.course(made).unwrap_or_default();
                let all = course.lines.iter().flatten().map(|(amount, _)| *amount);
                let most = all.clone().fold(0., f64::max);
                let least = all.fold(0., f64::min);
                let high = |amount: f64| ((amount - least) / (most - least).max(1e-9)) as f32;
                let at_most = course
                    .lines
                    .iter()
                    .flatten()
                    .find(|(amount, _)| *amount == most);
                let ends: Vec<_> = course.lines.iter().filter_map(|line| line.last()).collect();
                let lines = curve
                    .lines
                    .iter()
                    .zip(&course.lines)
                    .map(|(line, points)| Course {
                        name: told(&line.name),
                        points: { points.iter() }
                            .map(|(amount, said)| (high(*amount), told(said)))
                            .collect(),
                    });
                Drawn::Curve(Curve {
                    name,
                    lines: lines.collect(),
                    steps: course.names.iter().map(|name| told(name)).collect(),
                    meets: course.meets,
                    // It stands at the end of a line already, if it is there.
                    most: { at_most.filter(|most| !ends.contains(most)) }
                        .map_or("".into(), |(_, said)| told(said)),
                    scale: s,
                })
            }
            What::Table(table) => {
                let value = |cell: &blocks::Value| board.value(cell, Some(made), None);
                let order = self.sorted.get(&made.id).copied();
                let says = &self.head.says;
                let rows = self.ordered(table, order);
                let all = self.open.contains_key(&made.id) || rows.len() <= Table::FIRST + 2;
                // The one that is told of over it is never among the rest.
                let told_of = |at: &usize| says.contains(&table.rows[*at].name);
                let told_of = rows.iter().position(told_of).map_or(0, |at| at + 1);
                let first = if all {
                    rows.len()
                } else {
                    Table::FIRST.max(told_of)
                };
                let entry = |at: &usize| Entry {
                    at: *at,
                    name: told(&table.rows[*at].name),
                    cells: table.rows[*at]
                        .cells
                        .iter()
                        .map(|cell| val(&value(cell)))
                        .collect(),
                    opens: self.address_of(table.rows[*at].page).is_some(),
                    lit: says.contains(&table.rows[*at].name),
                };
                let figures = (0..table.columns.len()).map(|column| is_of_figures(table, column));
                Drawn::Table(Table {
                    name,
                    columns: table.columns.iter().map(|column| told(column)).collect(),
                    more: rows.len() - first,
                    rows: rows[..first].iter().map(entry).collect(),
                    figures: figures.collect(),
                    by: order,
                    wide: PLAIN.max(190. * table.columns.len() as f32),
                    does,
                    scale: s,
                })
            }
            What::Films(_) => {
                let clips = board.shown(made).unwrap_or_default().iter();
                let film = |(n, clip): (usize, &blocks::Clip)| Film {
                    title: clip.title.clone().into(),
                    by: clip.by.iter().map(|by| by.clone().into()).collect(),
                    length: clip.length.clone().into(),
                    picture: still(n),
                };
                let of = made.of.split('.').next().unwrap_or_default();
                let of = board.block(of).map(|made| &made.what);
                Drawn::Films(Films {
                    name,
                    tall: matches!(of, Some(What::Steps(_))),
                    all: clips.enumerate().map(film).collect(),
                    does,
                    scale: s,
                })
            }
            What::Pictures(_) => {
                let clips = board.shown(made).unwrap_or_default().iter();
                let clips = clips.enumerate().filter(|(n, _)| !still(*n).is_none());
                let shot = |(n, clip): (usize, &blocks::Clip)| Shot {
                    at: n,
                    title: clip.title.clone().into(),
                    site: clip.site.clone().into(),
                    picture: still(n),
                    shape: match clip.shape {
                        0 => 4. / 3.,
                        shape => shape as f32 / 100.,
                    },
                };
                Drawn::Pictures(Pictures {
                    name,
                    all: clips.map(shot).collect(),
                    does,
                    scale: s,
                })
            }
            What::Chart(chart) => {
                let (rows, line) = board.amounts(made);
                let rows = rows.iter().zip(&chart.rows);
                Drawn::Amounts(Amounts {
                    name,
                    all: rows.map(|(a, row)| amount(a, row.page)).collect(),
                    line: line.map(|l| (l.at, regional(&l.says).into())),
                    wide: PLAIN,
                    scale: s,
                })
            }
            What::Weather(ask) => {
                let known = board.weather(&ask.place, &ask.from);
                let days = known.map_or(vec![], |w| w.days.clone());
                let days = days.iter().map(|d| SkyDay {
                    name: day(&d.date, false).unwrap_or_default().into(),
                    sign: sign(d.sky),
                    low: d.low,
                    high: d.high,
                    rain: d.rain,
                });
                let days: Vec<_> = days.collect();
                let coming = made.wants().iter().any(|w| board.comes(w));
                let usual = known.is_some_and(|w| w.usual);
                let says = match (known.is_some(), coming, usual) {
                    (true, _, true) if ask.says.is_empty() => {
                        "What these days are usually like".into()
                    }
                    (true, _, true) => format!("Usually. {}", regional(&ask.says)).into(),
                    (false, false, _) => "Nobody could say just now".into(),
                    _ => told(&ask.says),
                };
                Drawn::Sky(Sky {
                    place: ask.place.clone().into(),
                    says,
                    usual,
                    wide: (days.len().max(4) as f32 * SKY).min(SKY * 10.),
                    days,
                    coming,
                    scale: s,
                })
            }
            What::Journey(journey) => {
                let leg = |leg: &blocks::Leg| Leg {
                    day: day(&leg.day, true)
                        .unwrap_or_else(|| leg.day.clone())
                        .into(),
                    leaves: val(&board.value(&leg.leaves, None, None)),
                    from: leg.from.clone().into(),
                    lands: val(&board.value(&leg.lands, None, None)),
                    to: leg.to.clone().into(),
                    takes: leg.takes.clone().into(),
                    stops: leg.stops.clone().into(),
                };
                let all = journey.ways.iter().map(|way| {
                    let price = board.value(&way.price, Some(made), None);
                    let notes = [own(&price), told(&way.note)];
                    let notes = notes.iter().filter(|n| !n.is_empty());
                    let notes: Vec<_> = notes.map(|n| n.as_str()).collect();
                    Ticket {
                        by: Whose {
                            name: way.by.clone().into(),
                            icon: self.whose(way.page).icon,
                        },
                        price: val(&price),
                        note: notes.join("  \u{b7}  ").into(),
                        legs: way.legs.iter().map(leg).collect(),
                        shelf: Shelf::default(),
                    }
                });
                Drawn::Tickets(Tickets {
                    name,
                    all: all.collect(),
                    taken: journey.taken,
                    wide: PLAIN,
                    does,
                    scale: s,
                })
            }
            What::Days(days) => {
                let mut n = 0;
                let by_day = by_day(&days.days);
                // What the pins of a map beside it say.
                let map = self.made.iter().find(|other| {
                    let shows = match &other.what {
                        What::Map(map) => &map.shows,
                        _ => return false,
                    };
                    shows.contains(&made.id) && self.mapped(other)
                });
                let pins = map.map_or(vec![], |map| board.places(map));
                let pin = |nth: usize| {
                    let is = |p: &&Place| p.block == made.id && p.nth == nth;
                    let pin = pins.iter().find(is).filter(|p| p.at.is_some())?;
                    Some(pin.number? + 1)
                };
                let all = days.days.iter().map(|d| {
                    let sky = board.weather(&days.place, &d.date).and_then(|w| {
                        let day = w.days.iter().find(|w| w.date == d.date)?;
                        Some((sign(day.sky), format!("{:.0}°", day.high).into()))
                    });
                    let stops = d.stops.iter().map(|stop| {
                        n += 1;
                        let price = board.value(&stop.price, Some(made), None);
                        Stop {
                            at: stop.at.clone().into(),
                            name: stop.name.clone().into(),
                            why: told(&stop.why),
                            picture: still(n - 1),
                            number: pin(n - 1),
                            price: val_text(&val(&price)).into(),
                            open: val_text(&val(&board.value(&stop.open, Some(made), None))).into(),
                        }
                    });
                    let stops = stops.collect();
                    let name = match (day(&d.date, false), d.name.as_str()) {
                        (Some(day), "") => day,
                        (Some(day), name) if name.chars().count() < 12 => format!("{day}  {name}"),
                        (Some(day), _) if by_day => day,
                        (_, name) => name.to_owned(),
                    };
                    Day {
                        name: name.into(),
                        about: told(&d.about),
                        sky,
                        stops,
                    }
                });
                let all: Vec<_> = all.collect();
                let cols = columns(all.len(), 5).max(all.len().min(5)) as f32;
                let days = Days {
                    name,
                    days: all,
                    wide: cols * DAY + (cols - 1.) * DAYS,
                    does,
                    scale: s,
                };
                Drawn::Days(days.sized())
            }
            What::Works(works) => Drawn::Works(self.works(made, works, name, does, s).grown(cx)),
            What::FindOut(find) => {
                let (asks, end, said) = find.stands();
                let said = said.into_iter();
                Drawn::Fork(Fork {
                    name,
                    said: said.map(|(q, r)| (told(&q.asks), told(&r.says))).collect(),
                    asks: asks.map(|q| told(&q.asks)).unwrap_or_default(),
                    how: asks.map(|q| told(&q.how)).unwrap_or_default(),
                    answers: asks.map_or(vec![], |q| {
                        q.answers.iter().map(|a| told(&a.says)).collect()
                    }),
                    picture: Still::None,
                    end: end.map(|end| ForkEnd {
                        says: told(&end.says),
                        does: told(&end.does),
                        of: self.whose(end.page),
                    }),
                    wide: PLAIN,
                    does,
                    scale: s,
                })
            }
            What::Steps(steps) => {
                let steps_of = steps.steps.iter().map(|step| StepOf {
                    does: told(&step.does),
                    how: told(&step.how),
                    code: step.code.clone().into(),
                    of: self.whose(step.page),
                });
                let is_typed = steps
                    .steps
                    .iter()
                    .any(|step| !step.code.is_empty() && !StepOf::is_said(&step.code));
                Drawn::Steps(Steps {
                    name,
                    steps: steps_of.collect(),
                    done: steps.done,
                    // What they came for is as wide as the sentence over it.
                    wide: match is_typed || self.grand(made) {
                        true => LETTER,
                        false => BY_HAND,
                    },
                    does,
                    scale: s,
                })
            }
            What::Due(due) => {
                let today = jiff::Zoned::now().date();
                let on = |day: jiff::civil::Date| -> SharedString {
                    let form = match day.year() == today.year() {
                        true => "%a %-d %B",
                        false => "%a %-d %B %Y",
                    };
                    day.strftime(form).to_string().into()
                };
                let first = due.first().unwrap_or(today);
                let id = self.made.iter().position(|m| m.id == made.id).unwrap_or(0);
                let dial = due.open.then(|| {
                    let [min, max] = due.range(today);
                    let span = (max - min) as f32;
                    let month = |n: i64| -> SharedString {
                        let day = today
                            .checked_add(jiff::Span::new().days(n - blocks::Due::number(today)));
                        let day = day.unwrap_or(today).strftime("%-d %B").to_string();
                        day.into()
                    };
                    let (block, mover) = (made.id.clone(), self.mover.clone());
                    let mover = mover.filter(|_| does.is_some());
                    Dial {
                        id: id as u16,
                        name: due.says.clone().into(),
                        setting: Setting::Along {
                            at: (blocks::Due::number(first) - min) as f32 / span,
                            shown: on(first),
                            ends: (month(min), month(max)),
                            step: 1. / span,
                        },
                        change: Rc::new(move |to: f32, _: &mut Window, cx: &mut App| {
                            let to = min + (to * span).round() as i64;
                            if let Some(mover) = &mover {
                                let _ = mover
                                    .update(cx, |this, cx| this.turn(&block, Turn::Set(to), cx));
                            }
                        }),
                        scale: s,
                    }
                });
                let begins = (!due.open).then(|| DueDay {
                    when: on(first),
                    name: due.says.clone().into(),
                    note: "".into(),
                    of: Whose::default(),
                });
                let main = usize::from(begins.is_some());
                let then = due.then.iter().map(|falls| DueDay {
                    when: due.day(falls).map(on).unwrap_or_default(),
                    name: told(&falls.name),
                    note: told(&falls.note),
                    of: self.whose(falls.page),
                });
                Drawn::Due(Due {
                    name,
                    days: begins.into_iter().chain(then).collect(),
                    main,
                    dial,
                    does,
                    scale: s,
                })
            }
            What::Letter(letter) => Drawn::Letter(Letter {
                to: letter.to.clone().into(),
                subject: letter.subject.clone().into(),
                body: letter.body.clone().into(),
                copied: self.copied.as_ref().is_some_and(|(of, _)| *of == made.id),
                wide: LETTER,
                does,
                scale: s,
            }),
            What::Thing(one) => {
                let item = one.item.is();
                let known = board.thing(item);
                let said = |of: fn(&zephium_core::thing::Thing) -> &String| {
                    known.map(|t| of(t).clone()).unwrap_or_default()
                };
                let facts = item.facts.iter().map(|(name, value)| {
                    let value = board.value(value, Some(made), Some(item));
                    (name.clone().into(), val(&value))
                });
                let more = known.into_iter().flat_map(|t| &t.facts);
                let more = more.map(|(name, value)| (name.clone().into(), value.clone().into()));
                let price = board.price(item);
                let mut of = self.whose(item.page);
                if of.name.is_empty()
                    && let Some(credit) = known.and_then(|t| t.from.first())
                {
                    of.name = credit.name.clone().into();
                }
                let (called, code) = blocks::called(&item.name);
                Drawn::One(One {
                    id: 0,
                    name: called.into(),
                    code: code.into(),
                    what: match item.why.is_empty() {
                        true => said(|t| &t.what).into(),
                        false => item.why.clone().into(),
                    },
                    words: said(|t| &t.words).into(),
                    price: val(&price),
                    picture: still(0),
                    facts: facts.chain(more).take(6).collect(),
                    of: with_own(of, own(&price)),
                    wide: ONE,
                    does,
                    scale: s,
                })
            }
            What::Control(control) => {
                let (view, block) = (does.is_some(), made.id.clone());
                let span = (control.max - control.min).max(1) as f32;
                let along = |n: i64| (n - control.min) as f32 / span;
                let shown = |n: i64| {
                    let at = blocks::Control {
                        value: n,
                        ..control.clone()
                    };
                    SharedString::from(board.setting(&at))
                };
                // What it counts is said once, at the value itself.
                let bare = |n: i64| {
                    let said = shown(n).to_string();
                    let unit = blocks::Control {
                        value: n,
                        unit: String::new(),
                        ..control.clone()
                    };
                    match said.starts_with(|c: char| c.is_ascii_digit()) {
                        true => SharedString::from(board.setting(&unit)),
                        false => said.into(),
                    }
                };
                let choice = !control.choices.is_empty();
                let setting = match choice {
                    true => Setting::Choice {
                        names: control.choices.iter().map(|c| c.clone().into()).collect(),
                        chosen: (along(control.value) * (control.choices.len() - 1) as f32).round()
                            as usize,
                    },
                    false => Setting::Along {
                        at: along(control.value),
                        shown: shown(control.value),
                        ends: (bare(control.min), bare(control.max)),
                        step: control.step as f32 / span,
                    },
                };
                let (min, choices) = (control.min, choice);
                let mover = self.mover.clone().filter(|_| view);
                let change = Rc::new(move |to: f32, _: &mut Window, cx: &mut App| {
                    let to = match choices {
                        true => to as i64 * 1_000_000,
                        false => min + (to * span) as i64,
                    };
                    if let Some(mover) = &mover {
                        let _ = mover.update(cx, |this, cx| this.turn(&block, Turn::Set(to), cx));
                    }
                });
                let id = self.made.iter().position(|m| m.id == made.id).unwrap_or(0);
                Drawn::Dial(
                    Dial {
                        id: id as u16,
                        name: control.says.clone().into(),
                        setting,
                        change,
                        scale: s,
                    },
                    choice,
                )
            }
        }
    }

    /// What there is to say of a part, for whoever opens it.
    fn more(&self, part: &blocks::Node) -> SharedString {
        match part.more.is_empty() {
            true => part.what.clone().into(),
            false => part.more.clone().into(),
        }
    }

    fn works(
        &self,
        made: &Made,
        works: &blocks::Works,
        name: SharedString,
        does: Option<Does>,
        s: Scale,
    ) -> Works {
        let mut groups: Vec<SharedString> = vec![];
        for part in works.parts.iter().filter(|p| !p.group.is_empty()) {
            if !groups.iter().any(|g| **g == *part.group) {
                groups.push(part.group.clone().into());
            }
        }
        let place = |id: &str| works.parts.iter().position(|p| p.id == id.trim());
        let parts = works.parts.iter().map(|p| Node {
            name: p.name.clone().into(),
            what: p.what.clone().into(),
            group: groups.iter().position(|g| **g == *p.group),
        });
        let ways = works.ways.iter().filter_map(|w| {
            Some(WorksWay {
                from: place(&w.from)?,
                to: place(&w.to)?,
                says: w.says.clone().into(),
            })
        });
        let steps = works.steps.iter().filter_map(|step| {
            let at = match step.at.split_once('>') {
                None => Spot::Part(place(&step.at)?),
                Some((a, b)) => {
                    let (a, b) = (a.trim(), b.trim());
                    Spot::Way(works.ways.iter().position(|w| w.from == a && w.to == b)?)
                }
            };
            // Where nothing is shown word for word, the part tells of itself.
            let tells = match at {
                Spot::Part(n) if step.holds.is_empty() => self.more(&works.parts[n]),
                _ => SharedString::default(),
            };
            Some(Case {
                at: Some(at),
                says: step.says.clone().into(),
                holds: step.holds.clone().into(),
                tells,
                of: Whose::default(),
            })
        });
        let part = |(n, part): (usize, &blocks::Node)| Case {
            at: Some(Spot::Part(n)),
            says: match part.what.is_empty() {
                true => part.name.clone().into(),
                false => part.what.clone().into(),
            },
            tells: self.more(part),
            of: self.whose(part.page),
            ..Case::default()
        };
        let mut case: Vec<Case> = steps.collect();
        if case.is_empty() {
            case = works.parts.iter().enumerate().map(part).collect();
        }
        let step = self.steps.get(&made.id).copied();
        let came = step.map_or(1., |(_, at)| {
            (at.elapsed().as_secs_f32() / follows().as_secs_f32()).min(1.)
        });
        let open = self.open.get(&made.id);
        let open = open.and_then(|n| Some(part((*n, works.parts.get(*n)?))));
        Works {
            name,
            parts: parts.collect(),
            ways: ways.collect(),
            groups: groups.clone(),
            case,
            example: works.example.clone().into(),
            step: step.map_or(0, |(n, _)| n),
            came,
            open,
            wide: DRAWING,
            does,
            scale: s,
        }
    }
}

fn val_text(value: &Val) -> String {
    value.known().map(|v| v.to_string()).unwrap_or_default()
}
