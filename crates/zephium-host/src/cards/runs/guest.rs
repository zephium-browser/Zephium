//! The same hands for a program from outside: it searches, reads and presses
//! as our own runs do, and the person sees its work where they see theirs.
use super::*;
use p::{
    authority,
    connected::Web,
    workspace::{Commands, Found, Host as _, Job, ReadMode, Reading},
    Card, TaskState,
};
use std::sync::OnceLock;

type SiteAllowed = Box<dyn Fn(&str, &str) + Send + Sync>;

pub(in crate::cards) struct Guests {
    book: Arc<Book>,
    visible: Presentation,
    jobs: Arc<workflows::Jobs>,
    live: Mutex<HashMap<ResourceId, Guest>>,
    pub on_site: OnceLock<SiteAllowed>,
}
#[derive(Clone)]
struct Guest {
    host: Arc<Host>,
    events: mpsc::Sender<Update>,
}

impl Guests {
    pub fn new(book: Arc<Book>, visible: Presentation, jobs: Arc<workflows::Jobs>) -> Arc<Self> {
        Arc::new(Self {
            book,
            visible,
            jobs,
            live: Mutex::default(),
            on_site: OnceLock::new(),
        })
    }
    fn runs(&self, scope: Scope) -> Result<Runs> {
        let mut runs = self.book.template()?;
        runs.scope = scope;
        runs.outside = true;
        runs.current()?;
        Ok(runs)
    }
    /// For what the person hands on themselves. No program from outside has to
    /// be let in for that.
    fn hands(&self, scope: Scope) -> Result<Runs> {
        let mut runs = self.book.template()?;
        runs.scope = scope;
        let gone = *runs.jobs.stopping.borrow();
        if gone || scope.profile != runs.partition.profile() {
            return Err(Error::Stale);
        }
        Ok(runs)
    }
    /// What anyone can read at an address, for an agent that can't go there.
    /// None where a site shows it to the person alone, or shows something else
    /// than the page they mean.
    pub async fn plain(&self, scope: Scope, url: &str, title: &str) -> Option<String> {
        const LITTLE: usize = 200;
        let runs = self.hands(scope).ok()?;
        let url = url::Url::parse(url).ok()?;
        if !pages::public_page(&url) || !runs.allowed_site(url.as_str()) {
            return None;
        }
        let web = pages::Web::by(runs.search.routes.clone(), Default::default());
        if let Some(file) = pages::file_behind(&url)
            && let Ok(text) = web.file(file, &runs).await
        {
            return Some(text).filter(|t| !t.trim().is_empty());
        }
        let found = web.words(url, None, &runs).await.ok()?;
        if !alike(title, &found.title) {
            return None;
        }
        let text = p::connected::written(&found);
        (text.len() >= LITTLE).then_some(text)
    }
    /// What stands on a page that is on the person's screen. Only for their
    /// own press about this page, and only while it is still on `site`.
    pub async fn on_screen(&self, scope: Scope, card: CardId, site: &str) -> Option<String> {
        const PATIENCE: Duration = Duration::from_secs(12);
        let runs = self.hands(scope).ok()?;
        let started = Instant::now();
        loop {
            if let Some(text) = self.reads_now(&runs, scope, card, site).await {
                return Some(text);
            }
            if started.elapsed() > PATIENCE {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    async fn reads_now(
        &self,
        runs: &Runs,
        scope: Scope,
        card: CardId,
        site: &str,
    ) -> Option<String> {
        use zephium_engine::page_reader::{self, PageRole};
        let page = self.visible.page(scope, card, None)?;
        let View::Card(Some(found)) = runs.product.read(scope, Query::Card(card)).await.ok()?
        else {
            return None;
        };
        let p::CardKind::Page(resource) = found.kind else {
            return None;
        };
        let View::Page { url, .. } = runs.product.read(scope, Query::Page(resource)).await.ok()?
        else {
            return None;
        };
        let here = p::sites::site_of(&url).as_deref() == Some(site);
        if !here || page.anonymous || !runs.allowed_site(&url) || self.address(&url).is_none() {
            return None;
        }
        let valid = || page_reader::matches_document(page.item, page.epoch, &url);
        let _reading = self.visible.reading(page).ok()?;
        let read = runs.observe(page).await.ok().filter(|_| valid())?;
        let passages = read.passages.iter().filter(|p| !p.text.trim().is_empty());
        let passages = passages.filter(|p| !matches!(p.role, PageRole::Field(_)));
        let passages = passages.map(|p| w::Passage {
            heading: matches!(p.role, PageRole::Heading(_)),
            text: p.text.clone(),
        });
        let text = p::connected::written_out(passages);
        (!text.trim().is_empty()).then_some(text)
    }
    fn guest(&self, run: ResourceId) -> Result<Guest> {
        let live = self.live.lock().map_err(|_| Error::Unavailable)?;
        live.get(&run).cloned().ok_or(Error::Stale)
    }
}

/// Whether two titles can be those of one page. What a site shows a stranger
/// in place of it is called something else.
fn alike(one: &str, other: &str) -> bool {
    let words = |t: &str| -> std::collections::HashSet<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() > 2)
            .map(str::to_lowercase)
            .collect()
    };
    let (one, other) = (words(one), words(other));
    one.is_empty() || other.is_empty() || !one.is_disjoint(&other)
}

#[async_trait::async_trait]
impl Web for Guests {
    fn front(&self) -> Option<Scope> {
        self.visible.window_scope()
    }
    fn begin(
        &self,
        key: Key,
        client: ResourceId,
        by: &str,
        words: &str,
    ) -> std::result::Result<Commands, p::Error> {
        let runs = self.runs(key.scope()).map_err(|_| p::Error::Unavailable)?;
        let (events, updates) = mpsc::channel(512);
        let host = Arc::new(runs.host(
            None,
            events.clone(),
            HashMap::new(),
            false,
            Default::default(),
        ));
        let (control, asks) = Control::channel();
        let session = Session {
            key,
            control,
            events: updates,
            // Its answers have nothing to adjust while it works.
            adjustments: mpsc::channel(1).0,
        };
        self.book
            .attend(runs, session, client, by.into(), words.into())
            .map_err(|_| p::Error::Capacity)?;
        self.live
            .lock()
            .map_err(|_| p::Error::Unavailable)?
            .insert(key.run, Guest { host, events });
        Ok(asks)
    }
    fn tell(&self, run: ResourceId, event: Event) {
        if let Ok(guest) = self.guest(run) {
            if let Event::Step(w::Activity::Read(card, _) | w::Activity::Used(card, _)) = &event
                && self
                    .visible
                    .page(guest.host.runs.scope, *card, None)
                    .is_some_and(|p| p.anonymous)
            {
                self.visible.outdate(*card);
            }
            guest.host.web.held.hear(&event);
            let _ = guest.events.try_send(Update::Agent(event));
        }
    }
    fn rest(&self, run: ResourceId) {
        if let Ok(guest) = self.guest(run) {
            let _ = guest.events.try_send(Update::Resting(true));
        }
    }
    fn end(&self, run: ResourceId, state: TaskState) {
        // A full queue still ends: its last sender goes away here.
        if let Some(guest) = self.live.lock().ok().and_then(|mut l| l.remove(&run)) {
            let _ = guest.events.try_send(Update::End(Ok(state)));
        }
    }
    fn address(&self, url: &str) -> Option<String> {
        let address = url::Url::parse(url).ok()?;
        let runs = self.book.template().ok()?;
        (pages::public_page(&address)
            && address.username().is_empty()
            && address.password().is_none()
            && runs.allowed_site(address.as_str()))
        .then(|| address.into())
    }
    async fn search(&self, key: Key, card: &Card) -> Result<zephium_search::Subject> {
        let guest = self.guest(key.run)?;
        let selection = Selection {
            card: card.id,
            changed: card.changed,
            quote: None,
        };
        guest.host.read(key, ReadMode::Public, selection).await?;
        let found = guest
            .host
            .found
            .lock()
            .map_err(|_| Error::Unavailable)?
            .take();
        found.ok_or(Error::Unavailable)
    }
    async fn words(&self, key: Key, url: String) -> Result<Found> {
        self.guest(key.run)?.host.read_result(key, None, url).await
    }
    async fn know(&self, key: Key, wants: Vec<w::blocks::Want>) -> Vec<w::blocks::Got> {
        match self.guest(key.run) {
            Ok(guest) => w::Host::know(guest.host.as_ref(), key, wants).await,
            Err(_) => vec![],
        }
    }
    fn show(&self, key: Key, card: CardId) {
        if let Ok(guest) = self.guest(key.run) {
            let show = guest.host.present(key, card);
            let gone = guest.events.clone();
            let mut closing = self.jobs.stopping.subscribe();
            let _ = self.jobs.spawn(async move {
                // It may wait for a page the person is asked about. Neither a
                // stopped run nor a closing profile waits with it.
                tokio::select! {
                    _ = show => {
                        if guest.host.runs.visible.page(key.scope(),card,None).is_some_and(|p|p.anonymous) {
                            guest.host.runs.visible.outdate(card);
                            let _ = guest.events.try_send(Update::Resting(false));
                        }
                    }
                    () = gone.closed() => {}
                    _ = closing.wait_for(|now| *now) => {}
                }
            });
        }
    }
    async fn read(&self, key: Key, card: &Card, mode: ReadMode) -> Result<Reading> {
        let guest = self.guest(key.run)?;
        let mut changed = card.changed;
        if mode != ReadMode::Workspace {
            // A page of its own names itself anew while it loads. The
            // person's page is read as it was allowed, or not at all.
            let now = Query::Card(card.id);
            let View::Card(Some(now)) = guest.host.runs.product.read(key.scope(), now).await?
            else {
                return Err(Error::Missing);
            };
            changed = now.changed;
        }
        let selection = Selection {
            card: card.id,
            changed,
            quote: None,
        };
        guest.host.read(key, mode, selection).await
    }
    fn decide(&self, key: Key, effect: Effect) -> authority::Decision {
        let ask = authority::Ask::Act {
            owner: key.run,
            effect,
            approved: false,
        };
        let decision = super::super::Profile::admit(authority::Caller::Agent(key), &ask);
        match self.guest(key.run) {
            Ok(guest) => guest.host.restrict(effect, decision),
            Err(_) => authority::Decision::Refused(authority::Refusal::Scope),
        }
    }
    fn bind_value(&self, key: Key, action: &mut w::Action, value: Option<String>) -> Result<()> {
        self.guest(key.run)?.host.bind_value(action, value)
    }
    async fn press(
        &self,
        key: Key,
        card: CardId,
        changed: p::Revision,
        action: w::Action,
        approved: bool,
    ) -> Result<()> {
        let guest = self.guest(key.run)?;
        let job = Job::Use {
            card,
            changed,
            action,
            approved,
        };
        // Dropping this call cancels the press.
        let (_open, cancel) = watch::channel(false);
        guest.host.perform(key, job, cancel).await.map(|_| ())
    }
    async fn answer(&self, scope: Scope, card: CardId) -> std::result::Result<String, p::Error> {
        let runs = self.runs(scope).map_err(|_| p::Error::Unavailable)?;
        let document = runs.document(card).await.map_err(|e| match e {
            Error::Missing => p::Error::Missing,
            _ => p::Error::Unavailable,
        })?;
        Ok(document
            .paragraphs()
            .map(|p| p.trim().to_owned())
            .filter(|p| browser::safe(p))
            .collect::<Vec<_>>()
            .join("\n"))
    }
    async fn question(&self, key: Key, words: String) -> Result<String> {
        let guest = self.guest(key.run)?;
        let runs = &guest.host.runs;
        runs.check(key)?;
        runs.allowed().map_err(|_| Error::Unavailable)?;
        let disabled = runs.jobs.until_disabled(true);
        tokio::select! {
            biased;
            _ = disabled => Err(Error::Unavailable),
            result = async {
                let model = runs.model().await.map_err(|_| Error::Unavailable)?;
                runs.check(key)?;
                model.guest_answer(words).await
            } => result,
        }
    }
    fn site_allowed(&self, client: &str, site: &str) {
        if let Some(keep) = self.on_site.get() {
            keep(client, site);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stranger_is_not_shown_the_page_they_mean() {
        assert!(alike(
            "Don't! becomes don-t · Issue #80",
            "Contractions become don-t · Issue #80 · slugify"
        ));
        assert!(alike("", "Anything"));
        assert!(!alike("Inbox (3)", "Private email that protects you"));
    }

    #[test]
    fn a_file_of_code_is_read_where_it_lies() {
        let behind = |url: &str| {
            let url = url::Url::parse(url).unwrap();
            pages::file_behind(&url).map(String::from)
        };
        assert_eq!(
            behind("https://github.com/a/b/blob/main/src/index.js?plain=1#L3").as_deref(),
            Some("https://raw.githubusercontent.com/a/b/main/src/index.js")
        );
        assert_eq!(
            behind("https://gitlab.com/a/b/c/-/blob/main/x.py").as_deref(),
            Some("https://gitlab.com/a/b/c/-/raw/main/x.py")
        );
        assert!(behind("https://github.com/a/b/issues/80").is_none());
        assert!(behind("https://example.org/a/b/blob/main/x").is_none());
    }
}
