//! Which parts of a line of code are its own words, quoted text, numbers or
//! asides. It reads one line at a time and knows only what most languages
//! share, which is enough to find one's way and costs nothing.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Told {
    #[default]
    Plain,
    Word,
    Quoted,
    Value,
    /// A comment.
    Aside,
}

const WORDS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "crate",
    "def",
    "default",
    "defer",
    "delete",
    "do",
    "elif",
    "else",
    "enum",
    "except",
    "export",
    "extends",
    "extern",
    "final",
    "finally",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "go",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "interface",
    "is",
    "lambda",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "namespace",
    "new",
    "not",
    "of",
    "package",
    "private",
    "protected",
    "protocol",
    "pub",
    "public",
    "raise",
    "readonly",
    "ref",
    "return",
    "select",
    "static",
    "struct",
    "super",
    "switch",
    "throw",
    "trait",
    "try",
    "type",
    "typeof",
    "union",
    "unsafe",
    "use",
    "using",
    "var",
    "void",
    "where",
    "while",
    "with",
    "yield",
];

const VALUES: &[&str] = &[
    "true",
    "false",
    "null",
    "undefined",
    "nil",
    "None",
    "True",
    "False",
    "self",
    "this",
    "Self",
];

/// How comments to the end of a line begin.
fn aside(language: &str) -> &'static [&'static str] {
    match language {
        "py" | "python" | "rb" | "ruby" | "sh" | "bash" | "zsh" | "shell" | "toml" | "yaml"
        | "yml" => &["#"],
        "sql" | "lua" => &["--"],
        "md" | "markdown" | "txt" | "text" | "" => &[],
        _ => &["//"],
    }
}

/// Whether words stand between marks in this language, as on a page.
fn marked(language: &str) -> bool {
    matches!(
        language,
        "tsx" | "jsx" | "html" | "htm" | "xml" | "svg" | "vue" | "svelte" | "astro"
    )
}

fn plain(language: &str) -> bool {
    matches!(language, "md" | "markdown" | "txt" | "text" | "")
}

/// The parts of `line` that are not plain. `inside` is what an earlier line
/// left open.
pub fn inks(line: &str, language: &str, inside: Told) -> Vec<(Range<usize>, Told)> {
    if plain(language) {
        return vec![];
    }
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    if inside == Told::Aside {
        match line.find("*/") {
            Some(end) => {
                out.push((0..end + 2, Told::Aside));
                at = end + 2;
            }
            None => return vec![(0..line.len(), Told::Aside)],
        }
    }
    let asides = aside(language);
    while at < bytes.len() {
        let rest = &line[at..];
        if asides.iter().any(|mark| rest.starts_with(mark)) {
            out.push((at..line.len(), Told::Aside));
            break;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").map_or(line.len(), |n| at + n + 2);
            out.push((at..end, Told::Aside));
            at = end;
            continue;
        }
        let c = bytes[at];
        // What a page says between two of its marks is nobody's code.
        if c == b'>'
            && marked(language)
            && at > 0
            && !matches!(bytes[at - 1], b'=' | b'-' | b' ')
            && line[..at].contains('<')
        {
            let end = rest.find(['<', '{']).map_or(line.len(), |n| at + n);
            at = end.max(at + 1);
            continue;
        }
        if matches!(c, b'"' | b'`' | b'\'') {
            // An apostrophe alone is a lifetime or a part of a word.
            if let Some(end) = closed(bytes, at) {
                out.push((at..end, Told::Quoted));
                at = end;
            } else {
                at += 1;
            }
            continue;
        }
        if c.is_ascii_digit() {
            let end = run(bytes, at, |c| {
                c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_')
            });
            out.push((at..end, Told::Value));
            at = end;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let end = run(bytes, at, |c| c.is_ascii_alphanumeric() || c == b'_');
            let word = &line[at..end];
            // A name behind a dot is a name, whatever it is called.
            let named = at > 0 && bytes[at - 1] == b'.';
            if !named && WORDS.contains(&word) {
                out.push((at..end, Told::Word));
            } else if !named && VALUES.contains(&word) {
                out.push((at..end, Told::Value));
            }
            at = end;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn run(bytes: &[u8], from: usize, goes: impl Fn(u8) -> bool) -> usize {
    let after = bytes[from..].iter().position(|c| !goes(*c));
    after.map_or(bytes.len(), |n| from + n)
}

/// Where the text that opens at `from` ends on this line.
fn closed(bytes: &[u8], from: usize) -> Option<usize> {
    let quote = bytes[from];
    let mut at = from + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            c if c == quote => return Some(at + 1),
            _ => at += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_lie_on_letters_and_never_over_each_other() {
        let lines = [
            "const café = \"Zażółć\"; // naïve “note”",
            "let x: &'a str = 'ż'; /* half",
            "\"open \\",
            "",
            "ż'",
        ];
        for line in lines {
            for inside in [Told::Plain, Told::Aside] {
                let mut from = 0;
                for (range, _) in inks(line, "ts", inside) {
                    assert!(range.start >= from && range.end <= line.len());
                    assert!(line.is_char_boundary(range.start));
                    assert!(line.is_char_boundary(range.end));
                    from = range.end;
                }
            }
        }
    }
}
