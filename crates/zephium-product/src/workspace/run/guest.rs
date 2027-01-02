//! Work that a program from outside puts up on the canvas. It is kept as a
//! run of our own keeps it: the same parts, the same answer, the same
//! checkpoint. A program has one answer for each piece of its work and adds
//! to it, so that what belongs together stands together.
use super::super::answer::written::{self, Pages};
use super::super::blocks::{self, Evidence, Got, Told, Want};
use super::*;

/// As much as is kept of what a program found or measured itself.
const OWN: usize = 16 * 1024;

/// What a program wants to stand there.
pub(crate) struct Put {
    /// The name of each part and what goes into it.
    pub parts: Vec<(String, Value)>,
    /// What it comes to, said over them.
    pub words: Option<String>,
    /// Pages it read, in the order its parts count them. Without any they
    /// count all that were given so far.
    pub pages: Vec<Source>,
    /// The words figures of its own stand in, such as what a check printed.
    pub own: Option<String>,
    /// Parts to take away.
    pub away: Vec<String>,
}

/// What came of it. Nothing of it is kept yet.
pub(crate) struct Stood {
    state: State,
    previous: u64,
    /// What the app finds out by itself for the new parts.
    pub wants: Vec<Want>,
    /// What to say to whoever put it up.
    pub told: Vec<String>,
}

impl Stood {
    /// What its parts count, from 1. The work itself is one of them where
    /// figures of its own stand in it.
    pub fn pages(&self) -> Vec<CardId> {
        self.state.sources.iter().map(|s| s.card).collect()
    }
}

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
            shown: vec![],
            entered: false,
            extraction: WorkArtifactId::generate(),
        }
    }

    /// The work of the program itself, for what stands on no page.
    fn own(card: &Card, text: String, now: i64) -> Self {
        Self {
            card: card.id,
            changed: card.changed,
            kind: card.kind.clone(),
            detail: None,
            text,
            page: None,
            read_ms: Some(now),
            dated: None,
            picture: None,
            shown: vec![],
            entered: false,
            extraction: WorkArtifactId::generate(),
        }
    }
}

#[cfg(all(debug_assertions, feature = "life-check"))]
impl Document {
    /// What parts and the words over them come to, for a made-up life. Nothing
    /// of it is kept.
    pub fn made_up(
        words: &str,
        parts: Vec<blocks::Made>,
        pages: &[(Card, String)],
    ) -> Result<Self> {
        let sources: Vec<_> = pages
            .iter()
            .map(|(card, url)| Source::guest(card, url.clone(), "", None, 0))
            .collect();
        let mut answer = Answer::default();
        for made in parts {
            answer.put_up(made)?;
        }
        let read = written::read(&super::made::over(words), &Pages::new(&sources, ""));
        answer.write(read)?;
        Ok(Self {
            outputs: answer.render(&sources, words)?,
            request: words.to_owned(),
            asks: None,
            road: None,
            answer,
            sources,
        })
    }
}

