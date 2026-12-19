//! Formulas as a person would write them, and the exact decimals they are
//! worked out in: `s4("$349.99") <= c2`, `c1 * 15.2 / 100 * s3("€0,39")`.
//! `cN` is a control, `sN("...")` an amount copied from source N.
use super::answer::{Formula, Op};

/// One whole unit. Amounts are exact to a millionth.
pub(super) const ONE: i128 = 1_000_000;
const MAX_NEST: usize = 24;

/// An amount as a page writes it: "$349.99", "€1.200", "0,398 €/kWh",
/// "15.2 kWh/100 km". `None` when it holds no number, or two.
pub(super) fn amount(text: &str) -> Option<i128> {
    // "per 100 km" is the measure, not a second number.
    let lower = text.to_lowercase();
    let text = ["/100", "/ 100", "per 100", "pro 100", "auf 100"]
        .iter()
        .find_map(|per| lower.find(per).filter(|at| *at > 0))
        .and_then(|at| text.get(..at))
        .unwrap_or(text);
    // Spaces that group thousands belong to the number: "12 000 km".
    let joined: String = {
        let chars: Vec<char> = text.chars().collect();
        chars
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
                let groups = (matches!(c, '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}') || **c == ' ')
                    && *i > 0
                    && digit(i - 1)
                    && (1..=3).all(|n| digit(i + n))
                    && !digit(i + 4);
                !groups
            })
            .map(|(_, c)| *c)
            .collect()
    };
    let mut runs = joined
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter(|run| run.bytes().any(|b| b.is_ascii_digit()));
    let digits = runs.next()?.trim_matches(['.', ',']);
    if runs.next().is_some() {
        return None;
    }
    if joined
        .split_once(digits)
        .is_some_and(|(_, rest)| by_measure(digits, rest))
    {
        return decimal(digits);
    }
    let (whole, fraction) = match digits.rfind(['.', ',']) {
        None => (digits, ""),
        Some(at) => {
            let (head, tail) = (&digits[..at], &digits[at + 1..]);
            let both = digits.contains('.') && digits.contains(',');
            let once = digits.matches(['.', ',']).count() == 1;
            // Three digits after a lone mark group thousands, unless
            // nothing stands before it.
            if tail.len() != 3 || both || (once && head == "0") {
                (head, tail)
            } else {
                (digits, "")
            }
        }
    };
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    if whole.len() > 12 || fraction.len() > 6 || (whole.is_empty() && fraction.is_empty()) {
        return None;
    }
    let units = if whole.is_empty() {
        0
    } else {
        whole.parse::<i128>().ok()?
    };
    let parts = format!("{fraction:0<6}").parse::<i128>().ok()?;
    Some(units * ONE + parts)
}

/// Whether a lone mark before three digits is a decimal one, told by what
/// the price is for: "1.659 €/l", "0,289 EUR per kWh".
pub(super) fn by_measure(digits: &str, rest: &str) -> bool {
    let head = digits.split(['.', ',']).next().unwrap_or("");
    if digits.len() != head.len() + 4 || head.len() != 1 {
        return false;
    }
    let rest = rest.to_lowercase();
    let Some((_, unit)) = ["/", " per ", " pro "]
        .iter()
        .find_map(|p| rest.split_once(p))
    else {
        return false;
    };
    matches!(
        unit.trim_start().split(|c: char| !c.is_alphabetic()).next(),
        Some("l" | "kwh" | "litre" | "liter" | "gallon" | "gal" | "km" | "mile")
    )
}

/// Digits whose one mark is a decimal one.
pub(super) fn decimal(digits: &str) -> Option<i128> {
    let (head, tail) = digits.split_once(['.', ','])?;
    let parts = format!("{tail:0<6}").parse::<i128>().ok()?;
    Some(head.parse::<i128>().ok()? * ONE + parts)
}

