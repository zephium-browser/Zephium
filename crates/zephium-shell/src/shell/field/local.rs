use super::*;
use crate::shell::places::keys::KNOWN;
use zephium_core::notes::{NoteCall, NoteQuery, NoteResponse};
use zephium_host::product::Book;

impl Shell {
    pub(super) fn local_choices(
        &mut self,
        words: &str,
        here: bool,
        rows: &mut Vec<Row>,
        cx: &mut Context<Self>,
    ) {
        self.field.notes = None;
        if self.field.agent == Some(true)
            || words.len() > 512
            || !here && self.field.address.as_deref() == Some(words)
        {
            return;
        }
        if matches!(
            rows.first().map(|r| &r.pick),
            Some(Pick::Site(_) | Pick::Go(_) | Pick::Copy(_))
        ) && rows.len() == 1
        {
            return;
        }
        let lower = words.to_lowercase();
        if lower.starts_with("new task ") {
            let title = words["new task ".len()..].trim();
            if !title.is_empty() {
                rows.clear();
                self.field.other = None;
                rows.push(Row {
                    pick: Pick::Task(title.into()),
                    lead: Lead::Sign(Sign::Task),
                    name: title.to_owned().into(),
                    detail: "New task".into(),
                    tag: None,
                });
                return;
            }
        }
        let closed = lower.is_empty() || lower.len() >= 3 && "recently closed".starts_with(&lower);
        if closed || lower.len() >= 2 {
            let items = self
                .store
                .state
                .canvas
                .closed
                .iter()
                .filter(|page| closed || page.title.to_lowercase().contains(&lower))
                .take(if words.is_empty() { 2 } else { 8 })
                .map(|page| Row {
                    pick: Pick::Reopen(page.card, page.revision),
                    lead: Lead::Sign(Sign::Clock),
                    name: page.title.clone().into(),
                    detail: "Recently closed".into(),
                    tag: None,
                });
            let i = if closed && !words.is_empty() {
                0
            } else {
                rows.len().min(2)
            };
            rows.splice(i..i, items);
        }
        if lower.is_empty() {
            return;
        }
        let slash = lower.starts_with('/');
        let query = lower.trim_start_matches('/');
        if slash || query.len() >= 3 {
            let mut found = 0;
            for k in KNOWN.iter().filter(|k| {
                matches!(k.group, "Pages" | "Places" | "Window")
                    && !matches!(
                        k.id,
                        "launcher.toggle"
                            | "tab.close"
                            | "url.focus"
                            | "tab.new"
                            | "tab.recent.next"
                            | "tab.recent.previous"
                    )
            }) {
                let name = k.name.to_lowercase();
                if name.starts_with(query) && !rows.iter().any(|r| r.name == k.name) {
                    let row = Row {
                        pick: Pick::Browser(k.id),
                        lead: Lead::Sign(Sign::Open),
                        name: k.name.into(),
                        detail: "Command".into(),
                        tag: self.keys_of(k.id),
                    };
                    if slash && !query.is_empty() || name == query {
                        rows.insert(found.min(rows.len()), row)
                    } else {
                        rows.push(row)
                    }
                    found += 1;
                    if found == 4 {
                        break;
                    }
                }
            }
        }
        if slash
            || lower.len() < 2
            || !self.field.open
            || !zephium_core::navigation::is_query(words)
        {
            return;
        }
        let search = words.to_owned();
        let scope = self.store.scope().0;
        self.field.notes = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(zephium_ui::motion::REVEAL)
                .await;
            let query = NoteQuery {
                search: search.clone(),
                trashed: false,
                after: None,
                limit: 4,
            };
            let Ok(read) = weak.update(cx, |s, _| {
                s.store.link.book(Book::Call(NoteCall::List { query }))
            }) else {
                return;
            };
            let Ok(NoteResponse::Page { items, .. }) = read.await else {
                return;
            };
            if items.is_empty() {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                if s.store.scope().0 != scope || !s.field.open || s.field.text(cx).trim() != search
                {
                    return;
                }
                let mut index = (s.field.highlight + 1).min(s.field.rows.len());
                for note in items {
                    let Some(id) = ResourceId::parse(&note.id) else {
                        continue;
                    };
                    if s.field.rows.iter().any(|r| {
                        matches!(r.pick, Pick::Card(card)
                        if s.card(card).is_some_and(|c| c.kind == CardKind::Note(id)))
                    }) {
                        continue;
                    }
                    s.field.rows.insert(
                        index,
                        Row {
                            pick: Pick::Notebook(id),
                            lead: Lead::Sign(Sign::Note),
                            name: note.title.into(),
                            detail: note.preview.into(),
                            tag: Some("Notes".into()),
                        },
                    );
                    index += 1;
                }
                cx.notify();
            });
        }));
    }
}
