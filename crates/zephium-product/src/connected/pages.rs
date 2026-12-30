//! Searching, and pages: opening, reading and pressing what is on them.
use super::*;
use workspace::{Activity, Effect, Event, ReadMode};

/// About 1500 words of another model's reading at once.
const PART: usize = 6000;
/// The rest of a page the model may still page through.
const WHOLE: usize = 200_000;

fn unread(error: workspace::Error) -> Refusal {
    use workspace::Error as E;
    match error {
        E::Missing => Refusal::NotFound,
        E::Stale => Refusal::say("The page changed meanwhile. read it again."),
        E::Consent => Refusal::say(
            "The page shows only its cookie question, and that is the person's to answer.",
        ),
        E::Invalid => Refusal::say(
            "Agents can't read that page. It may not exist, want a sign-in, or ask for proof that a person is there.",
        ),
        E::Capacity => Refusal::Busy,
        _ => Refusal::say(
            "The page could not be read. It may be slow or refuse to be read. Try another one.",
        ),
    }
}

/// A part of a long text, and where the next one starts.
fn part(text: &str, from: usize, id: &str) -> Told<(String, Option<String>)> {
    if from > 0 && from >= text.len() {
        return Err(Refusal::say("That is past the end of it."));
    }
    let from = text.floor_char_boundary(from);
    let rest = &text[from..];
    if rest.len() <= PART {
        return Ok((rest.into(), None));
    }
    let end = rest.floor_char_boundary(PART);
    // At the end of a line, so nothing is read in two halves.
    let end = rest[..end]
        .rfind('\n')
        .filter(|&n| n > PART / 2)
        .unwrap_or(end);
    let next = from + end;
    Ok((
        rest[..end].into(),
        Some(format!(
            "read {id} from {next} ({} of {} letters read)",
            next,
            text.len()
        )),
    ))
}

/// The passages that name all of these words, each under its heading.
fn about(text: &str, find: &str) -> Option<String> {
    let words: Vec<_> = find.split_whitespace().map(str::to_lowercase).collect();
    let (mut out, mut heading) = (String::new(), None);
    for passage in text.lines() {
        if passage.starts_with("## ") {
            heading = Some(passage);
        }
        let low = passage.to_lowercase();
        if words.is_empty() || !words.iter().all(|w| low.contains(w)) {
            continue;
        }
        if let Some(heading) = heading.take()
            && heading != passage
        {
            out.push_str(heading);
            out.push('\n');
        }
        out.push_str(passage);
        out.push('\n');
        if out.len() > PART {
            break;
        }
    }
    (!out.is_empty()).then_some(out)
}

fn shown(text: &str, name: &str, find: Option<&str>, from: Option<u32>) -> Told<Reply> {
    if let Some(find) = find {
        return Ok(match about(text, find) {
            Some(text) => Reply {
                said: vec!["Passages of it that name all of these words:".into()],
                text: Some(text),
                ..Reply::default()
            },
            None => Reply::said(
                "No passage names all of these words. Try fewer, or read it without find.",
            ),
        });
    }
    let (text, more) = part(text, from.unwrap_or(0) as usize, name)?;
    Ok(Reply {
        text: Some(text),
        more,
        ..Reply::default()
    })
}

/// A page's words as one text.
pub fn written(found: &workspace::Found) -> String {
    let mut text = String::new();
    if let Some(day) = &found.dated {
        text.push_str(&format!("Dated {day}\n"));
    }
    text.push_str(&written_out(found.passages.iter().cloned()));
    text
}

/// The words of a page one under the other, as far as they are fit to be read.
pub fn written_out(passages: impl Iterator<Item = workspace::Passage>) -> String {
    let mut text = String::new();
    for p in passages {
        if !safe(&p.text, 65_536) {
            continue;
        }
        if p.heading {
            text.push_str("## ");
        }
        text.push_str(p.text.trim());
        text.push('\n');
        if text.len() > WHOLE {
            break;
        }
    }
    text
}

