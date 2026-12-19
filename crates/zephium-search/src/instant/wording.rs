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
    // One decimal for familiar measures. Keep small values significant.
    if !full
        && let Ok(v) = s.parse::<f64>()
        && v.is_finite()
        && v.abs() >= 1.
        && v.abs() < 1e12
    {
        return format!("{v:.1}").trim_end_matches(".0").to_owned();
    }
    s.to_owned()
}
impl InstantAnswer {
    pub fn local(&self) -> String {
        self.display(sys_locale::get_locale().as_deref().unwrap_or("en"), false)
    }
    /// The window can request the underlying precision on expansion.
    pub fn display(&self, locale: &str, full: bool) -> String {
        let lang = locale.split(['-', '_']).next().unwrap_or("en");
        let index = match lang {
            "pl" => 1,
            "de" => 2,
            "es" => 3,
            "fr" => 4,
            _ => 0,
        };
        let place = |s: &str| place(s, index);
        let decimal = |s: String| if index == 0 { s } else { s.replace('.', ",") };
        let money = |s: String, code: &str| {
            let s = decimal(s);
            match (lang, code) {
                ("pl", "PLN") => format!("{s} zł"),
                ("en", "USD") => format!("${s}"),
                ("en", "GBP") => format!("£{s}"),
                ("en", "EUR") => format!("€{s}"),
                (_, "EUR") => format!("{s} €"),
                _ => format!("{s} {code}"),
            }
        };
        let cents = |n: i64| format!("{}.{:02}", n / 100, n % 100);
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
                format!("{} {unit}", decimal(number(n, full)))
            }
            Self::Sum(s) => decimal(s.clone()),
            Self::Date(d) => date(*d),
            Self::Days(n) => {
                let unit = if n.unsigned_abs() == 1 {
                    ["day", "dzień", "Tag", "día", "jour"]
                } else {
                    ["days", "dni", "Tage", "días", "jours"]
                };
                format!("{n} {}", unit[index])
            }
            Self::Currency {
                number,
                code,
                as_of,
            } => format!("{} · {}", money(number.clone(), code), date(*as_of)),
            Self::Amount { cents: n, code } => money(cents(*n), code),
            Self::Tip { tip, total } => format!(
                "{} {} · {} {}",
                decimal(cents(*tip)),
                ["tip", "napiwku", "Trinkgeld", "de propina", "de pourboire"][index],
                decimal(cents(*total)),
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
