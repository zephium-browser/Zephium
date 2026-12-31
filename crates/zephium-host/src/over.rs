//! What the launcher does for a profile by itself. It lies over other apps,
//! so none of this needs a window of Zephium, and none is opened for it.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use zephium_core::notes::{NoteCall, NoteResponse, NoteSummary};
use zephium_core::product::{
    Error, Intent, PlannerEdit, Query, ResourceId, Scope, SpaceId, Task, TaskChange, View,
    WorkspaceId,
};
use zephium_product::{Book as Notes, CanvasEdit};

use crate::cards::runs::{Book, Key, Request, RunAsk, RunsView, MOST_WORDS};
use crate::cards::Profile;
use crate::door::Product;

type Result<T> = std::result::Result<T, Error>;

/// Nothing written in one line is longer.
const WORDS: usize = 4096;
/// The widest a picture that is kept of a page can be.
const PICTURE: u32 = 480;

#[derive(Clone)]
pub struct Over {
    id: zephium_core::product::ProfileId,
    product: Product,
    runs: Arc<Book>,
    /// Where the network is reached. Whoever calls may be anywhere.
    runtime: Option<tokio::runtime::Handle>,
}

impl Profile {
    /// Nothing for a private profile: it tells and takes nothing.
    pub fn over(&self) -> Option<Over> {
        (!self.private).then(|| Over {
            id: self.id(),
            product: self.product().clone(),
            runs: self.runs.clone(),
            runtime: tokio::runtime::Handle::try_current().ok(),
        })
    }
}

impl Over {
    /// Where the person was when the last window closed.
    pub async fn scope(&self) -> Option<Scope> {
        let (space, workspace) = self.product.resume().await.ok()??;
        Some(self.at(space, workspace))
    }

    fn at(&self, space: SpaceId, workspace: WorkspaceId) -> Scope {
        Scope {
            profile: self.id,
            space,
            workspace: Some(workspace),
        }
    }

    /// Asks the agent. The run is the profile's: it goes on in this place
    /// whether a window shows it or not. Nothing where it couldn't begin.
    pub async fn ask(&self, scope: Scope, words: String) -> Option<Key> {
        if words.len() > MOST_WORDS {
            return None;
        }
        let base = self.product.snapshot(scope).await.ok()?.revision;
        let start = RunAsk::Start(Request {
            spoken: false,
            does: false,
            picked: None,
            words,
            typed: true,
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: false,
            after: None,
        });
        let begins = self.runs.clone().apply(scope, Some(base), start);
        let begins = self.runtime.as_ref()?.spawn(begins);
        begins.await.ok()?.ok()?
    }

    /// How far every run of the profile is, and word of each change.
    pub fn runs(&self) -> tokio::sync::watch::Receiver<Arc<RunsView>> {
        self.runs.views.subscribe()
    }

