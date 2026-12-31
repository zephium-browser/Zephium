use super::*;
use crate::door::plan;
use page_reader::{PagePassage, PageReadout, PageRole};
use w::{Action, Job, ReadMode, Reading};
use zephium_core::{
    resources::ResourceContent,
    work::context::{truncate, MAX_CONTEXT_ITEM_BYTES},
};
use zephium_page_assist::{actions::Verb, steps::StepRequest};

/// How long a window may take to show a page before the person is asked to.
const PATIENCE: Duration = Duration::from_secs(3);

pub(super) struct Offer {
    key: Key,
    card: CardId,
    changed: p::Revision,
    page: Page,
    url: String,
    token: ResourceId,
    step: StepRequest,
    passage: Option<PagePassage>,
    effect: Effect,
    preview: String,
    cost: Option<String>,
    issued: Instant,
}

/// What a press that pays costs, in the words of the page.
fn cost(effect: Effect, passages: &[PagePassage]) -> Option<String> {
    let lines = || passages.iter().filter(|p| safe(&p.text)).map(|p| &*p.text);
    (effect == Effect::Pay).then(|| w::total(lines()))?
}

pub(super) fn safe(text: &str) -> bool {
    !text.trim().is_empty()
        && !text.contains('\0')
        && !zephium_agentic::contains_recognized_secret(text)
}
/// A file of words longer than this is not read.
const MOST_FILE: usize = 256 * 1024;

fn reading(text: String) -> Result<Reading> {
    reading_within(text, MAX_CONTEXT_ITEM_BYTES)
}
fn reading_within(text: String, room: usize) -> Result<Reading> {
    if !safe(&text) {
        return Err(Error::Invalid);
    }
    Ok(Reading {
        detail: None,
        text: truncate(&text, room).0,
        actions: vec![],
    })
}

impl Host {
    async fn card(&self, key: Key, card: CardId, changed: p::Revision) -> Result<p::Card> {
        self.runs.check(key)?;
        let View::Card(Some(item)) = self
            .runs
            .product
            .read(key.scope(), Query::Card(card))
            .await?
        else {
            return Err(Error::Missing);
        };
        if super::super::Profile::admit(
            p::authority::Caller::Agent(key),
            &p::authority::Ask::Card {
                scope: self.runs.scope,
                revision_matches: item.changed == changed,
            },
        ) != p::authority::Decision::Allowed
        {
            return Err(Error::Stale);
        }
        Ok(item)
    }
}
impl Runs {
    pub(super) async fn untouched(&self, page: Page) -> bool {
        let (send, recv) = oneshot::channel();
        self.engine.page_input(page.item, page.epoch, move |input| {
            let _ = send.send(input);
        });
        matches!(
            tokio::time::timeout(Duration::from_secs(3), recv).await,
            Ok(Ok(Some(false)))
        )
    }
    pub(super) async fn observe(&self, page: Page) -> Result<PageReadout> {
        let (send, recv) = oneshot::channel();
        self.engine.page_read(page.item, page.epoch, move |r| {
            let _ = send.send(r);
        });
        let read = tokio::time::timeout(Duration::from_secs(8), recv)
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?
            .map_err(|_| Error::Unavailable)?;
        if read.epoch != page.epoch {
            return Err(Error::Stale);
        }
        if page.anonymous
            && read
                .passages
                .iter()
                .take(8)
                .any(|p| w::access_challenge("", &p.text))
        {
            return Err(Error::Invalid);
        }
        Ok(read)
    }
}
impl Host {
    /// Resolve a guest's value against the original field before asking.
    pub(super) fn bind_value(&self, action: &mut Action, value: Option<String>) -> Result<()> {
        self.bind(action, value, false)
    }

    /// `theirs` says the run checked that the person wrote these words, so
    /// they may go into a page of theirs; a guest's go only into one that is
    /// nobody's.
    fn bind(&self, action: &mut Action, value: Option<String>, theirs: bool) -> Result<()> {
        let mut offers = self.offers.lock().map_err(|_| Error::Unavailable)?;
        let offer = offers
            .iter_mut()
            .find(|o| o.token == action.token)
            .ok_or(Error::Stale)?;
        if !matches!(offer.step.verb, Verb::Fill | Verb::Select) {
            return if value.is_none() {
                Ok(())
            } else {
                Err(Error::Invalid)
            };
        }
        let value = value
            .filter(|v| safe(v) && v.len() <= 1024)
            .ok_or(Error::Invalid)?;
        if !(theirs || offer.page.anonymous) || offer.step.value.is_some() {
            return Err(Error::Invalid);
        }
        offer.step.value = Some(value);
        let (resolved, effect) = plan(
            offer.page.anonymous,
            offer.page.item,
            offer.page.epoch,
            &offer.step,
        )?;
        offer.effect = effect;
        offer.preview = resolved.resolved.label;
        action.effect = effect;
        action.preview.clone_from(&offer.preview);
        Ok(())
    }

