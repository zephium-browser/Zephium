//! Bounded fixed-point arithmetic for both the field and the workspace.
use serde::{Deserialize, Serialize};
pub type Formula = Vec<Op>;
/// Steps one formula may take.
pub const MAX_OPS: usize = 96;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Constant(i64),
    /// A number with decimals, in millionths.
    Millionths(i64),
    Control(u16),
    Value {
        source: u16,
        number: i64,
    },
    /// An amount written on the page, such as "$349.99", "€1.200" or
    /// "15.2 kWh/100 km", worked out exactly.
    Money {
        source: u16,
        text: String,
    },
    Field(String),
    /// What a worked out cell counts. It changes nothing in the sum.
    Unit(String),
    /// Rank the final row, only valid as a table pick.
    Least,
    Most,
    Add,
    Sub,
    Mul,
    Div,
    Le,
    Eq,
    If,
}

/// One whole unit. Amounts are exact to a millionth.
pub const ONE: i128 = 1_000_000;
const MAX_NEST: usize = 24;

/// Reads a written formula into the same short program the parts store.
pub fn parse(text: &str) -> Result<Formula, String> {
    read(text, false)
}

/// The same, where things are called by their names: `card.price * people`.
/// Each name becomes a [`Op::Field`].
pub fn parse_named(text: &str) -> Result<Formula, String> {
    read(text, true)
}

fn read(text: &str, names: bool) -> Result<Formula, String> {
    if text.len() > 2048 {
        return Err("the formula is too long".into());
    }
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        depth: 0,
        names,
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
        } else if c.is_alphabetic() {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
                .unwrap_or(rest.len());
            out.push(Token::Word(rest[..end].to_lowercase()));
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
    names: bool,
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
        let control = number("c").or_else(|| number("control"));
        if let Some(control) = control.filter(|_| !self.names) {
            return Ok(vec![Op::Control(control)]);
        }
        if self.names && !matches!(self.tokens.get(self.at), Some(Token::Mark("("))) {
            return Ok(vec![Op::Field(name.to_owned())]);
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
                    if out.len() > MAX_OPS {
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

pub fn calculate<E>(
    expr: &[Op],
    invalid: impl Fn() -> E,
    input: impl Fn(usize, &Op) -> Result<i128, E>,
) -> Result<i128, E> {
    evaluate(expr, invalid, input, |_| Ok(()))
}

pub(crate) fn evaluate<E>(
    expr: &[Op],
    invalid: impl Fn() -> E,
    input: impl Fn(usize, &Op) -> Result<i128, E>,
    mut inexact: impl FnMut(usize) -> Result<(), E>,
) -> Result<i128, E> {
    use Op::*;
    if expr.len() > MAX_OPS {
        return Err(invalid());
    }
    let mut stack = Vec::<i128>::with_capacity(expr.len());
    let pop = |s: &mut Vec<i128>| s.pop().ok_or_else(&invalid);
    for (i, op) in expr.iter().enumerate() {
        let n = match op {
            Unit(_) => continue,
            Constant(_) | Millionths(_) | Control(_) | Value { .. } | Money { .. } | Field(_) => {
                input(i, op)?
            }
            Least | Most => return Err(invalid()),
            If => {
                let no = pop(&mut stack)?;
                let yes = pop(&mut stack)?;
                if pop(&mut stack)? != 0 {
                    yes
                } else {
                    no
                }
            }
            Add | Sub | Mul | Div | Le | Eq => {
                let b = pop(&mut stack)?;
                let a = pop(&mut stack)?;
                match op {
                    Add => a.checked_add(b),
                    Sub => a.checked_sub(b),
                    Mul | Div => {
                        let (factor, divisor) = if *op == Mul { (b, ONE) } else { (ONE, b) };
                        let n = a.checked_mul(factor).ok_or_else(&invalid)?;
                        if n.checked_rem(divisor).ok_or_else(&invalid)? != 0 {
                            inexact(i)?;
                        }
                        n.checked_div(divisor)
                    }
                    Le => Some(i128::from(a <= b) * ONE),
                    Eq => Some(i128::from(a == b) * ONE),
                    _ => None,
                }
                .ok_or_else(&invalid)?
            }
        };
        stack.push(n);
    }
    if stack.len() != 1 {
        return Err(invalid());
    }
    pop(&mut stack)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let named = parse_named("Card.price * people").unwrap();
        assert!(named == vec![Field("card.price".into()), Field("people".into()), Mul]);
        assert!(parse("people * 2").is_err());
        assert!(parse("c1 >= 3 ? 1 : 0").is_ok() && parse("(c1 == 1 && c2 < 4) or c3").is_ok());
        for wrong in ["", "c1 +", "s4(349)", "launch(1)", "1 2", "(c1", "c1 ; 2"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(parse(&"(".repeat(500)).is_err() && parse(&"-".repeat(399)).is_err());
    }
}