impl WorkspaceControl {
    pub(super) async fn search(&self, at: Place, p: catalog::Search) -> Told<Reply> {
        let web = self.web()?.clone();
        // Never a key, a card number or anything else that must not leave.
        if !safe(&p.query, 4096)
            || zephium_core::work::search::validate_public_search_query(&p.query).is_err()
        {
            return Err(Refusal::say(
                "That looks like something private. Search without it.",
            ));
        }
        let visit = self.visit(&at, &p.query).await?;
        let session = visit.session;
        let origin = visit.origin();
        let query = p.query.trim().to_owned();
        let card = at
            .step(Right::Change, move |w| {
                let base = w.snapshot(session.scope).map_err(refusal)?.revision;
                let content = Open::Search(query);
                let opened = w.apply(session.scope, base, Intent::Open { origin, content });
                let card = opened.and_then(outside::opened).map_err(refusal)?;
                w.lay_out(&session, card).map_err(refusal)
            })
            .await?;
        self.visits.settle(&at.caller.client, visit.key().workspace);
        web.tell(session.run, Event::Card(card.id, card.kind.clone()));
        web.tell(session.run, Event::Step(Activity::Search(card.id)));
        let searched = visit
            .unless_stopped(async {
                web.search(visit.key(), &card).await.map_err(|e| match e {
                    workspace::Error::Capacity => Refusal::Busy,
                    workspace::Error::Consent => Refusal::say("The person's search engine wants an answer from a person before it shows results. Tell them: another engine can be chosen in Settings, under Search. Meanwhile open takes any address you know."),
                    _ => Refusal::say("The search engine gave no results just now. Try other words, or again in a moment."),
                })
            })
            .await;
        let result = match searched {
            Ok(subject) => {
                visit.keep_subject(card.id, Arc::new(subject));
                self.results(&at, card.id, 0).await
            }
            Err(e) => Err(e),
        };
        self.last_words(&at, &visit, result)
    }

    /// The results kept with a search, also with one the person made.
    async fn results(&self, at: &Place, card: CardId, from: usize) -> Told<Reply> {
        let web = self.web()?.clone();
        let scope = at.scope;
        let live = self.visits.subject(&at.caller.client, card);
        at.step(Right::Look, move |w| {
            let subject = found_by(w, scope, card, live)?;
            let name = card_name(w, scope, card)?;
            Ok(found::list(&subject, web.as_ref(), &name, from))
        })
        .await
    }

    /// Adds what the person said to the program meanwhile.
    fn last_words(&self, at: &Place, visit: &visit::Turn, reply: Told<Reply>) -> Told<Reply> {
        let mut reply = reply?;
        at.still(Right::Change)?;
        for words in visit.said() {
            reply.said.push(format!("The person says: {words}"));
        }
        Ok(reply)
    }

