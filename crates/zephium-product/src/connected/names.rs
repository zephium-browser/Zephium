//! Short names. A program says the last letters of an id instead of all 26.
use super::Refusal;

/// The shortest ending, of four letters or more, that means only this one.
pub(super) fn short(id: &str, all: &[String]) -> String {
    let tail = |n: usize| &id[id.len().saturating_sub(n)..];
    let n = (4..id.len())
        .find(|&n| {
            all.iter()
                .filter(|o| o.as_str() != id)
                .all(|o| !o.ends_with(tail(n)))
        })
        .unwrap_or(id.len());
    tail(n).to_ascii_lowercase()
}

/// The one that ends like that. Never a guess between two.
pub(super) fn pick<'a>(name: &str, all: &'a [String]) -> Result<Option<&'a String>, Refusal> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() < 4 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Ok(None);
    }
    let mut found = all.iter().filter(|id| id.ends_with(&name));
    let first = found.next();
    if found.next().is_some() {
        let ids = all.iter().filter(|id| id.ends_with(&name)).take(8);
        return Err(Refusal::Ambiguous {
            ids: ids.map(|id| short(id, all)).collect(),
        });
    }
    Ok(first)
}

#[test]
fn a_short_name_means_one_thing_or_is_refused() {
    let all = ["01AAAA7K2Q", "01BBBB7K2Q", "01CCCC9999"].map(String::from);
    assert_eq!(short(&all[2], &all), "9999");
    assert_eq!(short(&all[0], &all), "a7k2q");
    assert_eq!(pick("a7k2q", &all), Ok(Some(&all[0])));
    assert_eq!(
        pick("7k2q", &all),
        Err(Refusal::Ambiguous {
            ids: vec!["a7k2q".into(), "b7k2q".into()]
        })
    );
    for wrong in ["k2q", "", "8888", "%", "7k2q' or 1=1"] {
        assert_eq!(pick(wrong, &all), Ok(None), "{wrong}");
    }
}