/// Parts and words count the pages of their own call. This is what those are
/// among all.
fn counted(value: &mut Value, numbers: &[Citation]) -> std::result::Result<(), String> {
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                // What is known of a thing is called as its maker calls it.
                if name == "facts" {
                    continue;
                }
                let page = (name == "page").then(|| value.as_u64()).flatten();
                match page {
                    Some(page) => *value = json!(number(page, numbers)?),
                    None => counted(value, numbers)?,
                }
            }
        }
        Value::Array(all) => {
            for value in all {
                counted(value, numbers)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn number(page: u64, numbers: &[Citation]) -> std::result::Result<Citation, String> {
    let at = usize::try_from(page).ok().and_then(|n| n.checked_sub(1));
    let is = at.and_then(|at| numbers.get(at).copied());
    is.ok_or_else(|| {
        format!(
            "There is no page {page} among the {} you gave.",
            numbers.len()
        )
    })
}

/// The same for "[2]" in words. What is no page of theirs stays as it is.
fn counted_words(words: &str, numbers: &[Citation]) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(open) = rest.find('[') {
        let (before, from) = rest.split_at(open + 1);
        out.push_str(before);
        let end = from.find(']').filter(|end| *end > 0);
        let page = end.and_then(|end| {
            let page = number(from[..end].parse().ok()?, numbers).ok()?;
            Some((page.to_string(), end))
        });
        rest = from;
        if let Some((page, end)) = page {
            out.push_str(&page);
            rest = &from[end..];
        }
    }
    out.push_str(rest);
    out
}

impl Worker<'_> {
    /// Works out what would stand there, and says what of it does not hold.
    /// `got` is what was found out for it by now.
    pub(crate) fn work_out(
        &mut self,
        session: outside::Session,
        put: &Put,
        got: &[(Want, Got)],
    ) -> std::result::Result<Stood, String> {
        let fails = |_| "It could not be put up just now. Try again in a moment.".to_owned();
        let key = key_of(&session).map_err(fails)?;
        let kept = self.kept_answer(key).map_err(fails)?;
        let previous = kept.as_ref().map_or(0, |s| s.generation);
        let title = self.card(session.scope, session.card);
        let own = title.map_err(|e| fails(e.into()))?;
        let mut state = match kept {
            Some(state) => state,
            None => {
                let words = put.words.as_deref().unwrap_or(&own.title);
                let revision = self.snapshot(session.scope);
                let revision = revision.map_err(|e| fails(e.into()))?.revision;
                State::begin(
                    key,
                    Request {
                        spoken: false,
                        does: false,
                        picked: None,
                        words: title_of(words),
                        selected: vec![],
                        beside: false,
                        typed: false,
                        workspace: false,
                        workflows: vec![],
                        before: vec![],
                        after: None,
                        aside: false,
                    },
                    session.card,
                    Earlier::default(),
                    vec![],
                    revision,
                    revision,
                )
            }
        };
        let numbers = state.takes(&put.pages)?;
        if let Some(text) = &put.own {
            state.takes_own(&own, text)?;
        }
        let all: Vec<_> = (1..=state.sources.len() as Citation).collect();
        let numbers = match put.pages.is_empty() {
            true => all,
            false => numbers,
        };
        let mut told = vec![];
        for id in &put.away {
            if !state.answer.take_down(&blocks::key(id)) {
                return Err(format!("There is no part called {id}."));
            }
        }
        let mut new = vec![];
        for (name, args) in &put.parts {
            let mut args = args.clone();
            let called = args["id"].as_str().unwrap_or(name).to_owned();
            let says = |why: String| format!("{called}: {why}");
            counted(&mut args, &numbers).map_err(says)?;
            // What the person said to it was never heard here.
            let asked = args["asked"].as_str().unwrap_or_default();
            let words = format!("{}\n{asked}", own.title);
            let seen = Evidence::new(&state.sources, &words);
            let Told { mut made, notes } = blocks::call(name, &args, seen).map_err(says)?;
            made.follow(state.answer.made());
            if let Some(again) = made.again(state.answer.made()) {
                return Err(says(again));
            }
            told.extend(notes);
            new.push(made.id.clone());
            let full = |_| "There is no room for more parts. Take some away first.".to_owned();
            state.answer.put_up(made).map_err(full)?;
        }
        if state.answer.made().is_empty() {
            return Err("Nothing would stand there. Give at least one part.".into());
        }
        if let Some(words) = &put.words {
            let words = super::made::over(&counted_words(words, &numbers));
            let made_up = super::made::made_up(&state.answer, &state.sources, &own.title, &words);
            told.extend(made_up.into_iter().map(|figure| {
                format!("{figure} is in your words, and in no part and on no page.")
            }));
            let pages = Pages::new(&state.sources, "");
            let parts = written::read(&words, &pages);
            state.answer.write(parts).map_err(fails)?;
        }
        if state.answer.blocks().is_empty() {
            return Err(
                "Say over them what it comes to: words with one sentence after \"# \".".into(),
            );
        }
        for (want, got) in got {
            state.answer.take_in(want.clone(), got.clone());
        }
        let board = state.answer.board(false);
        for id in &new {
            let Some(made) = board.block(id) else {
                continue;
            };
            told.extend(
                board
                    .unanswered(made)
                    .into_iter()
                    .map(|w| format!("Not worked out: {w}")),
            );
            told.extend(
                board
                    .sum_of(made)
                    .map(|sum| format!("{id} comes to {sum}.")),
            );
        }
        // What did not come in time the last time is asked for once more.
        let made = state.answer.made().iter();
        let mut wants: Vec<Want> = vec![];
        for want in made.flat_map(blocks::Made::wants) {
            let had = state.answer.got().iter().any(|(had, _)| *had == want);
            if !had && !wants.contains(&want) {
                wants.push(want);
            }
        }
        Ok(Stood {
            state,
            previous,
            wants,
            told,
        })
    }

    /// Puts it on the canvas, or in the place of what stood there. The card,
    /// and whether it is a new one.
    pub(crate) fn stand(
        &mut self,
        session: outside::Session,
        stood: Stood,
    ) -> Result<(CardId, bool)> {
        let Stood {
            mut state,
            previous,
            ..
        } = stood;
        let (key, scope) = (key_of(&session)?, session.scope);
        let known = state.card;
        let (card, resource) = match known {
            Some(card) => card,
            None => self.answer_card(&session, &state.request.words)?,
        };
        state.card = Some((card, resource));
        state.status = TaskState::Done;
        state.generation = previous + 1;
        for (index, source) in state.sources.iter().enumerate() {
            let read = Activity::Read(source.card, (index + 1) as u16);
            if source.page.is_some() && !state.record.contains(&read) {
                state.record.push(read);
            }
        }
        if known.is_none() {
            state.record.push(Activity::Answer(card));
        }
        state.validate(key)?;
        self.edit(
            scope,
            0,
            CanvasEdit::SaveRun {
                run: key.run,
                previous,
                bytes: encoded(&state)?,
            },
        )?;
        Ok((card, known.is_none()))
    }

    /// What this piece of work put up so far.
    fn kept_answer(&mut self, key: Key) -> Result<Option<State>> {
        let (send, kept) = std::sync::mpsc::channel();
        let load = CanvasEdit::LoadRun {
            run: key.run,
            reply: Box::new(move |bytes| {
                let _ = send.send(bytes);
            }),
        };
        match self.edit(key.scope(), 0, load) {
            Ok(_) => {}
            Err(crate::Error::Missing) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let bytes = kept.try_recv().map_err(|_| Error::Unavailable)?;
        let state: State = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        state.validate(key)?;
        Ok(Some(state))
    }

    fn answer_card(
        &mut self,
        session: &outside::Session,
        title: &str,
    ) -> Result<(CardId, ResourceId)> {
        let scope = session.scope;
        let base = self.snapshot(scope)?.revision;
        let draft = tools::answer_resource(title);
        let op = self.apply(scope, base, Intent::CreateObject(Box::new(draft)))?;
        let resource = op.changes.iter().find_map(|c| match c {
            Change::Resource(id) => Some(*id),
            _ => None,
        });
        let resource = resource.ok_or(Error::Unavailable)?;
        let content = Open::Reference {
            title: title.to_owned(),
            kind: CardKind::Answer(resource),
        };
        let origin = Origin::Agent(session.card);
        let op = self.apply(scope, op.revision, Intent::Open { origin, content })?;
        Ok((opened(&op)?, resource))
    }
}

impl State {
    /// Pages it goes by from now on, and as what they count among all.
    fn takes(&mut self, pages: &[Source]) -> std::result::Result<Vec<Citation>, String> {
        let mut numbers = vec![];
        for page in pages {
            let url = |s: &Source| s.page.as_ref().map(|(url, _)| url.clone());
            let at = self.sources.iter().position(|s| url(s) == url(page));
            let at = match at {
                // It was read again since.
                Some(at) => {
                    self.sources[at] = page.clone();
                    at
                }
                None if self.sources.len() < MAX_SOURCES => {
                    self.sources.push(page.clone());
                    self.sources.len() - 1
                }
                None => {
                    return Err(format!(
                    "This piece of work goes by {MAX_SOURCES} pages already, and that is the most."
                ))
                }
            };
            numbers.push(at as Citation + 1);
        }
        Ok(numbers)
    }

    /// What the program found itself. The newest of it is kept.
    fn takes_own(&mut self, card: &Card, text: &str) -> std::result::Result<(), String> {
        if !safe(text, OWN) {
            return Err("What you give as your own is too long, or holds a key or password. Give only the lines the figures stand in.".into());
        }
        let now = jiff::Timestamp::now().as_millisecond();
        let at = self.sources.iter().position(|s| s.card == card.id);
        let before = at.map(|at| self.sources[at].text.as_str());
        let mut all = format!("{}\n{text}", before.unwrap_or_default());
        if all.len() > OWN {
            let from = all.ceil_char_boundary(all.len() - OWN);
            let line = all[from..].find('\n').map_or(from, |n| from + n + 1);
            all.drain(..line);
        }
        let source = Source::own(card, all.trim_start().to_owned(), now);
        match at {
            Some(at) => self.sources[at] = source,
            None if self.sources.len() < MAX_SOURCES => self.sources.push(source),
            None => return Err("There is no room for more to go by.".into()),
        }
        Ok(())
    }
}

fn key_of(session: &outside::Session) -> Result<Key> {
    let scope = session.scope;
    Ok(Key {
        profile: scope.profile,
        space: scope.space,
        workspace: scope.workspace.ok_or(Error::Missing)?,
        run: session.run,
    })
}

/// The first line of what is said over it.
fn title_of(words: &str) -> String {
    let first = words.lines().map(str::trim).find(|l| !l.is_empty());
    let first = first.unwrap_or_default().trim_start_matches('#');
    zephium_control::reply::line(first, 150)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_words_count_the_pages_of_their_own_call() {
        let numbers = [4, 2];
        let mut part = json!({"id":"a","items":[{"name":"One","page":1},{"name":"Two","page":2,"facts":{"page":12}}]});
        counted(&mut part, &numbers).unwrap();
        assert_eq!(part["items"][0]["page"], 4);
        assert_eq!(part["items"][1]["page"], 2);
        assert_eq!(part["items"][1]["facts"]["page"], 12);
        assert!(counted(&mut json!({"page":3}), &numbers).is_err());
        let words = counted_words("# One [1], [two], a[0] and [2] [", &numbers);
        assert_eq!(words, "# One [4], [two], a[0] and [2] [");
    }
}