    /// Any open page of theirs, or an address they were at: as it stands in
    /// their window where one shows it, else as anyone sees it.
    async fn look_into(
        &self,
        key: Key,
        hands: &hands::Hands,
        page: w::hands::Is,
    ) -> Result<w::hands::Shown> {
        use w::hands::Is;
        use w::Host as _;
        let (card, url, title) = match page {
            Is::Front => {
                let (card, room, url, title) = hands.front(key).await.ok_or(Error::Missing)?;
                (Some((room, card)), url, title)
            }
            Is::Card(room, card) => {
                let (url, title) = hands.address(key, card).await?;
                (Some((room, card)), url, title)
            }
            Is::Page(url) => (None, url.clone(), url),
            _ => return Err(Error::Invalid),
        };
        if !self.runs.allowed_site(&url) || super::super::sensitive_page(&url) {
            return Err(Error::Invalid);
        }
        let live = card.and_then(|(room, card)| {
            let there = self.runs.visible.window_scope()?;
            let page = self.runs.visible.page(there, card, None)?;
            let here = there.workspace == Some(room)
                && page_reader::readable(page.item)
                && page_reader::matches_document(page.item, page.epoch, &page_url(&url));
            here.then_some(page)
        });
        let (text, facts) = match live {
            Some(page) => {
                let read = self.runs.observe(page).await?;
                let words = read.passages.iter().map(|p| p.text.as_str());
                let words = words.filter(|text| safe(text)).collect::<Vec<_>>();
                (words.join("\n"), "as it is open now")
            }
            None => {
                let found = self.read_result(key, None, url.clone()).await?;
                if found.blocked() {
                    return Err(Error::Invalid);
                }
                let words = found.passages.iter().map(|p| p.text.as_str());
                (
                    words.collect::<Vec<_>>().join("\n"),
                    "as anyone sees it, not signed in",
                )
            }
        };
        Ok(w::hands::Shown {
            others: true,
            all: 1,
            rows: vec![w::hands::Thing {
                is: card.map(|(room, card)| Is::Card(room, card)),
                title,
                facts: facts.into(),
                url: Some(url),
                text: truncate(&text, hands::WHOLE).0,
            }],
            ..Default::default()
        })
    }

