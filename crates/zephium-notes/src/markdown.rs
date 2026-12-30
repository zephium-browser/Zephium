//! What the index needs from a note, read once when the file changes. The
//! editor never depends on this parser agreeing with its own; only titles,
//! previews, search text and link targets come from here.
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use unicode_normalization::UnicodeNormalization;
use zephium_core::{ids::ResourceId, notes::NoteGlance};

const MAX_TITLE_CHARS: usize = 256;
const PREVIEW_CHARS: usize = 180;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_LINKS: usize = 128;
const MAX_TASKS: usize = 8;
const MAX_FACE_BYTES: usize = 2048;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// The leading heading's text, when the note opens with one.
    pub heading: Option<String>,
    pub preview: String,
    /// Plain text for full-text search, bounded.
    pub text: String,
    /// Wiki, note and task link keys, deduplicated, in first-seen order.
    pub links: Vec<String>,
    pub glance: NoteGlance,
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_WIKILINKS
}

/// Appends `value` with runs of whitespace folded into single spaces.
fn push_collapsed(out: &mut String, value: &str) {
    let leading = value.starts_with(char::is_whitespace);
    for (index, part) in value.split_whitespace().enumerate() {
        if (index > 0 || leading) && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push_str(part);
    }
    if value.ends_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    let trimmed = value.trim();
    match trimmed.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", trimmed[..end].trim_end()),
        None => trimmed.to_string(),
    }
}

pub fn outline(markdown: &str) -> Outline {
    let mut result = Outline::default();
    let mut heading = String::new();
    let mut preview = String::new();
    // 0: before the first block, 1: inside a leading heading, 2: after it.
    let mut phase = 0u8;
    let mut metadata = false;
    let mut depth = 0usize;
    // The name of a picture is for finding it, and is not said.
    let mut picture = false;
    for event in Parser::new_ext(markdown, options()) {
        let text = match &event {
            Event::Start(Tag::MetadataBlock(_)) => {
                metadata = true;
                continue;
            }
            Event::End(TagEnd::MetadataBlock(_)) => {
                metadata = false;
                continue;
            }
            _ if metadata => continue,
            Event::Start(tag) => {
                if depth == 0 && phase == 0 {
                    phase = if matches!(tag, Tag::Heading { .. }) {
                        1
                    } else {
                        2
                    };
                }
                if let Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } = tag {
                    glance_at(&mut result, dest_url);
                }
                if let Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }
                | Tag::Image {
                    link_type: link_type @ LinkType::WikiLink { .. },
                    dest_url,
                    ..
                } = tag
                {
                    let key = if matches!(link_type, LinkType::WikiLink { .. }) {
                        link_key(dest_url)
                    } else if let Some(id) = dest_url
                        .strip_prefix("note:")
                        .and_then(zephium_core::ids::ResourceId::parse)
                    {
                        format!("note:{id}")
                    } else {
                        String::new()
                    };
                    if !key.is_empty()
                        && result.links.len() < MAX_LINKS
                        && !result.links.contains(&key)
                    {
                        result.links.push(key);
                    }
                }
                depth += 1;
                picture |= matches!(tag, Tag::Image { .. });
                None
            }
            Event::End(tag) => {
                depth = depth.saturating_sub(1);
                picture &= !matches!(tag, TagEnd::Image);
                if depth == 0 && phase == 1 {
                    phase = 2;
                    push_collapsed(&mut result.text, " ");
                    continue;
                }
                let inline = matches!(
                    tag,
                    TagEnd::Emphasis
                        | TagEnd::Strong
                        | TagEnd::Strikethrough
                        | TagEnd::Link
                        | TagEnd::Image
                        | TagEnd::Superscript
                        | TagEnd::Subscript
                );
                // Block boundaries separate words in the search text and preview.
                (!inline).then_some(" ")
            }
            Event::Text(value) | Event::Code(value) => Some(value.as_ref()),
            Event::SoftBreak | Event::HardBreak => Some(" "),
            Event::TaskListMarker(ticked) => {
                let glance = &mut result.glance;
                glance.lines = glance.lines.saturating_add(1);
                glance.ticked = glance.ticked.saturating_add((*ticked).into());
                Some(" ")
            }
            Event::Rule => Some(" "),
            _ => None,
        };
        let Some(text) = text else { continue };
        if result.text.len() < MAX_TEXT_BYTES {
            push_collapsed(&mut result.text, text);
        }
        match phase {
            1 => push_collapsed(&mut heading, text),
            2 if !picture && preview.chars().count() <= PREVIEW_CHARS => {
                // What stood on lines of its own is told apart in one, too.
                let apart = matches!(event, Event::End(TagEnd::Item | TagEnd::Heading(_)));
                let last = preview.trim_end();
                if apart && last.ends_with(|c: char| c.is_alphanumeric() || c == ')') {
                    preview.truncate(last.len());
                    preview.push_str(" · ");
                } else {
                    push_collapsed(&mut preview, text)
                }
            }
            _ => {}
        }
    }
    let heading = truncate_chars(&heading, MAX_TITLE_CHARS);
    result.heading = (!heading.is_empty()).then_some(heading);
    let preview = preview.trim_end().trim_end_matches('·');
    result.preview = truncate_chars(preview, PREVIEW_CHARS);
    if result.text.len() > MAX_TEXT_BYTES {
        let mut end = MAX_TEXT_BYTES;
        while !result.text.is_char_boundary(end) {
            end -= 1;
        }
        result.text.truncate(end);
    }
    result.text = result.text.trim().to_string();
    result
}

