//! The same hands for a program from outside: it searches, reads and presses
//! as our own runs do, and the person sees its work where they see theirs.
use super::*;
use p::{
    authority,
    connected::Web,
    workspace::{Command, Found, Host as _, Job, ReadMode, Reading},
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
    fn guest(&self, run: ResourceId) -> Result<Guest> {
        let live = self.live.lock().map_err(|_| Error::Unavailable)?;
        live.get(&run).cloned().ok_or(Error::Stale)
    }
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
    ) -> std::result::Result<mpsc::Receiver<Command>, p::Error> {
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
