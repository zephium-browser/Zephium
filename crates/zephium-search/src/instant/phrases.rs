use super::*;

pub(super) fn extra(s: &str) -> Option<InstantAnswer> {
    static HEIGHT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([0-9]{1,3}) ?(?:ft|feet|') ?(1[01]|[0-9]) ?(?:in|inches|″|”) ?(?:to |in )?(cm|m)$",
        )
        .unwrap()
    });
    static TIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,3}(?:[.,][0-9]{1,2})?)% tip on ([0-9]{1,10}(?:[.,][0-9]{1,2})?)$")
            .unwrap()
    });
    static MARKUP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,10}(?:[.,][0-9]{1,2})?) ?(eur|usd|gbp|pln|zł|€|£) ?([+-]) ?([0-9]{1,3}(?:[.,][0-9]{1,2})?)%$").unwrap()
    });
    static FRACTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([0-9]{1,9})/([0-9]{1,9}) (?:of|von|z|de) ([0-9]{1,12}(?:[.,][0-9]{1,6})?)$")
            .unwrap()
    });
    if let Some(c) = HEIGHT.captures(s) {
        let inches = c[1].parse::<u32>().ok()? * 12 + c[2].parse::<u32>().ok()?;
        return Some(InstantAnswer::Measure {
            number: calculation::convert(&inches.to_string(), "in", &c[3])?,
            unit: c[3].into(),
        });
    }
    if let Some(c) = FRACTION.captures(s) {
        return sum(&format!("{} * {} / {}", &c[1], &c[3], &c[2])).map(InstantAnswer::Sum);
    }
    // Compute with hundredths throughout and round only the final charge.
    let cents = |v: &str| {
        let (a, b) = v.split_once([',', '.']).unwrap_or((v, ""));
        Some(a.parse::<i64>().ok()? * 100 + format!("{b:0<2}").parse::<i64>().ok()?)
    };
    if let Some(c) = TIP.captures(s) {
        let base = cents(&c[2])?;
        let tip = (base * cents(&c[1])? + 5000) / 10000;
        return Some(InstantAnswer::Tip {
            tip,
            total: base + tip,
        });
    }
    let c = MARKUP.captures(s)?;
    let rate = cents(&c[4])?;
    let factor = if &c[3] == "+" {
        10000 + rate
    } else {
        10000 - rate
    };
    if factor < 0 {
        return None;
    }
    let code = match &c[2] {
        "zł" => "PLN".into(),
        "€" => "EUR".into(),
        "£" => "GBP".into(),
        v => v.to_ascii_uppercase(),
    };
    Some(InstantAnswer::Amount {
        cents: (cents(&c[1])? * factor + 5000) / 10000,
        code,
    })
}

pub(super) fn difference(s: &str, now: &Zoned) -> Option<InstantAnswer> {
    let rest = s.strip_prefix("time difference ")?;
    let rest = rest.strip_prefix("between ").unwrap_or(rest);
    let mut found = None;
    for (i, _) in rest.match_indices(' ') {
        let a = &rest[..i];
        let b = strip(&rest[i + 1..], &["and ", "to "]);
        if let (Some(from), Some(to)) = (zone(a), zone(b)) {
            if found.is_some() {
                return None;
            }
            let seconds = now.with_time_zone(to).offset().seconds()
                - now.with_time_zone(from).offset().seconds();
            found = Some(InstantAnswer::Difference {
                from: a.into(),
                to: b.into(),
                minutes: seconds / 60,
            });
        }
    }
    found
}
