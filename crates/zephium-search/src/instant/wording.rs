use super::figures::{marks, written};
use super::*;

fn place(name: &str, index: usize) -> String {
    let labels = match name {
        "poland" | "polska" | "polsce" | "polen" | "polonia" => {
            Some(["Poland", "Polska", "Polen", "Polonia", "Pologne"])
        }
        "london" | "londres" | "londyn" | "londynie" => {
            Some(["London", "Londyn", "London", "Londres", "Londres"])
        }
        "tokyo" | "tokio" => Some(["Tokyo", "Tokio", "Tokio", "Tokio", "Tokyo"]),
        "warsaw" | "warszawa" | "warszawie" | "varsovie" => {
            Some(["Warsaw", "Warszawa", "Warschau", "Varsovia", "Varsovie"])
        }
        "new york" | "nowym jorku" | "nyc" => Some([
            "New York",
            "Nowy Jork",
            "New York",
            "Nueva York",
            "New York",
        ]),
        _ => None,
    };
    if let Some(labels) = labels {
        return labels[index].into();
    }
    match name {
        "pst sf" | "pst in sf" | "sf" => "San Francisco".into(),

        "pst" | "pdt" | "pt" | "et" | "est" | "edt" | "cet" | "cest" | "gmt" | "utc" | "uk" => {
            name.to_uppercase()
        }
        _ => name
            .rsplit('/')
            .next()
            .unwrap_or(name)
            .split([' ', '_'])
            .map(|s| {
                let mut chars = s.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}
fn number(s: &str, full: bool) -> String {
    // Two decimals for familiar measures. Keep small values significant.
    if !full
        && let Ok(v) = s.parse::<f64>()
        && v.is_finite()
        && v.abs() >= 1.
        && v.abs() < 1e12
    {
        let n = format!("{v:.2}");
        return n.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    s.to_owned()
}
fn cents(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}

impl InstantAnswer {
    /// A sum in the money the person pays with, as round as a rate of another
    /// day allows, and written as they do: "2,540 zł".
    pub fn rough(&self) -> Option<String> {
        let Self::Currency {
            number,
            code,
            as_of,
        } = self
        else {
            return None;
        };
        let sum: f64 = number.parse().ok()?;
        let step = 10f64.powi((sum.abs().max(1.).log10().floor() as i32 - 2).max(0));
        let said = Self::Currency {
            number: format!("{:.0}", (sum / step).round() * step),
            code: code.clone(),
            as_of: *as_of,
        };
        let said = said.local();
        let said = said.split(" · ").next()?;
        let home = crate::Home::get().filter(|home| home.currency == *code);
        let sign = home.and_then(|home| home.signs.into_iter().next());
        Some(said.replace(code, sign.as_deref().unwrap_or(code)))
    }

    /// In the person's language, with the numbers as their region writes them.
    pub fn local(&self) -> String {
        self.local_with(marks())
    }

    fn local_with(&self, marks: (char, char)) -> String {
        let locale = sys_locale::get_locale();
        self.worded(locale.as_deref().unwrap_or("en"), false, marks)
    }
    /// The window can request the underlying precision on expansion. Without
    /// a region, the language says how numbers look.
    pub fn display(&self, locale: &str, full: bool) -> String {
        let marks = match locale.split(['-', '_']).next() {
            Some("de" | "es") => (',', '.'),
            Some("pl" | "fr") => (',', '\u{a0}'),
            _ => ('.', ','),
        };
        self.worded(locale, full, marks)
    }
    fn worded(&self, locale: &str, full: bool, marks: (char, char)) -> String {
        let lang = locale.split(['-', '_']).next().unwrap_or("en");
        let index = match lang {
            "pl" => 1,
            "de" => 2,
            "es" => 3,
            "fr" => 4,
            _ => 0,
        };
        let place = |s: &str| place(s, index);
        let figure = |s: &str| written(s, marks);
        let money = |s: String, code: &str| {
            let s = figure(&s);
            match (lang, code) {
                ("pl", "PLN") => format!("{s} zł"),
                ("en", "USD") => format!("${s}"),
                ("en", "GBP") => format!("£{s}"),
                ("en", "EUR") => format!("€{s}"),
                (_, "EUR") => format!("{s} €"),
                _ => format!("{s} {code}"),
            }
        };
        let date = |d: Date| match index {
            1 | 2 => d.strftime("%d.%m.%Y").to_string(),
            3 | 4 => d.strftime("%d/%m/%Y").to_string(),
            _ => d.strftime("%b %-d, %Y").to_string(),
        };
        let time = |c: &Clock| {
            let t = c.local.split_once(' ').map_or(c.local.as_str(), |(_, t)| t);
            if matches!(locale, "en-US" | "en_US")
                && let Some((h, m)) = t.split_once(':')
                && let Ok(hour) = h.parse::<u8>()
            {
                return format!(
                    "{}:{m} {}",
                    (hour + 11) % 12 + 1,
                    if hour < 12 { "am" } else { "pm" }
                );
            }
            t.to_owned()
        };
        match self {
            Self::Measure { number: n, unit } => {
                let unit = unit.replace(
                    "US cup",
                    [
                        "US cup",
                        "szklanka amerykańska",
                        "US-Tasse",
                        "taza estadounidense",
                        "tasse américaine",
                    ][index],
                );
                format!("{} {unit}", figure(&number(n, full)))
            }
            Self::Sum(s) => figure(s),
            Self::Date(d) => date(*d),
            Self::Days(n) => {
                let unit = if n.unsigned_abs() == 1 {
                    ["day", "dzień", "Tag", "día", "jour"]
                } else {
                    ["days", "dni", "Tage", "días", "jours"]
                };
                format!("{} {}", figure(&n.to_string()), unit[index])
            }
            Self::Currency {
                number,
                code,
                as_of,
            } => format!("{} · {}", money(number.clone(), code), date(*as_of)),
            Self::Amount { cents: n, code } => money(cents(*n), code),
            Self::Tip { tip, total } => format!(
                "{} {} · {} {}",
                figure(&cents(*tip)),
                ["tip", "napiwku", "Trinkgeld", "de propina", "de pourboire"][index],
                figure(&cents(*total)),
                ["total", "razem", "insgesamt", "en total", "au total"][index]
            ),
            Self::Difference { from, to, minutes } => {
                let n = minutes.abs();
                let mut gap = format!("{} h", n / 60);
                if n % 60 != 0 {
                    gap += &format!(" {} min", n % 60)
                }
                format!(
                    "{} {}{gap} · {}",
                    place(to),
                    if *minutes < 0 { "−" } else { "+" },
                    place(from)
                )
            }
            Self::Time {
                zone,
                from,
                origin,
                destination,
                day_change,
            } => {
                let stamp = |clock: &Clock| {
                    let mut stamp = time(clock);
                    if (full || day_change.unsigned_abs() > 1)
                        && let Some((day, _)) = clock.local.split_once(' ')
                        && let Ok(d) = day.parse::<Date>()
                    {
                        stamp += &format!(", {}", date(d))
                    }
                    stamp
                };
                let mut text = format!("{} {}", place(zone), stamp(destination));
                if !full && day_change.unsigned_abs() == 1 {
                    let when = if *day_change > 0 {
                        [
                            "next day",
                            "następnego dnia",
                            "am nächsten Tag",
                            "al día siguiente",
                            "le lendemain",
                        ]
                    } else {
                        [
                            "previous day",
                            "poprzedniego dnia",
                            "am Vortag",
                            "el día anterior",
                            "la veille",
                        ]
                    };
                    text += &format!(", {}", when[index])
                }
                if let (Some(a), Some(c)) = (from, origin) {
                    text += &format!(" · {} {}", place(a), stamp(c));
                }
                text
            }
        }
    }
}

/// The short labels stay separate so the field can fit both sides of a
/// conversion and copy just the answer. A copied number has nothing
/// between its thousands, so that it can be worked with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quick {
    pub from: Option<(String, String)>,
    pub label: String,
    pub value: String,
    pub copy: String,
}

impl InstantAnswer {
    pub fn quick(&self, input: &str) -> Quick {
        let marks = marks();
        let local = self.local_with(marks);
        let bare = |number: &str| number.replace('.', &marks.0.to_string());
        let mut card = Quick {
            from: None,
            label: String::new(),
            value: local.clone(),
            copy: local,
        };
        match self {
            Self::Time {
                from,
                zone,
                origin,
                destination,
                day_change,
            } => {
                let stamp = |name: &str, clock: &Clock| {
                    let mut label = place(name, 0);
                    if *day_change != 0
                        && let Some((date, _)) = clock.local.split_once(' ')
                        && let Ok(d) = date.parse::<Date>()
                    {
                        label += &d.strftime(" · %a %d %b").to_string();
                    }
                    let value = clock
                        .local
                        .split_once(' ')
                        .map_or(&clock.local[..], |(_, t)| t);
                    (label, value.to_owned())
                };
                card.from = origin
                    .as_ref()
                    .map(|time| stamp(from.as_deref().unwrap_or("Local time"), time));
                (card.label, card.value) = stamp(zone, destination);
                card.copy.clone_from(&card.value);
                if *day_change != 0 {
                    card.copy += &format!(" · {}", card.label);
                }
            }
            Self::Measure { .. } | Self::Currency { .. } => {
                let money = matches!(self, Self::Currency { .. });
                let source = normalized(input)
                    .and_then(|s| {
                        let (number, unit, _) = pair(&s)?;
                        let label = if money {
                            unit.to_uppercase()
                        } else if let Some(degrees) =
                            super::unit(unit).filter(|u| u.starts_with('°'))
                        {
                            degrees.to_owned()
                        } else {
                            unit.to_owned()
                        };
                        Some(format!("{} {label}", written(&number, marks)))
                    })
                    .unwrap_or_else(|| input.trim().to_owned());
                card.from = Some(("From".into(), source));
                card.label = "To".into();
                if let Self::Currency {
                    number: amount,
                    as_of,
                    ..
                } = self
                {
                    card.label = as_of.strftime("Rate on %d %b %Y").to_string();
                    card.value = card.value.split(" · ").next().unwrap_or_default().into();
                    card.copy = bare(amount);
                }
                if let Self::Measure { number: n, .. } = self {
                    card.copy = bare(&number(n, false));
                }
            }
            Self::Date(d) => card.label = d.strftime("%A").to_string(),
            // Not cut out of the sentence: a region may put a space inside a
            // number.
            Self::Tip { tip, total } => {
                card.from = Some(("Tip".into(), written(&cents(*tip), marks)));
                card.label = "Total".into();
                card.value = written(&cents(*total), marks);
                card.copy = bare(&cents(*total));
            }
            Self::Sum(s) => card.copy = bare(&s.trim_start_matches("≈ ").replace('−', "-")),
            Self::Days(n) => card.copy = n.to_string(),
            Self::Amount { cents: n, .. } => card.copy = bare(&cents(*n)),
            Self::Difference { .. } => {}
        }
        card
    }
}