    async fn page(&self, key: Key, mode: ReadMode, s: Selection, url: String) -> Result<Reading> {
        if !self.runs.allowed_site(&url) || super::super::sensitive_page(&url) {
            return Err(Error::Invalid);
        }
        let url = page_url(&url);
        // Pages the run opened are brought into view one after another.
        let _turn = match mode {
            ReadMode::Public | ReadMode::Personal => Some(self.web.turn().await),
            ReadMode::Workspace => None,
        };
        self.web.held.until_answered(s.card).await;
        self.web.held.read(s.card);
        let visible = &self.runs.visible;
        let revision = (mode == ReadMode::Workspace).then_some(s.changed);
        let current = || visible.page(key.scope(), s.card, revision);
        let mut started = Instant::now();
        let mut settled = started;
        let mut asked = None::<Instant>;
        let mut waiting = None;
        let page = loop {
            self.runs.check(key)?;
            if mode == ReadMode::Workspace && current().is_none() {
                visible
                    .wait_for_page(key.scope(), s.card, s.changed, &self.events)
                    .await?;
                started = Instant::now();
            }
            if self.selected.get(&s.card).is_some_and(|p| {
                current().is_none_or(|now| {
                    p.item != now.item || p.epoch != now.epoch || p.anonymous != now.anonymous
                })
            }) {
                return Err(Error::Stale);
            }
            if let Some(page) = current() {
                if mode == ReadMode::Public && !page.anonymous {
                    return Err(Error::Invalid);
                }
                // Opened as the person, or not at all: the same address
                // without their session is another page.
                if mode == ReadMode::Personal && page.anonymous {
                    return Err(Error::Invalid);
                }
                if page_reader::readable(page.item)
                    && page_reader::matches_document(page.item, page.epoch, &url)
                {
                    break page;
                }
            }
            if current().is_some() {
                waiting = None;
            } else if asked.is_none() {
                let _ = self.events.try_send(Update::Show(s.card));
                asked = Some(Instant::now());
            } else if waiting.is_none()
                && !visible.holds(s.card)
                && asked.is_some_and(|t| t.elapsed() > PATIENCE)
            {
                if mode == ReadMode::Public && self.web.opens(&url) {
                    return Err(Error::Missing);
                }
                // Its workspace is closed, or the window has no room for it.
                waiting = Some(NeedsPage::say(s.card, &self.events)?);
            }
            if waiting.is_some() {
                started = Instant::now();
            }
            // It went on to another address, and stays there.
            let elsewhere = current().is_some_and(|page| {
                page_reader::readable(page.item)
                    && !page_reader::matches_document(page.item, page.epoch, &url)
            });
            if !elsewhere {
                settled = Instant::now();
            }
            if started.elapsed() > Duration::from_secs(25)
                || mode != ReadMode::Workspace && settled.elapsed() > Duration::from_secs(4)
            {
                return Err(Error::Unavailable);
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        };
        drop(waiting);
        if asked.is_none() {
            // In view already. The window has to keep it there all the same,
            // and not the page that was read before it.
            let _ = self.events.try_send(Update::Show(s.card));
        }
        let _read = visible.reading(page)?;
        let valid = || {
            current() == Some(page) && page_reader::matches_document(page.item, page.epoch, &url)
        };
        let question = self
            .question
            .as_deref()
            .filter(|_| mode == ReadMode::Workspace);
        if let Some(quote) = &s.quote {
            let (send, recv) = oneshot::channel();
            self.runs
                .engine
                .page_selection(page.item, page.epoch, move |text| {
                    let _ = send.send(text);
                });
            if tokio::time::timeout(PATIENCE, recv)
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .as_ref()
                != Some(quote)
                || !valid()
            {
                return Err(Error::Invalid);
            }
            if question.is_none() {
                return reading(quote.clone());
            }
        }
        if mode == ReadMode::Public {
            match self.runs.refuse_cookies(key, s.card, page).await? {
                pages::Banner::Stays => return Err(Error::Consent),
                pages::Banner::Shut => return Err(Error::Invalid),
                pages::Banner::None | pages::Banner::Refused | pages::Banner::Empty => {}
            }
        }
        // A site opened as the person is read. Acting on it needs a page
        // they gave the run themselves.
        let armed = mode != ReadMode::Personal && self.runs.untouched(page).await;
        let read = self.runs.observe(page).await?;
        let mut passages = Vec::new();
        if question.is_some() {
            let (send, recv) = oneshot::channel();
            self.runs
                .engine
                .page_captions(page.item, page.epoch, move |text| {
                    let _ = send.send(text);
                });
            if let Ok(Ok(Some(text))) = tokio::time::timeout(PATIENCE, recv).await {
                passages.extend(
                    text.lines()
                        .take(2048)
                        .filter(|l| safe(l))
                        .map(|l| w::Passage {
                            heading: false,
                            text: l.into(),
                        }),
                );
            }
        }
        if !valid() {
            return Err(Error::Stale);
        }
        // A page the run opened may have retitled itself while it loaded;
        // what it offers belongs to the card as it is now read, which is the
        // revision the run records for this source.
        let changed = match mode {
            ReadMode::Public | ReadMode::Personal => {
                let View::Card(Some(item)) = self
                    .runs
                    .product
                    .read(key.scope(), Query::Card(s.card))
                    .await?
                else {
                    return Err(Error::Missing);
                };
                if zephium_agentic::WallHeading::classify(&item.title).is_some() {
                    return Err(Error::Invalid);
                }
                item.changed
            }
            ReadMode::Workspace => s.changed,
        };
        let mut text = String::new();
        let mut offers = vec![];
        let mut actions = vec![];
        let origin = url::Url::parse(&url)
            .map_err(|_| Error::Invalid)?
            .origin()
            .ascii_serialization();
        let mut offer = |verb, target, value| {
            if !armed || offers.len() >= 16 {
                return;
            }
            let step = StepRequest {
                verb,
                target,
                read: read.read,
                direction: None,
                value,
            };
            let (preview, effect) = if matches!(verb, Verb::Fill | Verb::Select) {
                let Some(p) = read.passages.iter().find(|p| Some(p.id) == target) else {
                    return;
                };
                let words = if verb == Verb::Fill {
                    "Fill “{}” with value"
                } else {
                    "Choose value in “{}”"
                };
                (words.replace("{}", &p.text), Effect::Local)
            } else {
                let Ok((plan, effect)) = plan(page.anonymous, page.item, page.epoch, &step) else {
                    return;
                };
                (plan.resolved.label, effect)
            };
            if !safe(&preview) || preview.len() > 512 {
                return;
            }
            let token = ResourceId::generate();
            let cost = cost(effect, &read.passages);
            actions.push(Action {
                target: origin.clone(),
                token,
                effect,
                preview: preview.clone(),
                cost: cost.clone(),
            });
            offers.push(Offer {
                key,
                card: s.card,
                changed,
                page,
                url: url.clone(),
                token,
                step,
                passage: target.and_then(|id| read.passages.iter().find(|p| p.id == id).cloned()),
                effect,
                preview,
                cost,
                issued: Instant::now(),
            });
        };
        if self.runs.outside && mode == ReadMode::Public {
            for p in &read.passages {
                if matches!(p.role, PageRole::Field(kind) if kind != page_reader::PageFieldKind::Password)
                    && safe(&p.text)
                {
                    offer(Verb::Fill, Some(p.id), None);
                }
            }
        }
        if question.is_some() {
            for p in &read.passages {
                if !safe(&p.text) {
                    continue;
                }
                match p.role {
                    PageRole::Field(page_reader::PageFieldKind::Password) => continue,
                    PageRole::Field(_) => {
                        offer(Verb::Fill, Some(p.id), None);
                        continue;
                    }
                    PageRole::Select => offer(Verb::Select, Some(p.id), None),
                    _ => {}
                }
                passages.push(w::Passage {
                    heading: matches!(p.role, PageRole::Heading(_)),
                    text: p.text.clone(),
                });
            }
        }
        // A page the person attached gets more room than one the run found.
        let room = if mode == ReadMode::Workspace {
            w::ATTACHED_PAGE
        } else {
            MAX_CONTEXT_ITEM_BYTES
        };
        let keep = chosen(&read.passages, room);
        for (passage, _) in read.passages.iter().zip(keep).filter(|(_, k)| *k) {
            if question.is_none() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&passage.text);
                // What the page leads to is worth naming only where the
                // person may want to go on from it.
                if mode == ReadMode::Personal
                    && passage.region < 2
                    && matches!(passage.role, PageRole::Link { same_site: true })
                    && let Some(href) = passage
                        .href
                        .as_deref()
                        .filter(|h| h.len() < 512 && page_reader::public_target(h))
                {
                    text.push(' ');
                    text.push_str(href);
                }
            }
            let verb = match passage.role {
                PageRole::Button => Verb::Click,
                PageRole::Link { same_site: true }
                    if passage
                        .href
                        .as_deref()
                        .is_some_and(page_reader::public_target) =>
                {
                    Verb::Open
                }
                PageRole::Checkbox { checked: true } => Verb::Uncheck,
                PageRole::Checkbox { checked: false } => Verb::Check,
                _ => continue,
            };
            offer(verb, Some(passage.id), None);
        }
        offer(Verb::Scroll, None, None);
        if let Some(question) = question {
            let mut selected = s
                .quote
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !selected.is_empty() {
                selected.push('\n');
            }
            let body = w::page_passages(&passages, question, room.saturating_sub(selected.len()));
            selected.push_str(&body);
            text = selected;
        }
        let mut result = reading_within(text, room)?;
        result.actions = actions;
        *self.offers.lock().map_err(|_| Error::Unavailable)? = offers;
        Ok(result)
    }
    async fn use_action(
        &self,
        key: Key,
        card: CardId,
        changed: p::Revision,
        action: Action,
        approved: bool,
        cancel: watch::Receiver<bool>,
    ) -> Result<String> {
        let o = consume(&self.offers, key, card, changed, &action)?;
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(Error::Stale);
        }
        self.card(key, card, changed).await?;
        let page = o.page;
        let visible = self.runs.visible.clone();
        let _lease = visible.reading(page)?;
        if o.issued.elapsed() >= Duration::from_secs(120)
            || visible.page(key.scope(), card, Some(changed)) != Some(page)
            || !self.runs.untouched(page).await
        {
            return Err(Error::Stale);
        }
        let fresh = self.runs.observe(page).await?;
        if let Some(id) = o.step.target
            && (o.passage.is_none()
                || fresh.passages.iter().find(|p| p.id == id) != o.passage.as_ref())
        {
            return Err(Error::Stale);
        }
        // The surrounding page can change the consequence of a press.
        // Reclassify it, but never dispatch against the replacement read:
        // the engine must still revalidate the original native node.
        let current = StepRequest {
            read: fresh.read,
            ..o.step.clone()
        };
        let (now, consequence) = plan(page.anonymous, page.item, page.epoch, &current)?;
        let step = &o.step;
        let (plan, effect) = plan(page.anonymous, page.item, page.epoch, step)?;
        if effect != o.effect
            || consequence != effect
            || now.resolved != plan.resolved
            || plan.resolved.label != o.preview
            // They said yes to this much.
            || cost(effect, &fresh.passages) != o.cost
        {
            return Err(Error::Stale);
        }
        self.card(key, card, changed).await?;
        let read = page_reader::planned_read(page.item, step.read).ok_or(Error::Stale)?;
        use crate::settings::rules::Access;
        if !self.runs.allowed_site(&o.url)
            || match self.runs.access(effect) {
                Access::Never => true,
                Access::Ask => !approved,
                Access::Allow => false,
            }
        {
            return Err(Error::Invalid);
        }
        self.runs
            .jobs
            .actions
            .get()
            .ok_or(Error::Stale)?
            .agent(
                crate::door::Offered {
                    key,
                    card,
                    changed: Some(changed),
                    page,
                    url: Some(o.url),
                    issued: o.issued,
                    effect,
                    approved,
                    cancel,
                },
                &read,
                plan.proposal,
            )
            .await?;
        // A click receipt cannot prove a payment, deletion or communication.
        if matches!(
            effect,
            Effect::Pay | Effect::Send | Effect::Publish | Effect::Delete
        ) {
            return Err(Error::Unknown);
        }
        if o.step.verb != Verb::Scroll {
            let after = self.runs.observe(page).await.map_err(|_| Error::Unknown)?;
            let fresh = page_reader::planned_read(page.item, after.read).ok_or(Error::Unknown)?;
            let verified = if step.verb == Verb::Select {
                changed_after(&read, &fresh, &o.step)
                    || after.passages.iter().any(|p| {
                        Some(p.id) == step.target
                            && p.value.as_deref().map(str::to_lowercase)
                                == step.value.as_deref().map(str::to_lowercase)
                    })
            } else if step.verb == Verb::Fill {
                after.passages.iter().any(|p| {
                    Some(p.id) == step.target
                        && p.value.is_some()
                        && p.value == step.value
                        && o.passage
                            .as_ref()
                            .is_some_and(|old| old.text == p.text && old.role == p.role)
                })
            } else {
                changed_after(&read, &fresh, &o.step)
            };
            if !verified {
                return Err(Error::Unknown);
            }
        }
        Ok(o.preview)
    }
    async fn workflow(
        &self,
        key: Key,
        workflow: p::Workflow,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<String> {
        self.runs.check(key)?;
        if *cancel.borrow() {
            return Err(Error::Invalid);
        }
        let runner = workflows::Workflows::new(
            self.runs.partition,
            self.runs.product.clone(),
            self.runs.jobs.clone(),
            self.runs.engine.clone(),
            key.scope(),
            None,
        )
        .map_err(|_| Error::Invalid)?;
        let mut job = runner.run_reviewed(workflow).map_err(|_| Error::Invalid)?;
        let mut stopping = false;
        loop {
            let progress = tokio::select! {
                biased;
                _=cancel.changed(),if !stopping=>{job.stop();stopping=true;continue}
                event=job.events.recv()=>event.ok_or(Error::Unknown)?
            };
            let result = match &progress {
                workflows::Progress::Finished(o) => Some(Ok(board(&o.board))),
                workflows::Progress::Stopped(_) | workflows::Progress::Failed { .. } => {
                    Some(Err(Error::Unknown))
                }
                _ => None,
            };
            if self.events.try_send(Update::Workflow(progress)).is_err() {
                job.stop();
                stopping = true
            }
            if let Some(result) = result {
                return result;
            }
        }
    }
}