/// What a link says of the note without opening it.
fn glance_at(result: &mut Outline, to: &str) {
    if let Some(id) = to.strip_prefix("task:").and_then(ResourceId::parse) {
        let key = format!("task:{id}");
        if result.links.len() < MAX_LINKS && !result.links.contains(&key) {
            result.links.push(key);
        }
        let tasks = &mut result.glance.tasks;
        if tasks.len() < MAX_TASKS && !tasks.contains(&id) {
            tasks.push(id);
        }
        return;
    }
    if result.glance.face.is_none() && to.starts_with("data:image/") {
        // The picture itself is read where it is drawn.
        result.glance.face = Some(NoteGlance::OWN_PICTURE.to_owned());
        return;
    }
    let shows = ["page:", "image:", "https://", "http://", "Pictures/"];
    if result.glance.face.is_none()
        && to.len() <= MAX_FACE_BYTES
        && shows.iter().any(|kind| to.starts_with(kind))
    {
        result.glance.face = Some(to.to_owned());
    }
}

/// The words of a note around the first of those looked for.
pub fn around(text: &str, search: &str) -> Option<String> {
    const BEFORE: usize = 32;
    let words: Vec<_> = search
        .split_whitespace()
        .take(8)
        .map(str::to_lowercase)
        .collect();
    // A word is found where it begins, as the index does.
    let starts = text.char_indices().scan(true, |fresh, (at, c)| {
        let begins = *fresh && c.is_alphanumeric();
        *fresh = !c.is_alphanumeric();
        Some((at, begins))
    });
    let at = starts.filter(|(_, begins)| *begins).find_map(|(at, _)| {
        let rest = &text[at..];
        let found = words.iter().any(|word| {
            let mut has = rest.chars().flat_map(char::to_lowercase);
            word.chars().all(|c| has.next() == Some(c))
        });
        found.then_some(at)
    })?;
    let mut from = 0;
    if text[..at].chars().count() > BEFORE {
        let near = text[..at].char_indices().rev().nth(BEFORE)?.0;
        // Not from the middle of a word.
        from = text[near..at]
            .find(char::is_whitespace)
            .map_or(at, |space| near + space + 1);
    }
    let shown = truncate_chars(&text[from..], PREVIEW_CHARS);
    Some(if from > 0 {
        format!("…{shown}")
    } else {
        shown
    })
}

/// The comparable form of a link target or a note name: no heading or block
/// anchor, no `.md` suffix, NFC, case-folded, single-spaced.
pub fn link_key(target: &str) -> String {
    let target = target.split(['#', '^']).next().unwrap_or_default().trim();
    let stem = target
        .rsplit_once('.')
        .filter(|(_, extension)| extension.eq_ignore_ascii_case("md"))
        .map_or(target, |(stem, _)| stem);
    let mut key = String::new();
    push_collapsed(&mut key, &stem.nfc().collect::<String>().to_lowercase());
    key.trim().to_string()
}