    pub(super) async fn open(&self, at: Place, p: catalog::Open) -> Told<Reply> {
        let web = self.web()?.clone();
        let what = p.what.trim().to_owned();
        let (url, title) = if what.contains("://") {
            (what, String::new())
        } else if let Some((search, number)) = what.rsplit_once('.')
            && let Ok(number) = number.parse::<usize>()
            && search.len() >= 4
            && !search.contains('.')
        {
            let bound = at.caller.session.is_some();
            let (search, web, scope) = (search.to_owned(), web.clone(), at.scope);
            let (visits, client) = (self.visits.clone(), at.caller.client.clone());
            at.step(Right::Look, move |w| {
                let (scope, card) = find_card(w, scope, &search, bound)?;
                let live = visits.subject(&client, card.id);
                let subject = found_by(w, scope, card.id, live)?;
                let hits = found::hits(&subject, web.as_ref());
                let hit = number.checked_sub(1).and_then(|n| hits.get(n));
                let item = &hit.ok_or(Refusal::NotFound)?.first.item;
                Ok((item.url.to_string(), item.title.clone()))
            })
            .await?
        } else if what.contains('.') && !what.contains(char::is_whitespace) {
            (format!("https://{what}"), String::new())
        } else {
            return Err(Refusal::say(
                "open takes an https address or a result like 7k2q.3. search finds them.",
            ));
        };
        let url = web.address(&url).ok_or_else(|| {
            Refusal::say("Only public pages open here: no local or private addresses, and none the person keeps from agents.")
        })?;
        let visit = self.visit(&at, title_or_host(&title, &url)).await?;
        let session = visit.session;
        let origin = visit.origin();
        let (address, name) = (url.clone(), title.clone());
        let card = at
            .step(Right::Change, move |w| {
                let snapshot = w.snapshot(session.scope).map_err(refusal)?;
                let canvas = snapshot.canvas.as_ref().ok_or(Refusal::NotFound)?;
                let open = canvas.cards.iter().filter(|c| c.origin == origin);
                for card in open {
                    if let CardKind::Page(id) = card.kind
                        && let Ok(View::Page { url, .. }) = w.read(session.scope, Query::Page(id))
                        && url == address
                    {
                        return Ok(card.clone());
                    }
                }
                let content = Open::Page {
                    url: address,
                    title: name,
                };
                let opened = w.apply(
                    session.scope,
                    snapshot.revision,
                    Intent::Open { origin, content },
                );
                let card = opened.and_then(outside::opened).map_err(refusal)?;
                if let Some(record) = w.records.sessions.get_mut(&session.run) {
                    let _ = record.page_used(card, 0);
                }
                w.lay_out(&session, card).map_err(refusal)
            })
            .await?;
        self.visits.settle(&at.caller.client, visit.key().workspace);
        web.tell(session.run, Event::Card(card.id, card.kind.clone()));
        web.tell(session.run, Event::Step(Activity::Opened(card.id)));
        web.show(visit.key(), card.id);
        let work = visit
            .unless_stopped(self.page(&at, &visit, &card, &url))
            .await;
        let result = async {
            let text = work?;
            let (scope, card) = (at.scope, card.id);
            let name = at
                .step(Right::Look, move |w| card_name(w, scope, card))
                .await?;
            let mut reply = shown(&text, &name, None, None)?;
            reply.said.insert(0, format!("Opened as page {name}."));
            reply.items.push(Item {
                facts: url.clone(),
                ..Item::default()
            });
            Ok(reply)
        }
        .await;
        self.last_words(&at, &visit, result)
    }

    /// The words of a page opened for the program: as anyone gets them, or
    /// from the page on screen when it says little without being run.
    async fn page(
        &self,
        at: &Place,
        visit: &visit::Visit,
        card: &Card,
        url: &str,
    ) -> Told<Arc<str>> {
        if let Some(text) = visit.text(card.id, url) {
            return Ok(text);
        }
        const LITTLE: usize = 400;
        let web = self.web()?;
        let key = visit.key();
        web.tell(key.run, Event::Step(Activity::Opened(card.id)));
        let plain = web.words(key, url.to_owned()).await;
        let mut text = match &plain {
            Ok(found) => {
                let title = found.title.trim();
                let body = written(found);
                if title.is_empty() || !safe(title, 4096) {
                    body
                } else {
                    format!("# {}\n{body}", line(title, 200))
                }
            }
            Err(_) => String::new(),
        };
        if text.len() < LITTLE {
            match shown_page(web.as_ref(), key, card).await {
                Ok(read) if read.text.len() > text.len() => text = read.text,
                Err(e) if text.is_empty() => return Err(e),
                _ => {}
            }
        }
        at.still(Right::Change)?;
        if text.trim().is_empty() {
            return Err(unread(workspace::Error::Unavailable));
        }
        visit.step(web.as_ref(), Activity::Read(card.id, 0));
        let text: Arc<str> = text.into();
        let picture = plain
            .ok()
            .and_then(|found| found.picture)
            .filter(|url| safe(url, 4096))
            .and_then(|url| web.address(&url));
        visit.keep_text(card.id, url.to_owned(), text.clone(), picture);
        Ok(text)
    }