    /// Asks for a note, or to keep one.
    pub fn book(
        &self,
        scope: Scope,
        call: Notes,
    ) -> impl Future<Output = Result<NoteResponse>> + Send + 'static + use<> {
        self.product.book(scope, call)
    }

    /// Whether this note is there and not thrown away. Nothing when that
    /// can't be read now.
    pub async fn has_note(&self, scope: Scope, note: ResourceId) -> Option<bool> {
        let id = note.to_string();
        match self.book(scope, Notes::Call(NoteCall::Get { id })).await {
            Ok(NoteResponse::Record { record }) => Some(!record.summary.trashed),
            Err(Error::Missing) => Some(false),
            _ => None,
        }
    }

    /// Keeps what was written last, when nobody is there to see to it.
    pub async fn finish_note(
        &self,
        scope: Scope,
        previous: impl Future<Output = Option<NoteSummary>>,
        dirty: bool,
        body: impl Fn() -> String + Send + Clone + 'static,
    ) -> Option<NoteSummary> {
        finish_note(|call| self.book(scope, call), previous, dirty, body).await
    }

    pub fn note(
        &self,
        scope: Scope,
        words: &str,
    ) -> impl Future<Output = bool> + Send + 'static + use<> {
        // A note is found by its first heading.
        let kept = self.product.book(
            scope,
            Notes::Call(NoteCall::Create {
                request_id: ResourceId::generate().to_string(),
                markdown: format!("# {}\n", line(words)),
            }),
        );
        async move { matches!(kept.await, Ok(NoteResponse::Applied { .. })) }
    }

    /// The same, and it lies in this workspace.
    pub async fn note_in(&self, space: SpaceId, room: WorkspaceId, words: &str) -> bool {
        let scope = self.at(space, room);
        let create = NoteCall::Create {
            request_id: ResourceId::generate().to_string(),
            markdown: format!("# {}\n", line(words)),
        };
        let Ok(NoteResponse::Applied { summary, .. }) =
            self.product.book(scope, Notes::Call(create)).await
        else {
            return false;
        };
        let Some(id) = ResourceId::parse(&summary.id) else {
            return false;
        };
        let open = Intent::Open {
            content: zephium_core::product::Open::Note {
                profile: self.id,
                id,
                title: summary.title,
            },
            origin: zephium_core::product::Origin::Field,
        };
        self.edit(scope, CanvasEdit::Intent(open)).await
    }

    /// Adds a line at the end of a note. Someone may be writing in it just
    /// now, so it is read again where it changed in between.
    pub async fn add_to_note(&self, scope: Scope, note: ResourceId, words: String) -> bool {
        let id = note.to_string();
        let get = NoteCall::Get { id: id.clone() };
        let Ok(NoteResponse::Record { mut record }) =
            self.product.book(scope, Notes::Call(get)).await
        else {
            return false;
        };
        for _ in 0..3 {
            let mut markdown = record.markdown.trim_end().to_owned();
            // Under a list it is one more of it.
            let last = markdown
                .lines()
                .next_back()
                .unwrap_or_default()
                .trim_start();
            let mark = ["- [ ] ", "- [x] ", "- ", "* "]
                .into_iter()
                .find(|mark| last.starts_with(mark));
            markdown += match mark {
                Some(_) => "\n",
                None => "\n\n",
            };
            markdown += match mark {
                Some("- [x] ") => "- [ ] ",
                Some(mark) => mark,
                None => "",
            };
            markdown += &line(&words);
            markdown.push('\n');
            let write = NoteCall::Write {
                request_id: ResourceId::generate().to_string(),
                id: id.clone(),
                base_revision: record.summary.revision.clone(),
                markdown,
                settle: false,
            };
            match self.product.book(scope, Notes::Call(write)).await {
                Ok(NoteResponse::Applied { .. }) => return true,
                Ok(NoteResponse::Conflict { current }) => record = current,
                _ => return false,
            }
        }
        false
    }

    pub async fn task(&self, scope: Scope, task: Task) -> bool {
        self.edit(scope, CanvasEdit::Intent(Intent::SaveTask(Box::new(task))))
            .await
    }

    /// What came of this run was read.
    pub async fn read(&self, scope: Scope, run: ResourceId) -> bool {
        self.edit(scope, CanvasEdit::Intent(Intent::Reviewed(run)))
            .await
    }

    pub async fn change_task(&self, scope: Scope, task: ResourceId, change: TaskChange) -> bool {
        self.edit(
            scope,
            CanvasEdit::Planner(PlannerEdit::Change(vec![task], change)),
        )
        .await
    }

    /// Opens a page behind, in the workspace the person was in last.
    pub async fn later(&self, scope: Scope, url: String) -> bool {
        let open = Intent::Open {
            content: zephium_core::product::Open::Page {
                url,
                title: String::new(),
            },
            origin: zephium_core::product::Origin::Field,
        };
        self.edit(scope, CanvasEdit::Intent(open)).await
    }

    async fn edit(&self, scope: Scope, edit: CanvasEdit) -> bool {
        // It rests on nothing that was read before, so it is asked for on top
        // of whatever stands there now.
        let Ok(View::Snapshot(now)) = self.product.read(scope, Query::Snapshot).await else {
            return false;
        };
        self.product.edit(scope, now.revision, edit).await.is_ok()
    }

    /// A page as it was seen last.
    pub async fn picture(&self, url: String) -> Option<image::RgbaImage> {
        let body = self.product.kept_picture(url).await.ok()??;
        let read = move || {
            let image =
                image::load_from_memory_with_format(&body, image::ImageFormat::Jpeg).ok()?;
            (image.width() <= PICTURE && image.height() <= PICTURE).then(|| image.into_rgba8())
        };
        tokio::task::spawn_blocking(read).await.ok()?
    }
}