/// Inline runs for one visible paragraph. HTML remains inert text.
#[derive(Default, Clone)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub picture: bool,
}
pub fn paragraph(source: &str) -> Vec<Run> {
    let mut run = Run::default();
    let mut out = vec![];
    for e in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        match e {
            Event::Start(Tag::Strikethrough) => run.strike = true,
            Event::End(TagEnd::Strikethrough) => run.strike = false,
            Event::Start(Tag::Strong) => run.bold = true,
            Event::Start(Tag::Emphasis) => run.italic = true,
            Event::End(TagEnd::Strong) => run.bold = false,
            Event::End(TagEnd::Emphasis) => run.italic = false,
            Event::Start(Tag::Link { dest_url, .. }) => run.link = Some(dest_url.to_string()),
            Event::Start(Tag::Image { dest_url, .. }) => {
                run.link = Some(dest_url.to_string());
                run.picture = true;
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                run.link = None;
                run.picture = false;
            }
            Event::Code(t) => out.push(Run {
                text: t.to_string(),
                code: true,
                ..run.clone()
            }),
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => out.push(Run {
                text: t.to_string(),
                ..run.clone()
            }),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_wikilink_labels_do_not_multiply_following_events() {
        let markdown = "[[a|]] ".repeat(16);
        let limit = 4 * 16 + 1;
        let count = Parser::new_ext(&markdown, options())
            .take(limit + 1)
            .count();
        assert_eq!(count, limit);
    }

    #[test]
    fn a_leading_heading_is_the_title_and_the_rest_previews() {
        let outline = outline("# Trip  *planning*\n\nBook the **train**.\n\n- [ ] pack");
        assert_eq!(outline.heading.as_deref(), Some("Trip planning"));
        assert_eq!(outline.preview, "Book the train. pack");
        assert_eq!(outline.text, "Trip planning Book the train. pack");
    }

    #[test]
    fn a_glance_says_what_is_in_a_note() {
        let task = ResourceId::generate();
        let note = format!(
            "# Room\n[Whiplash](page:7)\n\n- [x] Reserve\n- [ ] Order [frames](task:{task})\n"
        );
        let outline = outline(&note);
        assert_eq!((outline.glance.lines, outline.glance.ticked), (2, 1));
        assert_eq!(outline.glance.face.as_deref(), Some("page:7"));
        assert_eq!(outline.glance.tasks, [task]);
        assert_eq!(outline.links, [format!("task:{task}")]);
        assert_eq!(outline.preview, "Whiplash Reserve · Order frames");
    }

    #[test]
    fn what_was_looked_for_is_shown_with_the_words_around_it() {
        let text = "The west wall catches the last light, so the big Straße print goes there.";
        assert_eq!(around(text, "WES").as_deref(), Some(text));
        assert_eq!(
            around(text, "strass straße").as_deref(),
            Some("…the last light, so the big Straße print goes there.")
        );
        assert_eq!(around(text, "est"), None);
    }

    #[test]
    fn a_note_without_a_leading_heading_has_no_heading() {
        let outline = outline("Just a thought.\n\n# Later heading");
        assert_eq!(outline.heading, None);
        assert_eq!(outline.preview, "Just a thought. Later heading");
    }

    #[test]
    fn setext_headings_and_frontmatter_are_understood() {
        let outline = outline("---\ntags: [a]\n---\nTitle\n=====\n\nBody");
        assert_eq!(outline.heading.as_deref(), Some("Title"));
        assert_eq!(outline.preview, "Body");
        assert!(!outline.text.contains("tags"));
    }

    #[test]
    fn wiki_links_are_collected_by_key() {
        let outline = outline(
            "See [[Other Note]], [[other note#Part|alias]] and [[Plans.md]].\n\n`[[not a link]]`",
        );
        assert_eq!(outline.links, vec!["other note", "plans"]);
        assert!(outline.preview.contains("alias"));
    }

    #[test]
    fn a_picture_in_the_words_is_the_face_and_not_said() {
        let outline = outline("# Press\nBy the river.\n![Window](data:image/png;base64,QUJD)");
        assert_eq!(outline.preview, "By the river.");
        assert!(outline.text.contains("Window"));
        let face = outline.glance.face.as_deref();
        assert_eq!(face, Some(NoteGlance::OWN_PICTURE));
    }

    #[test]
    fn previews_are_bounded_on_character_boundaries() {
        let outline = outline(&format!("# T\n\n{}", "é".repeat(400)));
        assert_eq!(outline.preview.chars().count(), PREVIEW_CHARS + 1);
        assert!(outline.preview.ends_with('…'));
    }

    #[test]
    fn keys_fold_case_and_normalization() {
        assert_eq!(link_key("Cafe\u{301}  Notes"), link_key("CAFÉ notes"));
        assert_eq!(link_key(" Plan.md#Goals "), "plan");
        assert_eq!(link_key(" Plan.Md#Goals "), "plan");
        assert_eq!(link_key("Plan.mD"), "plan");
        assert_eq!(link_key("ΟΣ.Md"), link_key("ΟΣ"));
        assert_eq!(link_key("Plan.md.md"), "plan.md");
    }

    #[test]
    fn an_embedded_wiki_link_is_still_a_link() {
        let outline = outline("![[Other Note]] and [[Plain|alias]]");
        assert_eq!(outline.links, vec!["other note", "plain"]);
    }
}