    pub(super) async fn read(&self, at: Place, p: catalog::Read) -> Told<Reply> {
        let (scope, id) = (at.scope, p.id.clone());
        let bound = at.caller.session.is_some();
        let what = at
            .step(Right::Look, move |w| thing(w, scope, &id, bound))
            .await?;
        let (find, from) = (p.find.as_deref(), p.from);
        match what {
            Thing::Text(title, text) => {
                let mut reply = shown(&text, &p.id, find, from)?;
                reply.items.push(Item {
                    title,
                    ..Item::default()
                });
                Ok(reply)
            }
            Thing::Results(scope, card) => {
                let at = Place { scope, ..at };
                let from = from.map_or(0, |n| n.saturating_sub(1)) as usize;
                self.results(&at, card.id, from).await
            }
            Thing::Answer(scope, card) => {
                let text = self.web()?.answer(scope, card.id).await.map_err(refusal)?;
                at.still(Right::Look)?;
                shown(&text, &p.id, find, from)
            }
            Thing::Page {
                scope,
                card,
                url,
                public,
            } => {
                if !at.caller.work {
                    return Err(Refusal::say(
                        "Reading a page is work, and the person lets you only look. They can change that in Settings, under Connections.",
                    ));
                }
                if !public {
                    kept_private(self.web()?.as_ref(), &url)?;
                }
                // It works where the page is.
                let at = Place { scope, ..at };
                let visit = self.visit(&at, title_or_host(&card.title, &url)).await?;
                let work = async {
                    if public {
                        self.page(&at, &visit, &card, &url).await
                    } else {
                        self.own_page(&at, &visit, &card, &url).await
                    }
                };
                let text = visit.unless_stopped(work).await;
                let reply = text.and_then(|text| shown(&text, &p.id, find, from));
                self.last_words(&at, &visit, reply)
            }
        }
    }

    /// A page the person has open, signed in as they are. They are asked once
    /// for each site, and it is read only from the screen.
    async fn own_page(
        &self,
        at: &Place,
        visit: &visit::Visit,
        card: &Card,
        url: &str,
    ) -> Told<Arc<str>> {
        let web = self.web()?;
        let site = sites::site_of(url).ok_or(Refusal::Private)?;
        let grant = at.grant()?;
        if !grant.pages && !grant.sites.contains(&site) {
            let yes = self
                .ask(
                    at.execution.name(),
                    visit,
                    card.id,
                    Effect::Enter,
                    format!("https://{site}/"),
                    (site.clone(), None),
                )
                .await?;
            if !yes {
                return Err(Refusal::Declined);
            }
            at.still(Right::Change)?;
            let (scope, id) = (at.scope, card.id);
            let (now, latest) = at
                .step(Right::Change, move |w| shown_at(w, scope, id))
                .await?;
            if now.changed != card.changed || latest != url {
                return Err(Refusal::say("The page changed. Read it again."));
            }
            let mut grants = self.grants.lock().map_err(|_| Refusal::Unavailable)?;
            let key = (at.caller.client.clone(), at.scope.space);
            let live = grants.get_mut(&key).ok_or(Refusal::Unauthorized)?;
            if *at.revoked.borrow() {
                return Err(Refusal::Scope);
            }
            if live.grant.sites.len() < 256 {
                live.grant.sites.push(site.clone());
            }
            drop(grants);
            web.site_allowed(&at.caller.client, &site);
            self.notify_access();
        }
        let read = async {
            let mut tries = 0;
            loop {
                // The person may have gone elsewhere in it since. The yes was
                // for this site: this revision of the card is read or nothing.
                let (scope, id) = (at.scope, card.id);
                let (now, url) = at
                    .step(Right::Change, move |w| shown_at(w, scope, id))
                    .await?;
                kept_private(web.as_ref(), &url)?;
                if sites::site_of(&url).as_ref() != Some(&site) {
                    return Err(Refusal::say(
                        "The page is on another site now. Read it again if you still need it.",
                    ));
                }
                if tries == 0 {
                    web.tell(visit.session.run, Event::Step(Activity::Visited(card.id)));
                }
                tries += 1;
                match web.read(visit.key(), &now, ReadMode::Workspace).await {
                    // Coming on screen changes the card too.
                    Err(workspace::Error::Stale) if tries < 4 => {}
                    read => return read.map_err(unread),
                }
            }
        };
        let read = tokio::time::timeout(ON_SCREEN, read).await.map_err(|_| {
            Refusal::say("The page is not on the person's screen, and it is read only from there. Ask them to open it.")
        })??;
        at.still(Right::Change)?;
        visit.step(web.as_ref(), Activity::Read(card.id, 0));
        Ok(read.text.into())
    }

