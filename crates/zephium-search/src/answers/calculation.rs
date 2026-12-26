use super::{text, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calculation {
    pub expression: String,
    pub result: String,
}

pub(super) fn read(row: &Value) -> Option<Calculation> {
    let expression = text(row, "expression", 256)?;
    let result = text(row, "result", 128)?;
    let formula = expression.strip_suffix('=')?.trim_end();
    let expected = crate::instant::sum(&formula.replace('−', "-"))?;
    if formula.contains('=') || result.replace('-', "−").replace(',', ".") != expected {
        return None;
    }
    Some(Calculation { expression, result })
}