/// Which passages fit the evidence: the page's own content and anything
/// with a price or figure first, then what is beside it, then links and
/// controls, and the site's chrome last. They keep their reading order.
fn chosen(passages: &[page_reader::PagePassage], mut left: usize) -> Vec<bool> {
    let rank = |p: &page_reader::PagePassage| {
        let figure = p.text.contains(['$', '€', '£', '¥', '%'])
            || p.text.split_whitespace().count() <= 12 && p.text.contains(char::is_numeric);
        let control = matches!(
            p.role,
            PageRole::Link { .. } | PageRole::Button | PageRole::Checkbox { .. } | PageRole::Select
        );
        match (p.region, control) {
            (0, false) => 0,
            _ if figure && p.region < 2 => 0,
            (1, false) => 1,
            (0 | 1, true) => 2,
            _ => 3,
        }
    };
    let mut keep = vec![false; passages.len()];
    for level in 0..4 {
        for (i, p) in passages.iter().enumerate() {
            if keep[i]
                || rank(p) != level
                || matches!(p.role, PageRole::Field(_))
                || !safe(&p.text)
                || p.text.len() + 1 > left
            {
                continue;
            }
            keep[i] = true;
            left -= p.text.len() + 1;
        }
    }
    keep
}

fn board(b: &p::ResultBoard) -> String {
    let mut text = b.summary.clone();
    for piece in b.pieces.iter().filter(|p| !p.stale && safe(&p.value)) {
        if text.len() + piece.value.len() + 1 > MAX_CONTEXT_ITEM_BYTES {
            break;
        }
        text.push('\n');
        text.push_str(&piece.value)
    }
    text
}