    pub(super) async fn press(&self, at: Place, p: catalog::Use) -> Told<Reply> {
        let web = self.web()?.clone();
        let (scope, id, caller) = (at.scope, p.id.clone(), at.caller.clone());
        let (scope, card, url) = at
            .step(Right::Change, move |w| {
                let (scope, card) = find_card(w, scope, &id, caller.session.is_some())?;
                let CardKind::Page(page) = card.kind else {
                    return Err(Refusal::say("use works on a page you opened."));
                };
                if !w.made_by(scope, &card, &caller) {
                    return Err(Refusal::say(
                        "That page is the person's. open its address to have one of your own.",
                    ));
                }
                let View::Page { url, .. } = w.read(scope, Query::Page(page)).map_err(refusal)?
                else {
                    return Err(Refusal::NotFound);
                };
                Ok((scope, card, url))
            })
            .await?;
        let at = Place { scope, ..at };
        let visit = self.visit(&at, title_or_host(&card.title, &url)).await?;
        let key = visit.key();
        let work = async {
            let pressed = match p.press {
                Some(number) => {
                    let (changed, mut action) = visit.take_offer(card.id, number)?;
                    web.bind_value(key, &mut action, p.value).map_err(|_| {
                        Refusal::say("List controls again. Only an ordinary field takes a value.")
                    })?;
                    let effect = action.effect;
                    let approved = match web.decide(key, effect) {
                        authority::Decision::Refused(_) => {
                            return Err(Refusal::say("The person never lets agents do that."))
                        }
                        authority::Decision::Allowed => false,
                        authority::Decision::NeedsYou(effect) => {
                            let target = action.target.clone();
                            let preview = (line(&action.preview, 512), action.cost.clone());
                            if !self
                                .ask(
                                    at.execution.name(),
                                    &visit,
                                    card.id,
                                    effect,
                                    target,
                                    preview,
                                )
                                .await?
                            {
                                return Err(Refusal::Declined);
                            }
                            true
                        }
                    };
                    // Held until this says how it went, also when the program
                    // goes away before it could be done.
                    let mut held = Held(web.as_ref(), key.run, Activity::Refused);
                    let pressing = async {
                        at.still(Right::Change)?;
                        let (scope, id) = (at.scope, card.id);
                        let (now, latest) = at
                            .step(Right::Change, move |w| shown_at(w, scope, id))
                            .await?;
                        if now.changed != changed || latest != url {
                            return Err(Refusal::Conflict);
                        }
                        kept_private(web.as_ref(), &latest)?;
                        visit.forget_text(card.id);
                        held.2 = Activity::Uncertain;
                        let done = web.press(key, card.id, changed, action, approved).await;
                        held.2 = match done {
                            Ok(()) | Err(workspace::Error::Unknown) => {
                                Activity::Used(card.id, effect)
                            }
                            Err(_) => Activity::Refused,
                        };
                        Ok(done)
                    };
                    let done = pressing.await;
                    drop(held);
                    match done? {
                        Ok(()) => Some("Pressed. The page now:"),
                        // It was pressed; what came of it cannot be told.
                        Err(workspace::Error::Unknown) => Some(
                            "Pressed, but the page does not show what came of it. Don't press again before you know. The page now:",
                        ),
                        Err(e) => return Err(unread(e)),
                    }
                }
                None => None,
            };
            let read = shown_page(web.as_ref(), key, &card).await?;
            at.still(Right::Change)?;
            let (scope, id) = (at.scope, card.id);
            let changed = at
                .step(Right::Look, move |w| w.card(scope, id).map_err(refusal))
                .await?
                .changed;
            let list = read.actions.iter().enumerate();
            let list = list.map(|(i, a)| Item {
                id: (i + 1).to_string(),
                kind: match web.decide(key, a.effect) {
                    authority::Decision::Allowed => "free",
                    authority::Decision::Refused(_) => "blocked",
                    _ => "asks the person",
                }
                .into(),
                title: a.preview.clone(),
                ..Item::default()
            });
            let mut reply = Reply {
                said: vec![pressed
                    .unwrap_or("What can be pressed. press takes its number.")
                    .into()],
                items: list.collect(),
                ..Reply::default()
            };
            if reply.items.is_empty() {
                reply
                    .said
                    .push("Nothing on this page can be pressed now.".into());
            }
            if pressed.is_some() {
                reply.text = Some(line_part(&read.text));
            }
            visit.offer(card.id, changed, read.actions);
            Ok(reply)
        };
        let result = visit.unless_stopped(work).await;
        self.last_words(&at, &visit, result)
    }
}

