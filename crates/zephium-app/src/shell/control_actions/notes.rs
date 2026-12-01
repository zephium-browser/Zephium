use super::*;
use std::{sync::mpsc::sync_channel, time::Duration};
use zephium_core::{
    ids::ResourceId,
    notes::{
        NoteCall, NoteError, NoteQuery, NoteRecord, NoteResponse, NoteSummary, MAX_NOTES,
        MAX_NOTE_PAGE,
    },
    work::WorkAreaId,
};

impl Context<'_> {
    fn note(&self, call: NoteCall) -> Result<NoteResponse> {
        if !call.validate() {
            return Err(Error::Invalid);
        }
        let (tx, rx) = sync_channel(1);
        self.shell.notes.as_ref().ok_or(Error::Unavailable)?.call(
            self.scope.profile,
            call,
            Box::new(move |v| {
                let _ = tx.send(v);
            }),
        );
        match rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| Error::Unavailable)?
        {
            NoteResponse::Error { error } => Err(match error {
                NoteError::Invalid => Error::Invalid,
                NoteError::NotFound => Error::NotFound,
                NoteError::TooLarge => Error::TooLarge,
                NoteError::Capacity => Error::Busy,
                _ => Error::Unavailable,
            }),
            NoteResponse::Conflict { .. } => Err(Error::Conflict),
            r => Ok(r),
        }
    }
    pub(super) fn note_page(
        &self,
        search: &str,
        after: Option<String>,
        limit: u16,
    ) -> Result<(Vec<NoteSummary>, Option<String>)> {
        match self.note(NoteCall::List {
            query: NoteQuery {
                search: search.into(),
                trashed: false,
                after,
                limit,
            },
        })? {
            NoteResponse::Page { items, next } => Ok((items, next)),
            _ => Err(Error::Unavailable),
        }
    }
    pub(super) fn note_read(&self, id: &str) -> Result<NoteRecord> {
        match self.note(NoteCall::Get { id: id.into() })? {
            NoteResponse::Record { record } if !record.summary.trashed => Ok(record),
            _ => Err(Error::NotFound),
        }
    }
    pub(super) fn create_note(&self, text: &str, title: Option<&str>) -> Result<NoteSummary> {
        let markdown = title.map_or_else(|| text.into(), |title| format!("# {title}\n\n{text}"));
        if markdown.len() > 65536 {
            return Err(Error::TooLarge);
        }
        match self.note(NoteCall::Create {
            request_id: ResourceId::generate().to_string(),
            markdown,
        })? {
            NoteResponse::Applied { summary, .. } => Ok(summary),
            _ => Err(Error::Unavailable),
        }
    }
    fn note_links<'b>(
        &self,
        d: &'b WorkEnvironmentSnapshot,
    ) -> impl Iterator<Item = (String, Option<String>)> + 'b {
        d.elements.iter().filter_map(|e| match &e.reference {
            WorkEnvironmentReference::Resource { resource }
            | WorkEnvironmentReference::DeskResource { resource, .. } => {
                Some((resource.to_string(), e.area.map(|a| a.to_string())))
            }
            _ => None,
        })
    }
    pub(super) fn note_target(
        &self,
        prefix: &ct::Id,
        within: Resolution<'_>,
        target: &mut Target,
    ) -> Result<()> {
        let desk = self.optional_desk()?;
        let links = desk
            .iter()
            .flat_map(|d| self.note_links(d))
            .collect::<Vec<_>>();
        let mut candidates: Vec<String> = Vec::new();
        let mut after = None;
        for _ in 0..MAX_NOTES.div_ceil(MAX_NOTE_PAGE as usize) {
            let (rows, next) = self.note_page("", after, MAX_NOTE_PAGE)?;
            candidates.extend(
                rows.into_iter()
                    .filter(|r| {
                        within.task.is_none_or(|bound| {
                            links
                                .iter()
                                .any(|(id, a)| id == &r.id && a.as_deref() == Some(bound))
                                && links
                                    .iter()
                                    .all(|(id, a)| id != &r.id || a.as_deref() == Some(bound))
                        })
                    })
                    .map(|r| r.id),
            );
            after = next;
            if after.is_none() {
                break;
            }
        }
        let id = prefix.resolve(candidates.iter().map(String::as_str))?;
        target.resource = Some(id.into());
        target.task = links
            .iter()
            .find(|(n, _)| n == id)
            .and_then(|(_, a)| a.clone());
        target.desk = desk.map(|d| d.id.to_string());
        Ok(())
    }
    pub(super) fn task_notes(
        &self,
        d: &WorkEnvironmentSnapshot,
        area: WorkAreaId,
    ) -> Result<Vec<Value>> {
        let task = area.to_string();
        let mut notes = Vec::new();
        for (id, _) in self
            .note_links(d)
            .filter(|(_, a)| a.as_ref() == Some(&task))
        {
            match self.note_read(&id) {
                Ok(r) => notes.push(project(&r.summary, Some(&task), None)),
                Err(Error::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(notes)
    }
    pub(super) fn note_action(&self, a: &Action, t: &Target) -> Result<Value> {
        let task = t.task.as_deref();
        let id = || t.resource.as_deref().ok_or(Error::NotFound);
        match a {
            Action::NotesCreate(p) => {
                let desk = task.map(|_| self.desk()).transpose()?;
                let r =
                    self.create_note(p.text.as_str(), p.title.as_ref().map(ct::Title::as_str))?;
                if let Some(d) = desk {
                    self.place(
                        &d,
                        t,
                        WorkEnvironmentReference::Resource {
                            resource: ResourceId::parse(&r.id).ok_or(Error::Unavailable)?,
                        },
                    )?;
                }
                Ok(project(&r, task, None))
            }
            Action::NotesRead(_) => {
                let r = self.note_read(id()?)?;
                if r.markdown.len() > 65536 {
                    return Err(Error::TooLarge);
                }
                Ok(project(&r.summary, task, Some(&r.markdown)))
            }
            Action::NotesDelete(_) => match self.note(NoteCall::Trash { id: id()?.into() })? {
                NoteResponse::Done | NoteResponse::Applied { .. } => Ok(json!({"ok":true})),
                _ => Err(Error::Unavailable),
            },
            Action::NotesAppend(p) => {
                let mut r = self.note_read(id()?)?;
                if r.markdown.len() + p.text.as_str().len() + 1 > 65536 {
                    return Err(Error::TooLarge);
                }
                if !r.markdown.ends_with('\n') && !r.markdown.is_empty() {
                    r.markdown.push('\n')
                }
                r.markdown.push_str(p.text.as_str());
                match self.note(NoteCall::Write {
                    request_id: ResourceId::generate().to_string(),
                    id: r.summary.id,
                    base_revision: r.summary.revision,
                    markdown: r.markdown,
                    settle: false,
                })? {
                    NoteResponse::Applied { summary, .. } => Ok(project(&summary, task, None)),
                    _ => Err(Error::Unavailable),
                }
            }
            Action::NotesList(p) => {
                if let Some(area) = task {
                    let rows = self.task_notes(
                        self.desk()?.as_ref(),
                        WorkAreaId::parse(area).ok_or(Error::NotFound)?,
                    )?;
                    let start = match &p.cursor {
                        None => 0,
                        Some(c) => {
                            rows.iter()
                                .position(|r| r["id"] == c.as_str())
                                .ok_or(Error::Invalid)?
                                + 1
                        }
                    };
                    let end = (start + p.limit.0 as usize).min(rows.len());
                    let next = (end < rows.len()).then(|| &rows[end - 1]["id"]);
                    return Ok(json!({"notes":&rows[start..end],"cursor":next}));
                }
                let (rows, cursor) = self.note_page(
                    "",
                    p.cursor.as_ref().map(|v| v.as_str().into()),
                    p.limit.0 as u16,
                )?;
                Ok(
                    json!({"notes":rows.iter().map(|r|project(r,None,None)).collect::<Vec<_>>(),"cursor":cursor}),
                )
            }
            _ => Err(Error::Invalid),
        }
    }
}
fn project(s: &NoteSummary, task: Option<&str>, text: Option<&str>) -> Value {
    json!({"id":s.id,"title":s.title,"task":task,"updated_at":s.modified_at,"text":text})
}
