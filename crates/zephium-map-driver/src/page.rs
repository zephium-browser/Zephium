use zephium_core::search::SearchEngine;
use zephium_map::doc::{Truncation, Truncations};
use zephium_map::key::KeyError;
use zephium_map::{read_query, session::Failure, Doc, DocError, DocLimits, ResultsRead, Wall};

use crate::io::ResultsPage;

pub const MAX_RESULTS_SOURCE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_RESULTS_PAGE_BYTES: usize = DocLimits::RESULTS.input_bytes as usize;

const DROPPED: [&[u8]; 2] = [b"script", b"style"];
const VERBATIM: [&[u8]; 6] = [
    b"textarea",
    b"title",
    b"xmp",
    b"iframe",
    b"noembed",
    b"noframes",
];

struct ParseRefusal {
    failure: Failure,
    truncations: Truncations,
}

fn parse_bounded(page: &ResultsPage) -> Result<Doc, ParseRefusal> {
    let (text, limited) = strip(&page.html);
    let mut truncations = Truncations::default();
    if limited {
        truncations.insert(Truncation::InputBytes);
    }
    if page.truncated {
        truncations.insert(Truncation::Snapshot);
    }
    if page.html.len() > MAX_RESULTS_SOURCE_BYTES {
        truncations.insert(Truncation::SourceBytes);
    }
    let mut doc = Doc::from_html(
        &page.url,
        text.as_bytes(),
        Some("utf-8"),
        DocLimits::RESULTS,
    )
    .map_err(|error| {
        if matches!(
            error,
            DocError::Url {
                error: KeyError::UrlLength
            }
        ) {
            truncations.insert(Truncation::UrlBytes);
        }
        ParseRefusal {
            failure: Failure::Unreadable,
            truncations,
        }
    })?;
    for reason in truncations.iter() {
        doc.record_body_truncation(reason);
    }
    Ok(doc)
}

pub fn parse(page: &ResultsPage) -> Result<Doc, Failure> {
    parse_bounded(page).map_err(|refusal| refusal.failure)
}

#[derive(Default)]
pub struct ResultsInspection {
    pub tiles: Vec<(url::Url, [u32; 6])>,
    pub pending: bool,
    pub truncations: Truncations,
}

pub fn inspect_results(page: &ResultsPage, engine: SearchEngine, query: &str) -> ResultsInspection {
    let doc = match parse_bounded(page) {
        Ok(doc) => doc,
        Err(refusal) => {
            return ResultsInspection {
                pending: false,
                truncations: refusal.truncations,
                tiles: vec![],
            };
        }
    };
    let mut tiles = Vec::new();
    let mut pending = false;
    if !doc.body_truncated()
        && let Ok(query) = read_query(query)
    {
        match zephium_map::results::read_browser_results(engine, None, &query, &doc) {
            ResultsRead::Wall { wall } => pending = wall == Wall::Unreadable,
            ResultsRead::FirstLayer { layer } => {
                tiles.extend(
                    layer
                        .images
                        .into_iter()
                        .filter_map(|i| Some((i.source, i.brand.clip?))),
                );
                tiles.extend(
                    layer
                        .organic
                        .into_iter()
                        .filter_map(|v| Some((v.url, v.brand.clip?))),
                );
                pending = page.html.starts_with("<!--loading-->");
            }
        }
    }
    ResultsInspection {
        tiles,
        pending,
        truncations: doc.truncations(),
    }
}

pub fn awaits_results(page: &ResultsPage, engine: SearchEngine, query: &str) -> bool {
    inspect_results(page, engine, query).pending
}

pub(crate) fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

struct Out(String);

impl Out {
    fn push(&mut self, text: &str) -> bool {
        let end = floor_boundary(text, MAX_RESULTS_PAGE_BYTES - self.0.len());
        self.0.push_str(&text[..end]);
        end == text.len()
    }
}