fn grouped(head: &str) -> String {
    let mut number = String::new();
    for (i, d) in head.chars().enumerate() {
        if i > 0 && (head.len() - i).is_multiple_of(3) {
            number.push(',');
        }
        number.push(d);
    }
    number
}

/// An amount with every decimal it has, two at least when it has any.
pub(super) fn exact(value: i128) -> Option<String> {
    let (head, tail) = (value / ONE, format!("{:06}", value % ONE));
    let tail = tail.trim_end_matches('0');
    let head = (value >= 0).then(|| grouped(&head.to_string()))?;
    Some(if tail.is_empty() {
        head
    } else {
        format!("{head}.{tail:0<2}")
    })
}

/// The nearest whole number, halves away from zero.
pub(super) fn whole(value: i128) -> Option<i64> {
    let half = if value < 0 { -ONE / 2 } else { ONE / 2 };
    i64::try_from(value.checked_add(half)? / ONE).ok()
}

/// A calculated value for a table cell: whole, unless the fraction matters.
pub(super) fn shown(value: i128, unit: &str) -> Option<String> {
    if value % ONE == 0 || value.abs() >= 100 * ONE {
        return whole(value).map(|n| n.to_string());
    }
    let cents = (value.abs() + ONE / 200) / (ONE / 100);
    let number = format!(
        "{}{}.{:02}",
        if value < 0 { "−" } else { "" },
        cents / 100,
        cents % 100
    );
    let unit = unit.trim();
    Some(match unit {
        "" => number,
        "EUR" => format!("€{number}"),
        "USD" => format!("${number}"),
        "GBP" => format!("£{number}"),
        _ => format!("{number} {unit}"),
    })
}

/// A calculated value written out with its unit, as a person would write it.
pub(super) fn written(value: i128, unit: &str, language: &str) -> Option<String> {
    let bare = shown(value, "")?;
    let digits = bare.trim_start_matches(['-', '−']);
    let (head, tail) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    Some(with_unit(value, &(grouped(head) + tail), unit, language))
}

pub(super) fn precise(value: i128, unit: &str, language: &str, close: bool) -> Option<String> {
    let mut magnitude = value.checked_abs()?;
    if !close && matches!(unit, "EUR" | "USD" | "GBP" | "€" | "$" | "£") {
        let cent = ONE / 100;
        magnitude = magnitude.checked_add(cent / 2)? / cent * cent;
    }
    let digits = exact(magnitude)?;
    Some(with_unit(value, &digits, unit, language))
}

pub(super) fn setting(ticks: i64, decimals: u8, unit: &str, language: &str) -> String {
    let factor = 10_u64.pow(u32::from(decimals));
    let n = ticks.unsigned_abs();
    let mut digits = grouped(&(n / factor).to_string());
    if decimals > 0 {
        digits.push_str(&format!(
            ".{:0width$}",
            n % factor,
            width = usize::from(decimals)
        ));
    }
    let unit = match (ticks == factor as i64, unit.trim()) {
        (true, "people") => "person",
        (true, "nights") => "night",
        (true, "days") => "day",
        _ => unit,
    };
    with_unit(i128::from(ticks), &digits, unit, language)
}

fn with_unit(value: i128, number: &str, unit: &str, language: &str) -> String {
    let sign = if value < 0 { "−" } else { "" };
    let unit = unit.trim();
    let (money, per) = unit.split_once('/').unwrap_or((unit, ""));
    let symbol = match money.trim() {
        "EUR" | "€" => "€",
        "USD" | "$" => "$",
        "GBP" | "£" => "£",
        _ => {
            let number = super::money::display("", number, language);
            return match unit {
                "" => format!("{sign}{number}"),
                "%" => format!("{sign}{number}%"),
                _ => format!("{sign}{number} {unit}"),
            };
        }
    };
    let amount = super::money::display(symbol, number, language);
    if per.is_empty() {
        format!("{sign}{amount}")
    } else {
        format!("{sign}{amount}/{}", per.trim())
    }
}