impl Runs {
    pub(super) fn rules(&self) -> Arc<crate::settings::rules::Rules> {
        self.jobs.settings.borrow().value.rules()
    }
    pub(super) fn allowed_site(&self, url: &str) -> bool {
        self.rules().allows(url)
    }
    fn access(&self, effect: Effect) -> crate::settings::rules::Access {
        use crate::settings::rules::Action as A;
        self.rules().action(match effect {
            Effect::Local | Effect::Enter | Effect::Here => A::Local,
            Effect::Pay => A::Pay,
            Effect::Delete => A::Delete,
            Effect::Publish => A::Publish,
            Effect::Send => A::Send,
            Effect::Irreversible => A::Irreversible,
        })
    }
}
impl w::Host for Host {
    fn uses_memory(&self) -> bool {
        self.runs.rules().memory()
    }
    async fn know(&self, key: Key, wants: Vec<w::blocks::Want>) -> Vec<w::blocks::Got> {
        let known = self.runs.search.known.as_ref();
        match known.filter(|_| self.runs.check(key).is_ok()) {
            Some(known) => super::known::ask(known, Some(&self.runs.search), &wants).await,
            None => vec![],
        }
    }
    fn uses_skill(&self, name: &str) -> bool {
        self.runs.rules().skill(name)
    }
    fn at_work(&self, key: Key) -> Vec<(ResourceId, String)> {
        self.runs.jobs.at_work.beside(key)
    }
    fn tell(&self, key: Key, run: ResourceId, words: String) -> Result<()> {
        self.runs.jobs.at_work.tell(key, run, words)
    }
    fn has_hands(&self) -> bool {
        self.runs.hands.is_some()
    }
    async fn look_here(&self, key: Key, look: w::hands::Look) -> Result<Vec<w::hands::Shown>> {
        self.runs.check(key)?;
        let hands = self.runs.hands.clone().ok_or(Error::Unavailable)?;
        let mut look = look;
        let mut shown = vec![];
        let pages = look.read.extract_if(.., |is| {
            use w::hands::Is;
            matches!(is, Is::Front | Is::Card(..) | Is::Page(_))
        });
        for page in pages.collect::<Vec<_>>() {
            let read = self.look_into(key, &hands, page.clone()).await;
            shown.push(read.unwrap_or_else(|_| super::hands::unread(page, true)));
        }
        shown.extend(hands.look(key, look).await?);
        Ok(shown)
    }
    async fn do_here(
        &self,
        key: Key,
        steps: Vec<w::hands::Step>,
    ) -> Result<Vec<w::hands::Receipt>> {
        self.runs.check(key)?;
        let hands = self.runs.hands.clone().ok_or(Error::Unavailable)?;
        hands.act(key, steps).await
    }
    fn enters(&self, site: &str) -> bool {
        matches!(self.runs.partition, Partition::Persistent(_)) && self.runs.rules().enters(site)
    }
    fn allows_page(&self, url: &str) -> bool {
        self.runs.allowed_site(url)
    }
    async fn page_design(&self, key: Key, card: CardId) -> Result<String> {
        self.design_of(key, card).await
    }
    async fn restyle(
        &self,
        key: Key,
        card: CardId,
        name: String,
        css: String,
    ) -> Result<w::hands::Receipt> {
        self.restyle_front(key, card, name, css).await
    }
    async fn mark_quotes(&self, key: Key, card: CardId, quotes: Vec<String>) -> Result<Vec<u8>> {
        self.mark_front(key, card, quotes).await
    }
    fn bind_theirs(&self, action: &mut Action, value: String) -> Result<()> {
        self.bind(action, Some(value), true)
    }
    fn restrict(&self, effect: Effect, decision: p::authority::Decision) -> p::authority::Decision {
        use crate::settings::rules::Access;
        use p::authority::{Decision, Refusal};
        match self.runs.access(effect) {
            Access::Never => Decision::Refused(Refusal::Scope),
            Access::Ask if decision == Decision::Allowed => Decision::NeedsYou(effect),
            _ => decision,
        }
    }
    fn visible_pages(&self, key: Key) -> Option<Vec<CardId>> {
        self.runs.check(key).ok()?;
        let visible = self.runs.visible.0.lock().ok()?;
        (visible.window.scope == Some(key.scope()))
            .then(|| visible.shown.keys().copied().take(8).collect())
    }
    async fn familiar_sites(&self, key: Key) -> Vec<String> {
        use zephium_core::{ports::store::Store, preferences::Preference};
        let allowed = || {
            self.runs.check(key).is_ok()
                && matches!(self.runs.partition, Partition::Persistent(_))
                && self.uses_memory()
                && self
                    .runs
                    .jobs
                    .settings
                    .borrow()
                    .value
                    .enabled(Preference::History)
        };
        if !allowed() {
            return vec![];
        }
        let store = self.runs.store.clone();
        let mut sites = tokio::task::spawn_blocking(move || {
            let visits = store.history_page(key.profile, "", None, None, 128);
            let mut once = HashSet::new();
            let mut frequent = Vec::new();
            for visit in visits {
                let Ok(url) = url::Url::parse(&visit.url) else {
                    continue;
                };
                let Some(host) = url.domain().filter(|_| url.scheme() == "https") else {
                    continue;
                };
                let site = host.trim_start_matches("www.").to_owned();
                if !once.insert(site.clone()) && !frequent.contains(&site) {
                    frequent.push(site);
                    if frequent.len() == 16 {
                        break;
                    }
                }
            }
            frequent
        })
        .await
        .unwrap_or_default();
        if !allowed() {
            return vec![];
        }
        sites.retain(|host| self.runs.allowed_site(&format!("https://{host}/")));
        sites
    }
    fn responding(&self) {
        let _ = self.events.try_send(Update::Responding);
    }
    fn reads_results(&self) -> bool {
        true
    }
    async fn read_result(&self, key: Key, search: Option<CardId>, url: String) -> Result<w::Found> {
        self.runs.check(key)?;
        let address = url::Url::parse(&page_url(&url)).map_err(|_| Error::Invalid)?;
        if !self.runs.allowed_site(address.as_str()) || !pages::public_page(&address) {
            return Err(Error::Invalid);
        }
        let reader = match search {
            Some(search) => self
                .readers
                .lock()
                .map_err(|_| Error::Unavailable)?
                .get(&search)
                .cloned(),
            None => None,
        };
        #[cfg(feature = "pages-check")]
        let began = std::time::Instant::now();
        let found = self.web.words(address, reader, &self.runs).await;
        #[cfg(feature = "pages-check")]
        saved::read(&url, began, false, found.as_ref().ok());
        self.runs.check(key)?;
        found
    }
    fn opens(&self, url: &str) -> bool {
        self.web.opens(&page_url(url))
    }
    async fn open_result(&self, key: Key, url: String) -> Result<w::Found> {
        self.runs.check(key)?;
        let address = url::Url::parse(&page_url(&url)).map_err(|_| Error::Invalid)?;
        #[cfg(feature = "pages-check")]
        let began = std::time::Instant::now();
        let found = self.web.open(key, &address, &self.runs).await;
        #[cfg(feature = "pages-check")]
        saved::read(&url, began, true, found.as_ref().ok());
        self.runs.check(key)?;
        found
    }
    fn present(&self, key: Key, card: CardId) -> impl Future<Output = w::Shown> + Send + 'static {
        let (runs, events) = (self.runs.clone(), self.events.clone());
        let (watched, wanted) = (self.web.watched.clone(), self.web.wanted.clone());
        let held = self.web.held.clone();
        async move {
            runs.show_in_turn(key, card, events, watched, wanted, held)
                .await
        }
    }
    fn watch(&self, key: Key, card: CardId) -> impl Future<Output = w::Shown> + Send + 'static {
        let (runs, events) = (self.runs.clone(), self.events.clone());
        let held = self.web.held.clone();
        async move { runs.watch(key, card, events, held).await }
    }
    async fn read(&self, key: Key, mode: ReadMode, s: Selection) -> Result<Reading> {
        self.offers.lock().map_err(|_| Error::Unavailable)?.clear();
        let mut s = s;
        if mode == ReadMode::Personal {
            // It names itself anew while it loads.
            if let View::Card(Some(now)) = self
                .runs
                .product
                .read(key.scope(), Query::Card(s.card))
                .await?
            {
                s.changed = now.changed;
            }
        }
        let item = self.card(key, s.card, s.changed).await?;
        let get = |q| self.runs.product.read(key.scope(), q);
        match item.kind {
            p::CardKind::Page(page) => {
                let View::Page { url, .. } = get(Query::Page(page)).await? else {
                    return Err(Error::Missing);
                };
                let card = s.card;
                // Nobody has to look on while a task is done: with another
                // workspace in the window, its pages are read as anyone can.
                if mode == ReadMode::Workspace
                    && s.quote.is_none()
                    && self.runs.product.assignment().is_some()
                    && !self.runs.visible.active_scope(key.scope())
                {
                    let found = self.read_result(key, None, url).await?;
                    if found.blocked() {
                        return Err(Error::Invalid);
                    }
                    let words = found.passages.iter().map(|p| p.text.as_str());
                    return reading(words.collect::<Vec<_>>().join("\n"));
                }
                let read = async {
                    match self.page(key, mode, s, url.clone()).await {
                        // No window has room for it, and it needs none.
                        Err(Error::Missing) if mode == ReadMode::Public && self.opens(&url) => {
                            let found = self.open_result(key, url).await?;
                            let words = found.passages.iter().map(|p| p.text.as_str());
                            reading(words.collect::<Vec<_>>().join("\n"))
                        }
                        read => read,
                    }
                };
                // A page the run opened is not waited for once it has died.
                let read = tokio::select! {
                    read = read => read,
                    _ = self.runs.visible.until_stopped(card), if mode != ReadMode::Workspace => {
                        Err(Error::Unavailable)
                    }
                };
                if read.as_ref().map_or(true, |r| r.actions.is_empty()) {
                    self.web.held.let_go();
                }
                read
            }
            p::CardKind::Search(id) => {
                let View::Search { query, results } = get(Query::Search(id)).await? else {
                    return Err(Error::Missing);
                };
                #[cfg(feature = "pages-check")]
                let (asked, began) = (query.clone(), std::time::Instant::now());
                let subject = match results {
                    Some(body) => zephium_search::Subject::restore(&query, &body)
                        .map_err(|_| Error::Invalid)?,
                    None if mode == ReadMode::Public => {
                        let request = agent_search(query, &self.deeper);
                        if request.depth == zephium_search::Depth::Engine
                            && !self.runs.outside
                            && self.runs.product.assignment().is_none()
                        {
                            let visible = &self.runs.visible;
                            visible.until_window(s.card, &self.events).await?;
                            self.runs.check(key)?;
                        }
                        let mut count = 0;
                        let mut update = |subject: &zephium_search::Subject| {
                            let hits = subject.hits().len();
                            if hits > count {
                                count = hits;
                                let _ = self.events.try_send(Update::Found(s.card, hits));
                            }
                        };
                        let (subject, reader) = self
                            .runs
                            .search
                            .agent_results(request, &mut update)
                            .await
                            .map_err(|e| match e {
                                // Another program can only pass on why.
                                zephium_search::Error::Wall(_) if self.runs.outside => {
                                    Error::Consent
                                }
                                _ => Error::Unavailable,
                            })?;
                        if let Some(reader) = reader {
                            self.readers
                                .lock()
                                .map_err(|_| Error::Unavailable)?
                                .insert(s.card, reader);
                        }
                        self.runs.check(key)?;
                        let archive = subject.archive(s.card).map_err(|_| Error::Invalid)?;
                        self.runs
                            .product
                            .submit(key.scope(), s.changed, archive)
                            .await?;
                        if self.runs.outside
                            && let Ok(mut found) = self.found.lock()
                        {
                            *found = Some(subject.clone());
                        }
                        subject
                    }
                    _ => return Err(Error::Missing),
                };
                let mut text = String::new();
                for hit in subject.hits() {
                    let i = &hit.first.item;
                    if zephium_search::is_result_redirect(&i.url)
                        || !safe(&i.title)
                        || !page_reader::public_target(i.url.as_str())
                    {
                        continue;
                    }
                    let mut line = format!("{} {}", i.title, i.url);
                    // The snippet lets the model pick pages worth opening.
                    if let Some(snippet) = i.text.as_deref().filter(|t| safe(t)) {
                        let snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
                        line.push_str(" | ");
                        line.push_str(&truncate(&snippet, 280).0);
                    }
                    line.push('\n');
                    if text.len() + line.len() > MAX_CONTEXT_ITEM_BYTES {
                        break;
                    }
                    text.push_str(&line);
                }
                #[cfg(feature = "pages-check")]
                saved::searched(&asked, began, &text);
                reading(text)
            }
            p::CardKind::Task(id) if mode == ReadMode::Workspace && self.question.is_some() => {
                let View::Task(task) = get(Query::Task(id)).await? else {
                    return Err(Error::Missing);
                };
                reading(format!("{}\n{}", task.title, task.notes))
            }
            p::CardKind::Note(id) if mode == ReadMode::Workspace => {
                let View::Resource(r) = get(Query::Resource(id)).await? else {
                    return Err(Error::Missing);
                };
                let ResourceContent::Note { document } = r.draft.content else {
                    return Err(Error::Invalid);
                };
                reading(document.plain_text())
            }
            p::CardKind::Table(id) if mode == ReadMode::Workspace => {
                let View::Resource(r) = get(Query::Resource(id)).await? else {
                    return Err(Error::Missing);
                };
                let ResourceContent::Object { object } = r.draft.content else {
                    return Err(Error::Invalid);
                };
                reading(object.data.plain_text())
            }
            p::CardKind::File(id) if mode == ReadMode::Workspace => {
                let View::Resource(r) = get(Query::Resource(id)).await? else {
                    return Err(Error::Missing);
                };
                let ResourceContent::Media { asset } = r.draft.content else {
                    return Err(Error::Invalid);
                };
                let (media, profile) = (self.runs.media.clone(), key.profile);
                let bytes = tokio::task::spawn_blocking(move || {
                    media.read(profile, &asset.digest, MOST_FILE)
                });
                let bytes = bytes.await.map_err(|_| Error::Unavailable)?;
                let text = String::from_utf8(bytes.ok_or(Error::Missing)?);
                reading(text.map_err(|_| Error::Invalid)?)
            }
            p::CardKind::WorkflowBoard(id) if mode == ReadMode::Workspace => {
                let View::Workflow(d) = get(Query::Workflow(id)).await? else {
                    return Err(Error::Missing);
                };
                reading(board(&d.last_good.ok_or(Error::Missing)?))
            }
            p::CardKind::Piece(id) if mode == ReadMode::Workspace => {
                let View::Piece(piece) = get(Query::Piece(id)).await? else {
                    return Err(Error::Missing);
                };
                if piece.stale {
                    return Err(Error::Stale);
                }
                reading(piece.value)
            }
            _ => Err(Error::Invalid),
        }
    }
    async fn perform(&self, key: Key, job: Job, cancel: watch::Receiver<bool>) -> Result<String> {
        match job {
            Job::Use {
                card,
                changed,
                action,
                approved,
            } => {
                self.use_action(key, card, changed, action, approved, cancel)
                    .await
            }
            Job::Workflow(workflow) => self.workflow(key, workflow, cancel).await,
        }
    }
}

