use super::*;
use zephium_core::automations::{port::MAX_WATCH_TEXT, valid_selector, AutomationRefusal};

pub fn watch_text(
    bytes: &[u8],
    charset: Option<&str>,
    selector: Option<&str>,
) -> Result<String, AutomationRefusal> {
    if bytes.len() > DocLimits::GLANCE.input_bytes as usize
        || selector.is_some_and(|s| !valid_selector(s))
    {
        return Err(AutomationRefusal::Invalid);
    }
    let arena = decode::parse(bytes, charset, DocLimits::GLANCE);
    if arena.stopped || arena.lifted || arena.truncations.iter().next().is_some() {
        return Err(AutomationRefusal::Capacity);
    }
    let mut text = String::new();
    let mut matches = 0;
    collect(arena.node(0), selector, false, &mut matches, &mut text)?;
    if selector.is_some() && matches == 0 {
        return Err(AutomationRefusal::SelectorMissing);
    }
    if text.is_empty() {
        return Err(AutomationRefusal::ReadRefused);
    }
    Ok(text)
}

fn collect(
    n: NodeRef,
    selector: Option<&str>,
    selected: bool,
    matches: &mut usize,
    text: &mut String,
) -> Result<(), AutomationRefusal> {
    if n.is_text() {
        if selected {
            for word in n.text().split_whitespace().filter(|w| !timestamp(w)) {
                if text.len() + usize::from(!text.is_empty()) + word.len() > MAX_WATCH_TEXT {
                    return Err(AutomationRefusal::Capacity);
                }
                if !text.is_empty() {
                    text.push(' ')
                }
                text.push_str(word);
            }
        }
        return Ok(());
    }
    if hidden(&n)
        || chrome(&n)
        || matches!(
            n.tag(),
            "head" | "script" | "style" | "template" | "time" | "noscript" | "iframe"
        )
        || ["class", "id"]
            .iter()
            .filter_map(|k| n.attr(k))
            .flat_map(str::split_ascii_whitespace)
            .any(|s| matches!(s, "ads" | "ad" | "advertisement" | "timestamp"))
    {
        return Ok(());
    }
    let marks = marks(&n);
    if marks.has(Marks::SPONSORED) || marks.has(Marks::GENERATED) {
        return Ok(());
    }
    let matched = match selector {
        None => n.tag() == "body",
        Some(s) if s.starts_with('#') => !n.clipped("id") && n.attr("id") == Some(&s[1..]),
        Some(s) if s.starts_with('.') => {
            !n.clipped("class")
                && n.attr("class")
                    .is_some_and(|v| v.split_ascii_whitespace().any(|c| c == &s[1..]))
        }
        Some(s) => n.tag().eq_ignore_ascii_case(s),
    };
    *matches += usize::from(matched);
    for child in n.children() {
        collect(child, selector, selected || matched, matches, text)?;
    }
    Ok(())
}

fn timestamp(word: &str) -> bool {
    let bytes = word.as_bytes();
    let digits = |r: std::ops::Range<usize>| {
        bytes
            .get(r)
            .is_some_and(|s| s.iter().all(u8::is_ascii_digit))
    };
    (bytes.len() >= 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && digits(0..4)
        && digits(5..7)
        && digits(8..10)
        && (bytes.len() == 10
            || bytes.get(10) == Some(&b'T')
                && bytes[11..]
                    .iter()
                    .all(|c| c.is_ascii_digit() || b":.Z+-".contains(c))))
        || (matches!(bytes.len(), 5 | 8)
            && bytes[2] == b':'
            && digits(0..2)
            && digits(3..5)
            && (bytes.len() == 5 || bytes[5] == b':' && digits(6..8)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watches_semantic_changes_and_filters_noise() {
        let a=b"<main id=offer><p class=price>$19</p><time>Monday</time><aside class=ad>Buy!</aside> 2026-03-08T01:03:00Z</main><footer>outside</footer>";
        let b=b"<main id=offer><p class=price> $19 </p><time>Tuesday</time><aside class=ad>Gone</aside> 2026-03-09T01:04:00Z</main><footer>other</footer>";
        for s in ["#offer", ".price", "main"] {
            assert_eq!(watch_text(a, None, Some(s)).unwrap(), "$19");
            assert_eq!(watch_text(a, None, Some(s)), watch_text(b, None, Some(s)));
        }
        assert_eq!(watch_text(a, None, None).unwrap(), "$19 outside");
        assert_eq!(
            watch_text(a, None, Some("#missing")),
            Err(AutomationRefusal::SelectorMissing)
        );
        assert_eq!(
            watch_text(a, None, Some("p[x]")),
            Err(AutomationRefusal::Invalid)
        );
        assert_eq!(
            watch_text(b"<script>alert(1)</script>", None, None),
            Err(AutomationRefusal::ReadRefused)
        );
        assert_eq!(
            watch_text("x".repeat(MAX_WATCH_TEXT + 1).as_bytes(), None, None),
            Err(AutomationRefusal::Capacity)
        );
    }
}
