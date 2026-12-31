//! An error, or a question about code.

use super::{private, About};

/// Words only an error is likely to hold.
const ERRORS: [&str; 26] = [
    "error[e",
    "error:",
    "errno",
    "traceback",
    "exception:",
    "exception in thread",
    "unhandled exception",
    "segmentation fault",
    "segfault",
    "is not a function",
    "is not defined",
    "undefined is not",
    "cannot read propert",
    "cannot borrow",
    "borrowed value",
    "panicked at",
    "npm err",
    "fatal:",
    "exit code",
    "null pointer",
    "econnrefused",
    "enoent",
    "no module named",
    "unexpected token",
    "merge conflict",
    "stack trace",
];
const ASKS: [&str; 6] = ["how", "why", "jak", "dlaczego", "wie", "warum"];
const TOOLS: &str = "python|pythonie|pythona|javascript|javascripcie|js|typescript|java|javie|rust|ruscie|golang|c++|c#|css|html|sql|git|docker|react|vue|node|nodejs|node.js|bash|swift|swiftui|kotlin|php|ruby|linux|regex|kubernetes|npm|cargo|django|postgres|postgresql";
/// Words that are about code wherever a tool is named beside them.
const SURE: &str = "arrays|strings|variables|functions|dictionaries|commits|branches|array|string|variable|function|async|await|json|dict|dictionary|struct|vector|exception|commit|branch|regex|selector|loop|tablice|tablica|funkcje|funkcja|zmienna|petla|petle|funktion|schleife";
/// Words that need somebody asking how, to be about code.
const LOOSE: &str = "lists|files|objects|list|file|class|object|query|table|import|module|type|element|div|method|map|key|value|row|column|line|error|thread|package|server|container|liste|listy|plik|pliku|blad|klase|napis|obiekt|datei|klasse|fehler|zeile";

pub(super) fn trouble(words: &str) -> Option<About> {
    let lower = words.to_lowercase();
    let said: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || matches!(c, '?' | ',' | '"' | '(' | ')'))
        .map(|word| word.trim_end_matches(['.', ':', '!']))
        .filter(|word| !word.is_empty())
        .collect();
    let any = |table: &str| said.iter().any(|w| table.split('|').any(|t| t == *w));
    // "TypeError" and "NullPointerException" are written as no other word is.
    let named = words.split(|c: char| !c.is_alphanumeric()).any(|word| {
        (word.ends_with("Error") || word.ends_with("Exception"))
            && word.chars().filter(|c| c.is_uppercase()).count() > 1
    });
    let error = named || ERRORS.iter().any(|mark| lower.contains(mark));
    let asks = said.first().is_some_and(|w| ASKS.contains(w));
    let code = any(TOOLS) && (any(SURE) || asks && any(LOOSE)) && said.len() > 2;
    let words = private::scrub(words);
    ((error || code) && words.split(' ').count() > 1).then_some(About::Trouble { words })
}