/// Where a script or style ends must agree with the HTML tokenizer, or a
/// dropped span could swallow markup the parser would have read.
fn strip(source: &str) -> (String, bool) {
    let source = &source[..floor_boundary(source, MAX_RESULTS_SOURCE_BYTES)];
    let bytes = source.as_bytes();
    let mut out = Out(String::with_capacity(
        source.len().min(MAX_RESULTS_PAGE_BYTES),
    ));
    let mut copied = 0;
    let mut at = 0;
    while let Some(lt) = find_byte(bytes, at, b'<') {
        let rest = &bytes[lt..];
        if rest.starts_with(b"<!--") {
            at = find(bytes, lt + 4, b"-->").map_or(bytes.len(), |end| end + 3);
        } else if rest.starts_with(b"<![CDATA[") {
            at = find(bytes, lt + 9, b"]]>").map_or(bytes.len(), |end| end + 3);
        } else if rest.get(1).is_some_and(u8::is_ascii_alphabetic) {
            let name_end = bytes[lt + 1..]
                .iter()
                .position(|b| matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>'))
                .map_or(bytes.len(), |n| lt + 1 + n);
            let name = &bytes[lt + 1..name_end];
            let open_end = tag_end(bytes, name_end);
            at = open_end;
            if DROPPED.iter().any(|d| d.eq_ignore_ascii_case(name)) {
                if !out.push(&source[copied..open_end]) {
                    return (out.0, true);
                }
                let close = if name.eq_ignore_ascii_case(b"script") {
                    script_end(bytes, open_end)
                } else {
                    end_tag(bytes, open_end, name)
                };
                copied = close;
                at = close;
            } else if VERBATIM.iter().any(|v| v.eq_ignore_ascii_case(name)) {
                at = end_tag(bytes, open_end, name);
            } else if name.eq_ignore_ascii_case(b"plaintext") {
                at = bytes.len();
            }
        } else if rest.get(1) == Some(&b'/') && rest.get(2).is_some_and(u8::is_ascii_alphabetic) {
            at = tag_end(bytes, lt + 2);
        } else if matches!(rest.get(1), Some(b'!' | b'?' | b'/')) {
            at = find_byte(bytes, lt + 1, b'>').map_or(bytes.len(), |end| end + 1);
        } else {
            at = lt + 1;
        }
    }
    let complete = out.push(&source[copied..]);
    (out.0, !complete)
}

fn find_byte(bytes: &[u8], from: usize, byte: u8) -> Option<usize> {
    bytes
        .get(from..)?
        .iter()
        .position(|&b| b == byte)
        .map(|n| from + n)
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|n| from + n)
}

fn tag_end(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'>' => return at + 1,
            b'=' => {
                at += 1;
                while bytes.get(at).is_some_and(|b| b.is_ascii_whitespace()) {
                    at += 1;
                }
                if let Some(&quote @ (b'"' | b'\'')) = bytes.get(at) {
                    at = find_byte(bytes, at + 1, quote).map_or(bytes.len(), |end| end + 1);
                }
            }
            _ => at += 1,
        }
    }
    bytes.len()
}

