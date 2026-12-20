use jiff::{civil::DateTime, tz::TimeZone};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clock {
    pub local: String,
    pub offset: String,
}

pub fn time(at: &str, from: &str, to: &str) -> Result<(Clock, Clock, i32), &'static str> {
    let zone = |s: &str| TimeZone::get(s).map_err(|_| "Use IANA zone names");
    let local = at
        .parse::<DateTime>()
        .map_err(|_| "Use local YYYY-MM-DDTHH:MM")?;
    between(local, zone(from)?, zone(to)?)
}
pub(crate) fn clock(z: &jiff::Zoned) -> Clock {
    Clock {
        local: z.strftime("%Y-%m-%d %H:%M").to_string(),
        offset: z.offset().to_string(),
    }
}

pub(crate) fn between(
    local: DateTime,
    from: TimeZone,
    to: TimeZone,
) -> Result<(Clock, Clock, i32), &'static str> {
    let origin = from.to_ambiguous_zoned(local).unambiguous().map_err(|_| {
        "That wall time is skipped or occurs twice. Ask which instant was intended."
    })?;
    let destination = origin.with_time_zone(to);
    let days = origin
        .date()
        .until((jiff::Unit::Day, destination.date()))
        .map_err(|_| "Invalid date")?
        .get_days();
    Ok((clock(&origin), clock(&destination), days))
}

// Ratios to metres, grams, litres and kelvin. The gallon is US liquid.
pub fn convert(value: &str, from: &str, to: &str) -> Option<String> {
    let unit = |name: &str| {
        Some(match name.trim_start_matches('°') {
            "mi" => (0, 1609.344, 0.),
            "mm" => (0, 0.001, 0.),
            "ml" => (3, 0.001, 0.),
            "h" => (4, 3600., 0.),
            "min" => (4, 60., 0.),
            "s" => (4, 1., 0.),
            "km" => (0, 1000., 0.),
            "m" => (0, 1., 0.),
            "cm" => (0, 0.01, 0.),
            "ft" => (0, 0.3048, 0.),
            "in" => (0, 0.0254, 0.),
            "kg" => (1, 1000., 0.),
            "lb" => (1, 453.59237, 0.),
            "g" => (1, 1., 0.),
            "oz" => (1, 28.349523125, 0.),
            "C" => (2, 1., 273.15),
            "F" => (2, 5. / 9., 459.67),
            "K" => (2, 1., 0.),
            "L" => (3, 1., 0.),
            "US cup" => (3, 0.2365882365, 0.),
            "gal" => (3, 3.785411784, 0.),
            _ => return None,
        })
    };
    let (a, scale, bias) = unit(from)?;
    let (b, divisor, shift) = unit(to)?;
    let n = value.parse::<f64>().ok()?;
    let base = (n + bias) * scale;
    (a == b && n.abs() <= 1e12 && (a != 2 || base >= 0.)).then_some(())?;
    let result = base / divisor - shift;
    let shown = if result.abs() < 1e-10 {
        "0".into()
    } else if result.abs() < 0.0001 {
        format!("{result:.6e}")
    } else {
        format!("{result:.8}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Some(shown)
}
