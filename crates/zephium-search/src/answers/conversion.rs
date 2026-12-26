use super::{text, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionKind {
    Units,
    Currency,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub kind: ConversionKind,
    pub from: String,
    pub from_unit: String,
    pub to: String,
    pub to_unit: String,
}

pub(super) fn number(amount: &str) -> bool {
    let unsigned = amount.strip_prefix(['-', '−', '+']).unwrap_or(amount);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let grouped = |whole: &str| {
        let Some(separator) = whole.chars().find(|c| !c.is_ascii_digit()) else {
            return digits(whole);
        };
        let mut parts = whole.split(separator);
        matches!(separator, ',' | '.' | ' ')
            && parts.next().is_some_and(|s| s.len() <= 3 && digits(s))
            && parts.all(|s| s.len() == 3 && digits(s))
    };
    if let Some((whole, fraction)) = unsigned.rsplit_once(['.', ',']) {
        let decimal = unsigned.as_bytes()[whole.len()] as char;
        if !whole.contains(decimal) {
            return grouped(whole) && digits(fraction);
        }
    }
    grouped(unsigned)
}

pub(super) fn read(row: &Value, kind: ConversionKind) -> Option<Conversion> {
    let quantity = |key| text(row, key, 64).filter(|s| number(s));
    let unit = |key| text(row, key, 96).filter(|s| s.chars().any(char::is_alphabetic));
    let from_unit = unit("from_unit")?;
    let to_unit = unit("to_unit")?;
    (from_unit != to_unit).then_some(Conversion {
        kind,
        from: quantity("from")?,
        from_unit,
        to: quantity("to")?,
        to_unit,
    })
}
