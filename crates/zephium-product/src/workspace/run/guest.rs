//! A finished answer supplied by a connected program. Use the same reader,
//! resource and checkpoint as a streamed answer, in one writer transaction.
use super::super::answer::written::{self, Pages};
use super::*;

impl Source {
    pub(crate) fn guest(
        card: &Card,
        url: String,
        text: &str,
        picture: Option<String>,
        now: i64,
    ) -> Self {
        Self {
            card: card.id,
            changed: card.changed,
            kind: card.kind.clone(),
            detail: None,
            text: written::whole(text, ATTACHED_PAGE).to_owned(),
            page: Some((url, card.title.clone())),
            read_ms: Some(now),
            dated: None,
            picture,
            entered: false,
            extraction: WorkArtifactId::generate(),
        }
    }
}

impl Worker<'_> {
    pub(crate) fn guest_answer(
        &mut self,
        session: outside::Session,
        words: &str,
        sources: Vec<Source>,
    ) -> Result<CardId> {
        let scope = session.scope;
        let key = Key {
            profile: scope.profile,
            space: scope.space,
            workspace: scope.workspace.ok_or(Error::Missing)?,
            run: session.run,
        };
        let pages = Pages::new(&sources, "");
        let parts = written::read(words, &pages);
        require(!parts.is_empty() && pages.left().missing.is_empty())?;
        let mut answer = Answer::default();
        answer.write(parts)?;
        let title = zephium_control::reply::line(
            words
                .trim_start_matches('#')
                .lines()
                .next()
                .unwrap_or_default(),
            150,
        );
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: title.clone(),
            selected: vec![],
            beside: false,
            typed: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            after: None,
            aside: false,
        };
        let base = self.snapshot(scope)?.revision;
        let draft = tools::answer_resource(&title);
        let op = self.apply(scope, base, Intent::CreateObject(Box::new(draft)))?;
        let resource = op
            .changes
            .iter()
            .find_map(|c| match c {
                Change::Resource(id) => Some(*id),
                _ => None,
            })
            .ok_or(Error::Unavailable)?;
        let op = self.apply(
            scope,
            op.revision,
            Intent::Open {
                origin: Origin::Agent(session.card),
                content: Open::Reference {
                    title,
                    kind: CardKind::Answer(resource),
                },
            },
        )?;
        let card = opened(&op)?;
        let mut state = State::begin(
            key,
            request,
            session.card,
            Earlier::default(),
            sources,
            base,
            op.revision,
        );
        state.status = TaskState::Done;
        state.generation = 1;
        state.answer = answer;
        state.card = Some((card, resource));
        for (index, source) in state.sources.iter().enumerate() {
            state
                .record
                .push(Activity::Read(source.card, (index + 1) as u16));
        }
        state.record.push(Activity::Answer(card));
        state.validate(key)?;
        self.edit(
            scope,
            0,
            CanvasEdit::SaveRun {
                run: key.run,
                previous: 0,
                bytes: encoded(&state)?,
            },
        )?;
        Ok(card)
    }
}