/// Reads a written formula into the same short program the parts store.
pub(super) fn parse(text: &str) -> Result<Formula, String> {
    if text.len() > 2048 {
        return Err("the formula is too long".into());
    }
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        depth: 0,
    };
    let formula = parser.either()?;
    match parser.tokens.get(parser.at) {
        None => Ok(formula),
        Some(t) => Err(format!("unexpected {t} in \"{}\"", short(text))),
    }
}

fn short(text: &str) -> String {
    text.chars().take(80).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(i128),
    Word(String),
    Text(String),
    Mark(&'static str),
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(_) => f.write_str("number"),
            Self::Word(w) => f.write_str(&short(w)),
            Self::Text(_) => f.write_str("quoted text"),
            Self::Mark(m) => f.write_str(m),
        }
    }
}

const MARKS: [&str; 18] = [
    "<=", ">=", "==", "!=", "&&", "||", "<", ">", "=", "+", "-", "*", "/", "(", ")", ",", "?", ":",
];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
        } else if matches!(c, '"' | '\'' | '“') {
            let close = if c == '“' { '”' } else { c };
            let inner = &rest[c.len_utf8()..];
            let end = inner.find(close).ok_or("a quote is not closed")?;
            out.push(Token::Text(inner[..end].to_owned()));
            rest = &inner[end + close.len_utf8()..];
        } else if c.is_ascii_digit() {
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(rest.len());
            let (head, tail) = rest[..end].split_once('.').unwrap_or((&rest[..end], ""));
            let number = (head.len() <= 12 && tail.len() <= 6)
                .then(|| format!("{tail:0<6}").parse::<i128>().ok())
                .flatten()
                .and_then(|parts| Some(head.parse::<i128>().ok()? * ONE + parts))
                .ok_or("a number is too long")?;
            rest = &rest[end..];
            if let Some(after) = rest.strip_prefix('%') {
                out.push(Token::Number(number / 100));
                rest = after;
            } else {
                out.push(Token::Number(number));
            }
        } else if c.is_ascii_alphabetic() {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            out.push(Token::Word(rest[..end].to_ascii_lowercase()));
            rest = &rest[end..];
        } else if let Some(mark) = MARKS.iter().find(|m| rest.starts_with(**m)) {
            out.push(Token::Mark(mark));
            rest = &rest[mark.len()..];
        } else {
            return Err(format!("\"{c}\" has no place in a formula"));
        }
        if out.len() > 400 {
            return Err("the formula is too long".into());
        }
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn take(&mut self, mark: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Mark(m)) if *m == mark);
        self.at += usize::from(found);
        found
    }
    fn word(&mut self, word: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Word(w)) if w == word);
        self.at += usize::from(found);
        found
    }
    fn need(&mut self, mark: &str) -> Result<(), String> {
        if self.take(mark) {
            return Ok(());
        }
        Err(format!("a formula is missing {mark}"))
    }
    fn either(&mut self) -> Result<Formula, String> {
        self.depth += 1;
        if self.depth > MAX_NEST {
            return Err("the formula is nested too deeply".into());
        }
        let mut left = self.both()?;
        while self.take("||") || self.word("or") {
            left = truth(left);
            left.extend(truth(self.both()?));
            left.push(Op::Add);
        }
        if self.take("?") {
            let yes = self.either()?;
            self.need(":")?;
            let no = self.either()?;
            left.extend(yes);
            left.extend(no);
            left.push(Op::If);
        }
        self.depth -= 1;
        Ok(left)
    }
    fn both(&mut self) -> Result<Formula, String> {
        let mut left = self.compared()?;
        while self.take("&&") || self.word("and") {
            left = truth(left);
            left.extend(truth(self.compared()?));
            left.push(Op::Mul);
        }
        Ok(left)
    }
    fn compared(&mut self) -> Result<Formula, String> {
        let left = self.sum()?;
        let Some(Token::Mark(mark)) = self.tokens.get(self.at).cloned() else {
            return Ok(left);
        };
        if !matches!(mark, "<=" | ">=" | "<" | ">" | "=" | "==" | "!=") {
            return Ok(left);
        }
        self.at += 1;
        let right = self.sum()?;
        // a < b is "not b <= a"; the program has only "at most" and "equal".
        let (mut first, second) = if matches!(mark, ">=" | "<") {
            (right, left)
        } else {
            (left, right)
        };
        first.extend(second);
        first.push(match mark {
            "=" | "==" | "!=" => Op::Eq,
            _ => Op::Le,
        });
        Ok(if matches!(mark, "<" | ">" | "!=") {
            not(first)
        } else {
            first
        })
    }
    fn sum(&mut self) -> Result<Formula, String> {
        let mut left = self.product()?;
        loop {
            let op = if self.take("+") {
                Op::Add
            } else if self.take("-") {
                Op::Sub
            } else {
                return Ok(left);
            };
            left.extend(self.product()?);
            left.push(op);
        }
    }
    fn product(&mut self) -> Result<Formula, String> {
        let mut left = self.one()?;
        loop {
            let op = if self.take("*") {
                Op::Mul
            } else if self.take("/") {
                Op::Div
            } else {
                return Ok(left);
            };
            left.extend(self.one()?);
            left.push(op);
        }
    }
    fn arguments(&mut self) -> Result<Vec<Formula>, String> {
        self.need("(")?;
        let mut list = vec![self.either()?];
        while self.take(",") {
            list.push(self.either()?);
        }
        self.need(")")?;
        Ok(list)
    }
    fn one(&mut self) -> Result<Formula, String> {
        let token = self
            .tokens
            .get(self.at)
            .cloned()
            .ok_or("a formula ends too soon")?;
        self.at += 1;
        match token {
            Token::Number(n) => Ok(vec![constant(n)?]),
            Token::Mark("(") => {
                let inner = self.either()?;
                self.need(")")?;
                Ok(inner)
            }
            Token::Mark("-") => {
                let mut out = vec![Op::Constant(0)];
                out.extend(self.one()?);
                out.push(Op::Sub);
                Ok(out)
            }
            Token::Word(name) => self.named(&name),
            other => Err(format!("unexpected {other} in a formula")),
        }
    }
    fn named(&mut self, name: &str) -> Result<Formula, String> {
        let number = |prefix: &str| {
            name.strip_prefix(prefix)
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|n| n.parse::<u16>().ok())
        };
        if let Some(source) = number("s").or_else(|| number("source")) {
            self.need("(")?;
            let Some(Token::Text(text)) = self.tokens.get(self.at).cloned() else {
                return Err(format!(
                    "write {name}(\"$349.99\") with the amount in quotes"
                ));
            };
            self.at += 1;
            self.need(")")?;
            return Ok(vec![Op::Money { source, text }]);
        }
        if let Some(control) = number("c").or_else(|| number("control")) {
            return Ok(vec![Op::Control(control)]);
        }
        let mut list = self.arguments()?;
        match (name, list.len()) {
            ("if", 3) => {
                let mut out = std::mem::take(&mut list[0]);
                out.append(&mut list[1]);
                out.append(&mut list[2]);
                out.push(Op::If);
                Ok(out)
            }
            ("not", 1) => Ok(not(list.remove(0))),
            ("and" | "or", 2..) => {
                let op = if name == "and" { Op::Mul } else { Op::Add };
                let mut parts = list.into_iter().map(truth);
                let mut out = parts.next().unwrap_or_default();
                for part in parts {
                    out.extend(part);
                    out.push(op.clone());
                }
                Ok(out)
            }
            ("min" | "max", 2..) => {
                let mut parts = list.into_iter();
                let mut best = parts.next().unwrap_or_default();
                for next in parts {
                    let (a, b) = if name == "min" {
                        (&best, &next)
                    } else {
                        (&next, &best)
                    };
                    let mut out = a.clone();
                    out.extend(b.iter().cloned());
                    out.push(Op::Le);
                    out.extend(best.iter().cloned());
                    out.extend(next.iter().cloned());
                    out.push(Op::If);
                    if out.len() > super::answer::MAX_OPS {
                        return Err("the formula is too long".into());
                    }
                    best = out;
                }
                Ok(best)
            }
            ("round", 1) => Ok(list.remove(0)),
            _ => Err(format!(
                "a formula knows cN, sN(\"...\"), if(a, b, c), min, max, and, or, not; not {}",
                short(name)
            )),
        }
    }
}