fn changed_after(
    before: &page_reader::PageRead,
    after: &page_reader::PageRead,
    step: &StepRequest,
) -> bool {
    let (Some(a), Some(b)) = (
        before.observation().frames().first(),
        after.observation().frames().first(),
    ) else {
        return false;
    };
    if a.frame() != b.frame() {
        return false;
    }
    if matches!(step.verb, Verb::Check | Verb::Uncheck) {
        let Some(reference) = step.target.and_then(|id| before.reference(id)) else {
            return false;
        };
        let Ok(old) = before.observation().resolve_node(reference, before.frame()) else {
            return false;
        };
        let mut matched = b
            .nodes()
            .iter()
            .filter(|n| n.role() == old.role() && n.name() == old.name() && n.text() == old.text());
        let Some(new) = matched.next() else {
            return false;
        };
        return matched.next().is_none()
            && new
                .states()
                .contains(zephium_agentic::SemanticState::Checked)
                == (step.verb == Verb::Check);
    }
    a.nodes().len() != b.nodes().len()
        || a.nodes().iter().zip(b.nodes()).any(|(x, y)| {
            x.role() != y.role()
                || x.text() != y.text()
                || x.name() != y.name()
                || x.states() != y.states()
        })
}

fn consume(
    issued: &Mutex<Vec<Offer>>,
    key: Key,
    card: CardId,
    changed: p::Revision,
    action: &Action,
) -> Result<Offer> {
    let offers = std::mem::take(&mut *issued.lock().map_err(|_| Error::Invalid)?);
    offers
        .into_iter()
        .find(|o| {
            o.token == action.token
                && o.key == key
                && o.card == card
                && o.changed == changed
                && o.effect == action.effect
                && o.preview == action.preview
                && url::Url::parse(&o.url)
                    .is_ok_and(|url| url.origin().ascii_serialization() == action.target)
        })
        .ok_or(Error::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_offer_cannot_be_downgraded_or_replayed() {
        let key = Key {
            profile: 1.into(),
            space: 2.into(),
            workspace: 3.into(),
            run: 4.into(),
        };
        let card = CardId::generate();
        let mut action = Action {
            target: "https://example.org".into(),
            token: ResourceId::generate(),
            effect: Effect::Send,
            preview: "Send".into(),
            cost: None,
        };
        let make = || {
            Mutex::new(vec![Offer {
                key,
                card,
                changed: 5,
                page: Page {
                    item: ItemId::generate(),
                    epoch: 2,
                    serial: 3,
                    anonymous: false,
                },
                url: "https://example.org/".into(),
                token: action.token,
                passage: None,
                step: StepRequest {
                    verb: Verb::Click,
                    target: Some(1),
                    read: 1,
                    direction: None,
                    value: None,
                },
                effect: Effect::Send,
                preview: action.preview.clone(),
                cost: None,
                issued: Instant::now(),
            }])
        };
        action.target = "https://elsewhere.test".into();
        assert!(consume(&make(), key, card, 5, &action).is_err());
        action.target = "https://example.org".into();
        let issued = make();
        assert!(consume(&issued, key, card, 5, &action).is_ok());
        assert!(consume(&issued, key, card, 5, &action).is_err());
        let next = make();
        action.effect = Effect::Local;
        assert!(consume(&next, key, card, 5, &action).is_err());
        action.effect = Effect::Send;
        assert!(consume(&next, key, card, 5, &action).is_err());
    }
}