/// Typing that overtook the write before it. Only that write's receipt can
/// authorize replacing its file; what is in conflict is kept as a copy.
pub(crate) async fn finish_note<A, B>(
    book: impl Fn(Notes) -> A,
    previous: impl Future<Output = Option<NoteSummary>>,
    dirty: bool,
    body: B,
) -> Option<NoteSummary>
where
    A: Future<Output = Result<NoteResponse>>,
    B: Fn() -> String + Send + Clone + 'static,
{
    let mut base = previous.await;
    if base.is_some() && !dirty {
        return base;
    }
    let request_id = ResourceId::generate().to_string();
    for attempt in 0..4 {
        let prior = base.clone();
        let request_id = request_id.clone();
        let text = body.clone();
        let call = Notes::Draft(Box::new(move || {
            let markdown = text();
            match prior {
                Some(summary) => NoteCall::Write {
                    request_id,
                    id: summary.id,
                    base_revision: summary.revision,
                    markdown,
                    settle: true,
                },
                None => NoteCall::Create {
                    request_id,
                    markdown,
                },
            }
        }));
        match book(call).await {
            Ok(NoteResponse::Applied { summary, .. }) => return Some(summary),
            Err(Error::Capacity) if attempt < 3 => {
                tokio::time::sleep(Duration::from_millis(50 << attempt)).await
            }
            _ if base.is_some() => base = None,
            _ => return None,
        }
    }
    None
}

/// Words from one line stay one line.
fn line(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(WORDS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryAsk;

    /// With every window closed, a note and a task are kept, and what was
    /// read before is only read again when something changed.
    #[tokio::test]
    async fn it_keeps_things_without_a_window() {
        let (dir, temp) = crate::ProfileDirectory::throwaway().unwrap();
        let root = temp.path().to_owned();
        drop(dir);
        let profile = Profile::prepare(crate::ProfileDirectory::open(root).unwrap())
            .await
            .unwrap();
        let (window, writer) = crate::contract::Window::connect(&profile).await.unwrap();
        drop(window);
        assert!(writer.finish().await);

        let over = profile.over().unwrap();
        let scope = over.scope().await.unwrap();
        assert!(over.note(scope, "Lisbon").await);
        let read = || async {
            let asked = profile.memory.ask(MemoryAsk::Read(scope)).unwrap();
            asked.await.unwrap().unwrap();
            profile.memory.latest().value.clone()
        };
        let mind = read().await;
        let note = mind.named.0.iter().find(|t| t.name == "Lisbon").unwrap();
        let zephium_find::What::Note(id) = note.what else {
            panic!("not a note");
        };
        for words in ["- ferry times", "two\nlines"] {
            assert!(over.add_to_note(scope, id, words.into()).await);
        }
        let get = NoteCall::Get { id: id.to_string() };
        let Ok(NoteResponse::Record { record }) = over.product.book(scope, Notes::Call(get)).await
        else {
            panic!("no note");
        };
        assert!(
            record.markdown.ends_with("- ferry times\n- two lines\n"),
            "{}",
            record.markdown
        );

        let again = read().await;
        assert!(std::sync::Arc::ptr_eq(&mind.pages, &again.pages));
        assert!(over.later(scope, "https://ferry.example/".into()).await);
        let later = read().await;
        assert!(!std::sync::Arc::ptr_eq(&mind.pages, &later.pages));
        assert!(later.pages.has("ferry.example"));
        assert!(profile.close().await);
    }
}