fn constant(n: i128) -> Result<Op, String> {
    if n % ONE == 0 {
        i64::try_from(n / ONE).map(Op::Constant)
    } else {
        i64::try_from(n).map(Op::Millionths)
    }
    .map_err(|_| "a number is too long".into())
}

fn not(mut formula: Formula) -> Formula {
    formula.extend([Op::Constant(0), Op::Eq]);
    formula
}

/// 1 or 0, so that "and" and "or" can be worked out as numbers.
fn truth(formula: Formula) -> Formula {
    if matches!(formula.last(), Some(Op::Le | Op::Eq)) {
        return formula;
    }
    not(not(formula))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worked_out_cell_is_written_with_its_unit() {
        for (value, unit, text) in [
            (1740, "EUR", "€1,740"),
            (294, "EUR", "€294"),
            (-56, "USD", "−$56"),
            (2220, "kWh", "2,220 kWh"),
            (1234567, "", "1,234,567"),
        ] {
            assert_eq!(written(value * ONE, unit, "en").as_deref(), Some(text));
        }
        assert_eq!(written(6_290_000, "EUR", "en").as_deref(), Some("€6.29"));
    }

    #[test]
    fn amounts_are_read_as_pages_write_them() {
        for (text, millionths) in [
            ("$349.99", Some(349_990_000)),
            ("€1.200", Some(1_200_000_000)),
            ("1,200 EUR", Some(1_200_000_000)),
            ("$1,234.00", Some(1_234_000_000)),
            ("1.234,56 €", Some(1_234_560_000)),
            ("0,398 €/kWh", Some(398_000)),
            ("39,8 Cent", Some(39_800_000)),
            ("15.2 kWh/100 km", Some(15_200_000)),
            ("12 000 km", Some(12_000_000_000)),
            ("from €45.", Some(45_000_000)),
            ("2 nights for €160", None),
            ("free", None),
        ] {
            assert_eq!(amount(text), millionths, "{text}");
        }
    }

    #[test]
    fn written_formulas_become_the_stored_program() {
        use Op::*;
        let price = || Money {
            source: 4,
            text: "$349.99".into(),
        };
        assert!(
            parse("if(s4(\"$349.99\") <= c2, 1, 2)").unwrap()
                == vec![price(), Control(2), Le, Constant(1), Constant(2), If]
        );
        assert!(
            parse("c1 * 0.5 + 2").unwrap()
                == vec![Control(1), Millionths(500_000), Mul, Constant(2), Add]
        );
        assert!(parse("c1 > 3").unwrap() == vec![Control(1), Constant(3), Le, Constant(0), Eq]);
        assert!(parse("c1 >= 3 ? 1 : 0").is_ok() && parse("(c1 == 1 && c2 < 4) or c3").is_ok());
        for wrong in ["", "c1 +", "s4(349)", "launch(1)", "1 2", "(c1", "c1 ; 2"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(parse(&"(".repeat(500)).is_err() && parse(&"-".repeat(399)).is_err());
    }

    #[test]
    fn small_results_keep_their_cents() {
        assert_eq!(shown(9_424_000, "EUR").as_deref(), Some("€9.42"));
        assert_eq!(shown(630_400_000, "EUR").as_deref(), Some("630"));
        assert_eq!(shown(25 * ONE, "").as_deref(), Some("25"));
        assert_eq!(whole(349_990_000), Some(350));
    }
}
