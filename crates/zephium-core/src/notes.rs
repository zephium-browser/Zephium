//! Notes are Markdown files the person owns. The folder is the record; the
//! index, identities and everything below only describe it, and all of it can
//! be rebuilt from the files.
pub mod table;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ids::ResourceId;
use crate::resources::{valid_id, valid_request};

/// Largest note the editor accepts. A larger file stays in the folder and in
/// the list, but opens read-only rather than being truncated on save.
pub const MAX_NOTE_BYTES: usize = 1024 * 1024;
pub const MAX_NOTES: usize = 10_000;
pub const MAX_NOTE_PAGE: u16 = 200;
const MAX_SEARCH_BYTES: usize = 512;
const MAX_LINK_TARGETS: usize = 128;
const MAX_LINK_TARGET_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NoteSummary {
    pub id: String,
    /// Content hash of the bytes on disk. Stable across restarts and index
    /// rebuilds, so a writer can prove which version it edited.
    pub revision: String,
    pub title: String,
    /// Plain text after the title, collapsed to one line.
    pub preview: String,
    pub pinned: bool,
    pub trashed: bool,
    /// False when the file is too large or not UTF-8. It is listed and
    /// readable elsewhere but never rewritten from a partial view.
    pub editable: bool,
    /// Milliseconds since the Unix epoch, as decimal strings.
    pub created_at: String,
    pub modified_at: String,
    /// Folder-relative path with `/` separators, for display only.
    pub path: String,
    #[serde(skip)]
    #[specta(skip)]
    pub glance: NoteGlance,
}

/// What shows of a note before it is opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteGlance {
    /// Its lines to tick, and those of them that are.
    pub lines: u16,
    pub ticked: u16,
    /// The first page or picture in it, as it is linked.
    pub face: Option<String>,
    /// The tasks it speaks of, the first first.
    pub tasks: Vec<ResourceId>,
    /// The words around what was looked for.
    pub found: Option<String>,
}

/// What a note is called: the words of a line of it, without the signs that
/// say how they are written. Signs that stand alone are words.
pub fn name(line: &str) -> String {
    let mut line = line.trim();
    loop {
        let bare = line.trim_start_matches('#');
        let next = if bare.len() < line.len() && bare.starts_with(' ') {
            Some(bare)
        } else {
            ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "> "]
                .iter()
                .find_map(|sign| line.strip_prefix(sign))
        };
        match next.map(str::trim_start).filter(|next| !next.is_empty()) {
            Some(next) => line = next,
            None => break,
        }
    }
    let mut out = String::with_capacity(line.len());
    unsigned(line, &mut out);
    out.trim().to_owned()
}

fn unsigned(text: &str, out: &mut String) {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let solid = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let mut at = 0;
    'next: while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();
        // A picture or a link goes by its words.
        let link = rest.strip_prefix('!').unwrap_or(rest);
        if let Some(inner) = link.strip_prefix("[[")
            && let Some(end) = inner.find("]]")
        {
            let shown = inner[..end].rsplit('|').next().unwrap_or_default();
            unsigned(shown, out);
            at = text.len() - inner.len() + end + 2;
            continue;
        }
        if let Some(inner) = link.strip_prefix('[')
            && let Some(end) = inner.find("](")
        {
            unsigned(&inner[..end], out);
            // Cut off, all that is left of it is its address.
            let to = &inner[end..];
            let close = to.find(')').map_or(to.len(), |close| close + 1);
            at = text.len() - inner.len() + end + close;
            continue;
        }
        for (sign, within) in [
            ("**", true),
            ("~~", true),
            ("`", true),
            ("__", false),
            ("*", false),
            ("_", false),
        ] {
            let Some(inner) = rest.strip_prefix(sign) else {
                continue;
            };
            // Within a word a single sign is one, as in a_name or 2*3*4.
            if !solid(inner.chars().next()) || !within && word(before) {
                continue;
            }
            let end = inner.match_indices(sign).map(|(end, _)| end).find(|end| {
                let after = inner[end + sign.len()..].chars().next();
                *end > 0 && solid(inner[..*end].chars().next_back()) && (within || !word(after))
            });
            if let Some(end) = end {
                if sign == "`" {
                    out.push_str(&inner[..end]);
                } else {
                    unsigned(&inner[..end], out);
                }
                at += end + sign.len() * 2;
                continue 'next;
            }
            // The name was cut before its sign closed.
            if within && !word(before) && word(inner.chars().next()) {
                at += sign.len();
                continue 'next;
            }
        }
        out.push(c);
        at += c.len_utf8();
    }
}