fn delimited(bytes: &[u8], at: usize) -> bool {
    matches!(
        bytes.get(at),
        Some(b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>')
    )
}

fn tag_at(bytes: &[u8], at: usize, prefix: &[u8], name: &[u8]) -> bool {
    let start = at + prefix.len();
    bytes.get(at..start) == Some(prefix)
        && bytes
            .get(start..start + name.len())
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
        && delimited(bytes, start + name.len())
}

fn end_tag(bytes: &[u8], from: usize, name: &[u8]) -> usize {
    let mut at = from;
    while let Some(lt) = find_byte(bytes, at, b'<') {
        if tag_at(bytes, lt, b"</", name) {
            return lt;
        }
        at = lt + 1;
    }
    bytes.len()
}

fn script_end(bytes: &[u8], from: usize) -> usize {
    #[derive(PartialEq)]
    enum State {
        Data,
        Escaped,
        DoubleEscaped,
    }
    let mut state = State::Data;
    let mut at = from;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if state != State::Data && rest.starts_with(b"-->") {
            state = State::Data;
            at += 3;
        } else if state == State::Data && rest.starts_with(b"<!--") {
            state = State::Escaped;
            at += 4;
        } else if tag_at(bytes, at, b"</", b"script") {
            if state != State::DoubleEscaped {
                return at;
            }
            state = State::Escaped;
            at += 8;
        } else if state == State::Escaped && tag_at(bytes, at, b"<", b"script") {
            state = State::DoubleEscaped;
            at += 7;
        } else {
            at += 1;
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    fn stripped(source: &str) -> Option<String> {
        let (text, limited) = strip(source);
        (!limited).then_some(text)
    }

    use super::*;

    fn results(html: &str) -> ResultsPage {
        ResultsPage {
            html: html.to_owned(),
            url: url::Url::parse("https://duckduckgo.com/?q=acme").unwrap(),
            truncated: false,
        }
    }

    #[test]
    fn clips_belong_only_to_admitted_tiles_and_walls_stop_the_wait() {
        let engine = SearchEngine::DuckDuckGo;
        let html = r#"<!--loading--><main>
            <a href="https://site.example/page" data-result-clip="1200,900,80,40,360,240"><img alt="Cliffs" src="//external-content.duckduckgo.com/iu/?u=nested"></a>
            <article><h2><a href="https://site.example/video" data-result-clip="1200,900,80,300,360,500">Clifftop walk</a></h2></article>
            <a href="javascript:void(0)" data-result-clip="1200,900,80,30,360,100"><img alt="Not a result" src="//site.example/skip.jpg"></a>
            </main>"#;
        let inspection = inspect_results(&results(html), engine, "acme");
        assert!(inspection.pending);
        assert_eq!(inspection.tiles.len(), 2);
        assert_eq!(
            inspection.tiles[0].0.host_str(),
            Some("external-content.duckduckgo.com")
        );
        assert_eq!(inspection.tiles[0].1, [1200, 900, 80, 40, 360, 240]);
        assert_eq!(inspection.tiles[1].0.path(), "/video");
        let wall = inspect_results(
            &results("<!--loading--><main><p>captcha</p></main>"),
            engine,
            "acme",
        );
        assert!(!wall.pending && wall.tiles.is_empty());
    }

    #[test]
    fn only_a_page_without_results_yet_awaits_them() {
        let engine = SearchEngine::DuckDuckGo;
        let drawn = "<main><article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article></main>";
        assert!(!awaits_results(&results(drawn), engine, "acme"));
        assert!(awaits_results(&results("<main></main>"), engine, "acme"));
        assert!(awaits_results(
            &results("<main><script>render()</script></main>"),
            engine,
            "acme"
        ));
        assert!(!awaits_results(
            &results("<main><p>No results found for acme.</p></main>"),
            engine,
            "acme"
        ));
        assert!(!awaits_results(&results("<main></main>"), engine, ""));
        let over = "x".repeat(MAX_RESULTS_PAGE_BYTES + 1);
        assert!(!awaits_results(&results(&over), engine, "acme"));
    }

    #[test]
    fn results_before_each_document_limit_are_kept() {
        const HIT: &str =
            "<main><article><h2><a href='https://acme.com/'>Acme</a></h2></article></main>";
        let limits = DocLimits::RESULTS;
        let nested = |depth: u32| {
            format!(
                "{}{}",
                "<div>".repeat(depth as usize),
                "</div>".repeat(depth as usize)
            )
        };
        let text = |bytes: u32| "x".repeat(bytes as usize + 1);
        let cases = [
            (
                Truncation::InputBytes,
                format!("<!--{}-->", " ".repeat(MAX_RESULTS_PAGE_BYTES)),
            ),
            (
                Truncation::SourceBytes,
                format!("<script>{}</script>", " ".repeat(MAX_RESULTS_SOURCE_BYTES)),
            ),
            (
                Truncation::ArenaElements,
                "<b></b>".repeat(limits.arena_elements as usize),
            ),
            (Truncation::ArenaDepth, nested(limits.arena_depth + 1)),
            (Truncation::ArenaTextBytes, text(limits.arena_text_bytes)),
            (Truncation::Nodes, "<p></p>".repeat(limits.nodes as usize)),
            (Truncation::Depth, nested(limits.depth + 1)),
            (
                Truncation::TextBytes,
                format!("<p>{}</p>", "a".repeat(limits.node_text_bytes as usize))
                    .repeat((limits.text_bytes / limits.node_text_bytes + 1) as usize),
            ),
            (
                Truncation::NodeTextBytes,
                format!("<p>{}</p>", text(limits.node_text_bytes)),
            ),
            (
                Truncation::UrlBytes,
                format!(
                    "<a href='https://example.org/{}'>Oversized</a>",
                    text(limits.url_bytes)
                ),
            ),
        ];
        let query = read_query("acme").unwrap();
        let engine = SearchEngine::DuckDuckGo;
        for (reason, tail) in cases {
            for prefix in [HIT, ""] {
                let page = results(&format!("{prefix}{tail}"));
                let doc = parse(&page).unwrap();
                assert!(doc.truncations().contains(reason), "{reason:?}");
                assert!(!awaits_results(&page, engine, "acme"), "{reason:?}");
                match zephium_map::read_results(engine, None, &query, &doc) {
                    ResultsRead::FirstLayer { layer } if !prefix.is_empty() => {
                        assert_eq!(layer.organic.len(), 1, "{reason:?}");
                        assert_eq!(layer.organic[0].url.as_str(), "https://acme.com/");
                    }
                    ResultsRead::Wall {
                        wall: Wall::Unreadable,
                    } if prefix.is_empty() => {}
                    _ => panic!("unexpected results at {reason:?}"),
                }
            }
        }
        let mut snapshot = results(HIT);
        snapshot.truncated = true;
        let inspection = inspect_results(&snapshot, engine, "acme");
        assert!(!inspection.pending);
        assert!(inspection.truncations.contains(Truncation::Snapshot));
    }

    #[test]
    fn script_and_style_contents_are_dropped_and_their_tags_kept() {
        assert_eq!(
            stripped("<p>a</p><script type='x'>var s = 1 < 2;</script><STYLE>p{}</Style ><p>b</p>")
                .unwrap(),
            "<p>a</p><script type='x'></script><STYLE></Style ><p>b</p>"
        );
        assert_eq!(
            stripped("<p>a<script>never closed").unwrap(),
            "<p>a<script>"
        );
        assert_eq!(
            stripped("<scripts>kept</scripts>").unwrap(),
            "<scripts>kept</scripts>"
        );
        assert_eq!(
            stripped("<script-x>kept</script-x>").unwrap(),
            "<script-x>kept</script-x>"
        );
    }

    #[test]
    fn a_closing_tag_inside_a_string_ends_the_script_as_the_tokenizer_does() {
        assert_eq!(
            stripped("<script>var s = \"</script>\";</script><p>x</p>").unwrap(),
            "<script></script>\";</script><p>x</p>"
        );
        assert_eq!(
            stripped("<script>a</scriptx>b</script >c").unwrap(),
            "<script></script >c"
        );
        assert_eq!(
            stripped("<script><!--<script>x</script>y--></script><p>z</p>").unwrap(),
            "<script></script><p>z</p>"
        );
        assert_eq!(
            stripped("<script><!-- a --></script><p>z</p>").unwrap(),
            "<script></script><p>z</p>"
        );
    }

    #[test]
    fn tags_only_count_where_the_tokenizer_reads_tags() {
        for kept in [
            "<!-- <script> --><p>a</p>",
            "<div title=\"<script>\">a</div><p>b</p>",
            "<div title = '<style>'>a</div>",
            "<textarea><script>a</textarea><p>b</p>",
            "<title><style></title><p>b</p>",
            "</div title=\"<script>\"><p>b</p>",
            "<!doctype html><? <script> ?><p>a</p>",
            "<plaintext><script>a",
            "a < b <3 <<script",
        ] {
            assert_eq!(stripped(kept).unwrap(), kept);
        }
    }

    #[test]
    fn the_page_limit_applies_after_stripping() {
        let at = "a".repeat(MAX_RESULTS_PAGE_BYTES);
        assert_eq!(stripped(&at).unwrap().len(), MAX_RESULTS_PAGE_BYTES);
        let over = "a".repeat(MAX_RESULTS_PAGE_BYTES + 1);
        assert_eq!(strip(&over), (at, true));
        let wrapped = format!(
            "<p>a</p><script>{}</script>",
            "x".repeat(MAX_RESULTS_PAGE_BYTES)
        );
        assert_eq!(stripped(&wrapped).unwrap(), "<p>a</p><script></script>");
    }

    #[test]
    fn the_source_is_cut_at_a_character_boundary() {
        let lead = "<p>a</p><script>";
        let fill = MAX_RESULTS_SOURCE_BYTES - lead.len() - 1;
        let source = format!("{lead}{}é<p>after the cap</p>", "x".repeat(fill));
        assert!(!source.is_char_boundary(MAX_RESULTS_SOURCE_BYTES));
        assert_eq!(stripped(&source).unwrap(), "<p>a</p><script>");
        assert_eq!(floor_boundary("é", 1), 0);
        assert_eq!(floor_boundary("é", 9), 2);
    }

    #[test]
    fn a_page_over_the_parser_limit_parses_once_stripped() {
        let url = url::Url::parse("https://duckduckgo.com/").unwrap();
        let html = format!(
            "<main><article><h2><a href='https://acme.com/'>Acme</a></h2></article></main><script>{}</script>",
            "x".repeat(MAX_RESULTS_PAGE_BYTES * 2)
        );
        assert!(Doc::from_html(&url, html.as_bytes(), None, DocLimits::RESULTS).is_err());
        let page = ResultsPage {
            html,
            url,
            truncated: false,
        };
        assert!(parse(&page).is_ok());
    }
}