/// The page something is pressed on, and what became of that.
struct Held<'a>(&'a dyn Web, ResourceId, Activity);
impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.tell(self.1, Event::Step(self.2));
    }
}

/// A page as it is now, and where it is.
fn shown_at(w: &mut Worker, scope: Scope, id: CardId) -> Told<(Card, String)> {
    let card = w.card(scope, id).map_err(refusal)?;
    let CardKind::Page(page) = card.kind else {
        return Err(Refusal::NotFound);
    };
    match w.read(scope, Query::Page(page)).map_err(refusal)? {
        View::Page { url, .. } => Ok((card, url)),
        _ => Err(Refusal::NotFound),
    }
}

/// Pages that no yes opens for an agent.
fn kept_private(web: &dyn Web, url: &str) -> Told<()> {
    if web.address(url).is_none() || WorkContextTabV1::from_page("", url).is_none() {
        return Err(Refusal::Private);
    }
    Ok(())
}

/// How long a page may take to come on screen, where alone it is run.
const ON_SCREEN: std::time::Duration = std::time::Duration::from_secs(60);

async fn shown_page(web: &dyn Web, key: Key, card: &Card) -> Told<workspace::Reading> {
    tokio::time::timeout(ON_SCREEN, web.read(key, card, ReadMode::Public))
        .await
        .map_err(|_| {
            Refusal::say("This page shows its words only on screen, and its workspace is not in front. The person can open it, or try another page.")
        })?
        .map_err(unread)
}

fn line_part(text: &str) -> String {
    text[..text.floor_char_boundary(2000)].to_owned()
}
fn title_or_host<'a>(title: &'a str, url: &'a str) -> &'a str {
    if !title.trim().is_empty() && !title.contains("://") {
        return title;
    }
    let host = url.split_once("://").map_or(url, |(_, rest)| rest);
    host.split(['/', '?', '#']).next().unwrap_or(host)
}

/// What a search found: as it came, or else as its card keeps it.
fn found_by(
    w: &Worker,
    scope: Scope,
    card: CardId,
    live: Option<Arc<zephium_search::Subject>>,
) -> Told<Arc<zephium_search::Subject>> {
    if let Some(live) = live {
        return Ok(live);
    }
    let CardKind::Search(id) = w.card(scope, card).map_err(refusal)?.kind else {
        return Err(Refusal::NotFound);
    };
    let View::Search { query, results } = w.read(scope, Query::Search(id)).map_err(refusal)? else {
        return Err(Refusal::NotFound);
    };
    let body = results
        .ok_or_else(|| Refusal::say("This search has no results kept. Search for it yourself."))?;
    zephium_search::Subject::restore(&query, &body)
        .map(Arc::new)
        .map_err(|_| Refusal::Unavailable)
}

enum Thing {
    Text(String, String),
    Results(Scope, Card),
    Answer(Scope, Card),
    Page {
        scope: Scope,
        card: Card,
        url: String,
        public: bool,
    },
}

