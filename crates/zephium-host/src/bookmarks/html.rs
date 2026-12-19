//! Tokenize the exported Netscape list without constructing a document or loading resources.
use super::*;
use html5ever::tokenizer::*;
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Read},
    path::Path,
};
const BAD: &str = "Choose a complete bookmarks HTML file in UTF-8.";
const LIMIT: u64 = 16 << 20;
#[derive(Default)]
struct Tree {
    stack: Vec<(String, Vec<ImportNode>)>,
    folder: Option<String>,
    entry: Option<(Option<String>, String)>,
    nodes: usize,
    skipped: bool,
    invalid: bool,
    finished: bool,
}
impl Tree {
    fn take(&mut self, token: Token) {
        match token {
            CharacterTokens(text) => {
                if let Some((_, title)) = &mut self.entry
                    && title.len() < MAX_TITLE_BYTES
                {
                    title.extend(text.chars().take(MAX_TITLE_BYTES))
                }
            }
            TagToken(t) => match (t.kind, t.name.as_ref()) {
                (StartTag, "dl") => {
                    if self.finished || self.stack.len() >= MAX_DEPTH {
                        self.invalid = true;
                        return;
                    }
                    let name = self.folder.take().unwrap_or_default();
                    self.stack.push((name, vec![]));
                }
                (EndTag, "dl") if self.stack.len() > 1 => {
                    if let Some((title, children)) = self.stack.pop() {
                        self.push(ImportNode::Folder { title, children })
                    }
                }
                (EndTag, "dl") => self.finished = true,
                (StartTag, "h3") => self.entry = Some((None, String::new())),
                (StartTag, "a") => {
                    let url = t
                        .attrs
                        .iter()
                        .find(|a| a.name.local.as_ref() == "href")
                        .filter(|a| a.value.len() <= MAX_URL_BYTES)
                        .map(|a| a.value.to_string())
                        .unwrap_or_default();
                    self.entry = Some((Some(url), String::new()))
                }
                (EndTag, "h3" | "a") => {
                    let Some((url, title)) = self.entry.take() else {
                        self.invalid = true;
                        return;
                    };
                    let title = clean_title(&title);
                    match url {
                        Some(url) if valid(&url) => self.push(ImportNode::Link { title, url }),
                        Some(_) => self.skipped = true,
                        None => self.folder = Some(title),
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    fn push(&mut self, node: ImportNode) {
        self.nodes += 1;
        if self.nodes > MAX_BOOKMARKS as usize || self.finished {
            self.invalid = true;
            return;
        }
        if let Some((_, rows)) = self.stack.last_mut() {
            rows.push(node)
        } else {
            self.invalid = true
        }
    }
}
struct Sink(RefCell<Tree>);
impl TokenSink for Sink {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut tree = self.0.borrow_mut();
        if !tree.invalid {
            tree.take(token)
        }
        TokenSinkResult::Continue
    }
}
pub(super) fn read(path: &Path) -> Result<(Vec<ImportNode>, bool)> {
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
    {
        return Err("Choose a bookmarks file up to 16 MB.");
    }
    let file = std::fs::File::open(path).map_err(|_| "Couldn’t open the bookmarks file.")?;
    let input = BufferQueue::default();
    let tok = Tokenizer::new(Sink(RefCell::default()), Default::default());
    let mut reader = BufReader::new(file.take(LIMIT + 1));
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .by_ref()
            .take(1 << 20)
            .read_line(&mut line)
            .map_err(|_| BAD)?;
        if n == 0 {
            break;
        }
        if n >= 1 << 20 {
            return Err(BAD);
        }
        input.push_back(line.as_str().into());
        let _ = tok.feed(&input);
        if tok.sink.0.borrow().invalid {
            return Err(BAD);
        }
    }
    tok.end();
    let mut tree = tok.sink.0.into_inner();
    if reader.get_ref().limit() == 0
        || tree.invalid
        || !tree.finished
        || tree.stack.len() != 1
        || tree.entry.is_some()
        || tree.nodes == 0
    {
        return Err(BAD);
    }
    Ok((tree.stack.pop().ok_or(BAD)?.1, tree.skipped))
}
#[test]
fn nested_export_ignores_scripts_and_rejects_truncation() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let input = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p><DT><H3>Arts &amp; crafts</H3><DL>
<DT><A HREF="https://example.org/?a=1&amp;b=2">One &amp; two</A>
<DT><A HREF="javascript:alert(1)">Unsafe</A></DL></DL>"#;
    std::fs::write(file.path(), input).unwrap();
    let (nodes, partial) = read(file.path()).unwrap();
    assert!(partial);
    assert_eq!(
        nodes,
        vec![ImportNode::Folder {
            title: "Arts & crafts".into(),
            children: vec![ImportNode::Link {
                title: "One & two".into(),
                url: "https://example.org/?a=1&b=2".into()
            }]
        }]
    );
    std::fs::write(file.path(), input.trim_end_matches("</DL>")).unwrap();
    assert!(read(file.path()).is_err());
}