impl NoteGlance {
    /// The face of a note whose first picture lies in its words.
    pub const OWN_PICTURE: &str = "own:picture";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NoteRecord {
    pub summary: NoteSummary,
    pub markdown: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct NoteQuery {
    pub search: String,
    pub trashed: bool,
    pub after: Option<String>,
    pub limit: u16,
}

/// What a `[[target]]` in a note currently points at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NoteTarget {
    pub target: String,
    pub note: Option<NoteSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NoteCall {
    List {
        query: NoteQuery,
    },
    Get {
        id: String,
    },
    #[serde(skip)]
    #[specta(skip)]
    DeskTitles {
        ids: Vec<ResourceId>,
    },
    Create {
        request_id: String,
        markdown: String,
    },
    /// Replaces the file only if it still holds `base_revision`. Replaying the
    /// same write after an unknown outcome succeeds without a second change.
    Write {
        request_id: String,
        id: String,
        base_revision: String,
        markdown: String,
        /// The person has stopped retitling the note, or left it. Only then
        /// does a file named after its title take the new one, so typing a
        /// heading does not rename the file on every pause.
        #[serde(default)]
        settle: bool,
    },
    SetPinned {
        id: String,
        pinned: bool,
    },
    Trash {
        id: String,
    },
    Restore {
        id: String,
    },
    /// Permanent. Only a note already in the trash can be deleted.
    Delete {
        id: String,
    },
    Resolve {
        targets: Vec<String>,
    },
    Backlinks {
        id: String,
    },
    /// The notes that speak of a task.
    #[serde(skip)]
    #[specta(skip)]
    OfTask {
        task: ResourceId,
    },
    /// Shows the note, or the folder when `id` is absent, in the system file manager.
    Reveal {
        id: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoteResponse {
    Done,
    #[serde(skip)]
    #[specta(skip)]
    DeskTitles {
        titles: DeskNoteTitles,
    },
    Page {
        items: Vec<NoteSummary>,
        next: Option<String>,
    },
    Record {
        record: NoteRecord,
    },
    Applied {
        request_id: String,
        summary: NoteSummary,
    },
    /// The file changed since `base_revision`; nothing was written.
    Conflict {
        current: NoteRecord,
    },
    Targets {
        items: Vec<NoteTarget>,
    },
    Error {
        error: NoteError,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NoteError {
    Invalid,
    NotFound,
    Capacity,
    TooLarge,
    ReadOnly,
    Unavailable,
    OutcomeUnknown,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct NoteReply {
    pub profile: Option<String>,
    pub response: NoteResponse,
}

pub type DeskNoteTitles = std::collections::BTreeMap<ResourceId, String>;

pub type NoteDone = Box<dyn FnOnce(NoteResponse) + Send>;

/// A note that changed, and the revision it now has on disk, or `None` when
/// it no longer exists.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct ChangedNote {
    pub id: String,
    pub revision: Option<String>,
}

/// Notes that changed on disk, by this browser or anything else. `reset`
/// means the listing itself may have changed beyond the named notes.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct NoteChanges {
    pub profile: String,
    pub notes: Vec<ChangedNote>,
    pub reset: bool,
    /// Link keys that may now lead to a different note, because a note's
    /// title or file name changed from or to them. A retitled note is news
    /// for its links, not for the listing.
    pub links: Vec<String>,
}

/// A note as a reader without eyes takes it: a picture kept in its text as
/// data is only said to be there. Its letters would take the room of every
/// word that stands after it.
pub fn without_pictures(markdown: &str) -> std::borrow::Cow<'_, str> {
    const DATA: &str = "](data:image/";
    if !markdown.contains(DATA) {
        return markdown.into();
    }
    let mut said = String::new();
    let mut rest = markdown;
    while let Some(at) = rest.find(DATA) {
        let (before, data) = rest.split_at(at);
        let start = before.rfind("![").filter(|i| !before[*i..].contains('\n'));
        match (start, data.find(')')) {
            (Some(start), Some(end)) => {
                said.push_str(&before[..start]);
                said.push_str("(a picture)");
                rest = &data[end + 1..];
            }
            _ => {
                said.push_str(&rest[..at + DATA.len()]);
                rest = &rest[at + DATA.len()..];
            }
        }
    }
    said.push_str(rest);
    said.into()
}

pub fn valid_revision(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn valid_markdown(value: &str) -> bool {
    value.len() <= MAX_NOTE_BYTES && !value.contains('\0')
}

impl NoteCall {
    pub fn validate(&self) -> bool {
        match self {
            Self::List { query } => {
                query.search.len() <= MAX_SEARCH_BYTES
                    && (1..=MAX_NOTE_PAGE).contains(&query.limit)
                    && query.after.as_ref().is_none_or(|cursor| cursor.len() <= 64)
            }
            Self::DeskTitles { ids } => {
                (1..=crate::work::desk::MAX_DESK_NON_REQUEST_ELEMENTS).contains(&ids.len())
            }
            Self::Get { id }
            | Self::SetPinned { id, .. }
            | Self::Trash { id }
            | Self::Restore { id }
            | Self::Delete { id }
            | Self::Backlinks { id } => valid_id(id),
            Self::OfTask { .. } => true,
            Self::Reveal { id } => id.as_deref().is_none_or(valid_id),
            Self::Create {
                request_id,
                markdown,
            } => valid_request(request_id) && valid_markdown(markdown),
            Self::Write {
                request_id,
                id,
                base_revision,
                markdown,
                ..
            } => {
                valid_request(request_id)
                    && valid_id(id)
                    && valid_revision(base_revision)
                    && valid_markdown(markdown)
            }
            Self::Resolve { targets } => {
                targets.len() <= MAX_LINK_TARGETS
                    && targets
                        .iter()
                        .all(|target| !target.is_empty() && target.len() <= MAX_LINK_TARGET_BYTES)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_kept_in_a_note_is_only_said_to_be_there() {
        let data = "A".repeat(40_000);
        let note = format!("Shopping\n![Picture](data:image/jpeg;base64,{data})\nmilk, and ![two](data:image/png;base64,AA) of these");
        assert_eq!(
            without_pictures(&note),
            "Shopping\n(a picture)\nmilk, and (a picture) of these"
        );
        for as_it_is in [
            "![At an address](https://a.example/x.png)",
            "[a link](data:image/png;base64,AA)",
            "![cut off](data:image/png;base64,AAAA",
            "![two\nlines](data:image/png;base64,AA)",
        ] {
            assert_eq!(without_pictures(as_it_is), as_it_is);
        }
    }

    #[test]
    fn a_name_is_the_words_without_their_signs() {
        for (line, words) in [
            (
                "Ask Dad about the **blue glaze** before Sunday",
                "Ask Dad about the blue glaze before Sunday",
            ),
            ("# *Kiln* and ~~clay~~ `cone 6`", "Kiln and clay cone 6"),
            ("## **_Both_ at once**", "Both at once"),
            (
                "- [ ] __Call__ the [studio](https://a.example/x)",
                "Call the studio",
            ),
            (
                "See [[Glazes|the glazes]] and [[Clay]]",
                "See the glazes and Clay",
            ),
            ("![A bowl](data:image/png;base64,AA)", "A bowl"),
            ("![A bowl](data:image/png;base64,AAAA", "A bowl"),
            (
                "Cut off in the **middle of it",
                "Cut off in the middle of it",
            ),
            ("Größe **größer** 釉", "Größe größer 釉"),
        ] {
            assert_eq!(name(line), words, "{line}");
        }
    }

    #[test]
    fn signs_that_are_words_stay() {
        for line in [
            "2*3*4 and 5 * 6 * 7",
            "a_long_name.txt",
            "C# and F#",
            "#pottery",
            "5 ** 2",
            "[draft] Kiln (2)",
            "-5 degrees",
            "1. Quarter",
            "*",
            "#",
            "**",
            "",
        ] {
            assert_eq!(name(line), line);
        }
        // Said once, it says the same a second time.
        let once = name("# The **blue** *one*");
        assert_eq!(name(&once), once);
    }

    const ID: &str = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3C";

    #[test]
    fn desk_title_lookup_is_internal() {
        let wire = format!(r#"{{"kind":"desk_titles","ids":["{ID}"]}}"#);
        assert!(serde_json::from_str::<NoteCall>(&wire).is_err());
    }

    #[test]
    fn writes_carry_a_content_revision() {
        let write = |base: &str| NoteCall::Write {
            request_id: "request-0000000001".into(),
            id: ID.into(),
            base_revision: base.into(),
            markdown: "# A".into(),
            settle: false,
        };
        assert!(write(&"a".repeat(32)).validate());
        assert!(!write(&"A".repeat(32)).validate());
        assert!(!write("7").validate());
    }

    #[test]
    fn a_write_that_does_not_say_settles_nothing() {
        let call: NoteCall = serde_json::from_value(serde_json::json!({
            "kind": "write",
            "request_id": "request-0000000001",
            "id": ID,
            "base_revision": "a".repeat(32),
            "markdown": "# A",
        }))
        .unwrap();
        assert!(matches!(call, NoteCall::Write { settle: false, .. }));
    }

    #[test]
    fn bodies_are_bounded_and_text() {
        let create = |markdown: String| NoteCall::Create {
            request_id: "request-0000000001".into(),
            markdown,
        };
        assert!(create("x".repeat(MAX_NOTE_BYTES)).validate());
        assert!(!create("x".repeat(MAX_NOTE_BYTES + 1)).validate());
        assert!(!create("a\0b".into()).validate());
    }

    #[test]
    fn pages_are_bounded() {
        let list = |limit| NoteCall::List {
            query: NoteQuery {
                search: String::new(),
                trashed: false,
                after: None,
                limit,
            },
        };
        assert!(list(1).validate());
        assert!(!list(0).validate());
        assert!(!list(MAX_NOTE_PAGE + 1).validate());
    }
}