/// Whatever the id stands for: a card, a task or a skill.
fn thing(w: &Worker, scope: Scope, id: &str, bound: bool) -> Told<Thing> {
    if let Some(name) = id.strip_prefix("skill:") {
        if bound {
            return Err(Refusal::Bound);
        }
        let own = w.library(scope, "").map_err(refusal)?.skills;
        let skill = workspace::describe(&own)
            .into_iter()
            .find(|s| look::skill(&s.name) == look::skill(name))
            .ok_or(Refusal::NotFound)?;
        return if safe(&skill.body, 65_536) {
            Ok(Thing::Text(skill.name, skill.body))
        } else {
            Err(Refusal::Private)
        };
    }
    let (scope, card) = match find_card(w, scope, id, bound) {
        Err(Refusal::NotFound) => {
            let mut tasks = look::open_tasks(w, scope)?;
            if bound {
                tasks.retain(|t| t.context.workspace == scope.workspace)
            }
            let ids: Vec<_> = tasks.iter().map(|t| t.id.to_string()).collect();
            let id = pick(id, &ids)?.ok_or(Refusal::NotFound)?;
            let task = tasks.iter().find(|t| t.id.to_string() == *id);
            return task_text(task.ok_or(Refusal::NotFound)?);
        }
        found => found?,
    };
    let text = |text: String| {
        if safe(&text, 1 << 20) {
            Ok(Thing::Text(open_words(&card.title), text))
        } else {
            Err(Refusal::Private)
        }
    };
    match card.kind {
        CardKind::Page(page) => {
            let View::Page { url, .. } = w.read(scope, Query::Page(page)).map_err(refusal)? else {
                return Err(Refusal::NotFound);
            };
            let canvas = w.snapshot(scope).map_err(refusal)?.canvas;
            let public = canvas
                .and_then(|c| c.pages.get(&card.id).map(|p| p.anonymous))
                .unwrap_or(false);
            Ok(Thing::Page {
                scope,
                card,
                url,
                public,
            })
        }
        CardKind::AgentSession(run) => {
            let row = w
                .records
                .sessions
                .get(&run)
                .filter(|r| r.session.scope == scope && r.session.card == card.id)
                .ok_or(Refusal::NotFound)?;
            let facts = row
                .steps
                .iter()
                .rev()
                .take(20)
                .rev()
                .filter(|s| safe(s, 512) && !s.contains("://"))
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            text(facts)
        }
        CardKind::Search(_) => Ok(Thing::Results(scope, card)),
        CardKind::Answer(_) if matches!(card.origin, Origin::Agent(_)) => {
            Ok(Thing::Answer(scope, card))
        }
        CardKind::Note(id) | CardKind::Answer(id) | CardKind::Table(id) => {
            let View::Resource(r) = w.read(scope, Query::Resource(id)).map_err(refusal)? else {
                return Err(Refusal::NotFound);
            };
            match r.draft.content {
                ResourceContent::Note { document } => text(document.plain_text()),
                ResourceContent::Object { object } => text(object.data.plain_text()),
                _ => Err(Refusal::NotFound),
            }
        }
        CardKind::Task(id) => {
            let View::Task(task) = w.read(scope, Query::Task(id)).map_err(refusal)? else {
                return Err(Refusal::NotFound);
            };
            task_text(&task)
        }
        _ => Err(Refusal::say("There are no words to read on that card.")),
    }
}

fn task_text(task: &Task) -> Told<Thing> {
    let mut text = look::task_facts(task);
    for step in &task.plan.steps {
        let done = if step.completed { "x" } else { " " };
        text.push_str(&format!("\n[{done}] {}", step.title));
    }
    if !task.notes.is_empty() {
        text.push('\n');
        text.push_str(&task.notes);
    }
    let text = text.trim_start().to_owned();
    if text.is_empty() || safe(&text, 1 << 20) {
        Ok(Thing::Text(open_words(&task.title), text))
    } else {
        Err(Refusal::Private)
    }
}

#[test]
fn a_long_page_comes_in_parts_that_leave_nothing_out() {
    let page = (0..900)
        .map(|n| format!("Passage {n} é\n"))
        .collect::<String>();
    let (mut from, mut all) = (0, String::new());
    loop {
        let (text, more) = part(&page, from, "7k2q").unwrap();
        all.push_str(&text);
        let Some(more) = more else { break };
        from = more.split(' ').nth(3).unwrap().parse().unwrap();
    }
    assert_eq!(all, page);
    assert!(part(&page, page.len(), "7k2q").is_err());
    let text = "## Size\nIt is small\n## Battery\nThe battery lasts 9 hours\nCharges fast";
    assert_eq!(
        about(text, "BATTERY hours").unwrap(),
        "## Battery\nThe battery lasts 9 hours\n"
    );
    assert!(about(text, "price").is_none());
}
