use crate::{
    capture::{Kind, Target},
    *,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{oneshot, Semaphore, SemaphorePermit},
    time::{sleep, timeout},
};
use zephium_core::ports::engine::Partition;
use zephium_engine::{
    page_reader::{planned_read, PageRole},
    workflow::{Document, Picture, Progress, Reply, Request, Visit},
    WebviewEngine,
};

async fn receive<T>(rx: oneshot::Receiver<T>) -> Result<T, Error> {
    timeout(Duration::from_secs(20), rx)
        .await
        .map_err(|_| Reason::Timeout)?
        .map_err(|_| Error::Refused(Reason::DocumentUnavailable))
}

#[derive(Clone)]
pub struct Browser {
    pub(crate) engine: Arc<WebviewEngine>,
    partition: Partition,
    actions: Option<Arc<dyn Actions>>,
}
/// The profile pins one shown document before a question and owns dispatch.
pub trait Actions: Send + Sync {
    fn pin(&self, scope: Scope, workflow: ResourceId, at: &PagePlace) -> Option<Shown>;
    fn press(
        &self,
        shown: Shown,
        read: u64,
        passage: u16,
        cancel: tokio::sync::watch::Receiver<bool>,
        done: oneshot::Sender<Result<(), Error>>,
    );
}
pub struct Shown {
    pub workflow: ResourceId,
    pub item: ItemId,
    pub epoch: u64,
    pub valid: Box<dyn Fn() -> bool + Send + Sync>,
}
static VISITS: Semaphore = Semaphore::const_new(4);
pub(crate) struct Page {
    _visit: Visit,
    _slot: SemaphorePermit<'static>,
    pub doc: Document,
}
/// A public page open for one read, signed out and out of sight. It is gone
/// with this.
pub struct Opened {
    browser: Browser,
    visit: Visit,
    _slot: SemaphorePermit<'static>,
}
impl Opened {
    /// The page as it stands now, if it has anything to read, and whether all
    /// of it came. A check for robots, a door to sign in at and a refusal are
    /// errors: none of them is waited out.
    pub async fn stands(&self) -> Result<Option<(Document, bool)>, Error> {
        use Reason::*;
        let (tx, rx) = oneshot::channel();
        self.visit.document(move |d| {
            let _ = tx.send(d);
        });
        let Some(doc) = receive(rx).await? else {
            return Ok(None);
        };
        if !zephium_engine::page_reader::readable(doc.tab) {
            return Ok(None);
        }
        match self.browser.request(&doc, Request::Ready).await {
            Ok(Reply::Ready) => Ok(Some((doc, true))),
            Err(e @ Error::Refused(SignIn | Challenge | HttpError | PageError)) => Err(e),
            // Still on its way, or too much on it to look through.
            Err(Error::Refused(NotReady | TimeLimit)) => Ok(Some((doc, false))),
            _ => Ok(None),
        }
    }
}

impl Browser {
    /// Opens a public page to be read.
    pub async fn open(
        engine: Arc<WebviewEngine>,
        partition: Partition,
        url: &str,
    ) -> Result<Opened, Error> {
        let url = address(url)?;
        let slot = VISITS.acquire().await.map_err(|_| Error::Unavailable)?;
        let (tx, rx) = oneshot::channel();
        engine.workflow_visit(partition, url, move |v| {
            let _ = tx.send(v);
        });
        let visit = receive(rx).await?.ok_or(Reason::VisitRefused)?;
        Ok(Opened {
            browser: Self {
                engine,
                partition,
                actions: None,
            },
            visit,
            _slot: slot,
        })
    }

    pub fn new(engine: Arc<WebviewEngine>, partition: Partition) -> Result<Self, Error> {
        if !zephium_engine::workflow::workflow_allowed(partition, None) {
            return Err(Reason::PrivateWindow.into());
        }
        Ok(Self {
            engine,
            partition,
            actions: None,
        })
    }
    pub fn with_actions(mut self, actions: Arc<dyn Actions>) -> Self {
        self.actions = Some(actions);
        self
    }
    pub(crate) fn pin(&self, scope: Scope, id: ResourceId, step: &Step) -> Option<Shown> {
        let Step::Action { at, .. } = step else {
            return None;
        };
        self.actions.as_ref()?.pin(scope, id, at)
    }
    pub fn profile(&self) -> ProfileId {
        self.partition.profile()
    }

    pub async fn chosen(&self, tab: ItemId) -> Result<Document, Error> {
        let (tx, rx) = oneshot::channel();
        self.engine.chosen_document(self.profile(), tab, move |d| {
            let _ = tx.send(d);
        });
        let d = receive(rx).await?.ok_or(Reason::DocumentUnavailable)?;
        address(&d.url)?;
        Ok(d)
    }

    pub(crate) async fn visit(&self, url: &str) -> Result<Page, Error> {
        let url = address(url)?;
        let slot = VISITS.acquire().await.map_err(|_| Error::Unavailable)?;
        let (tx, rx) = oneshot::channel();
        self.engine
            .workflow_visit(self.partition, url.clone(), move |v| {
                let _ = tx.send(v);
            });
        let visit = receive(rx).await?.ok_or(Reason::VisitRefused)?;
        let mut failure = Error::Refused(Reason::DocumentUnavailable);
        for _ in 0..100 {
            let (tx, rx) = oneshot::channel();
            visit.document(move |d| {
                let _ = tx.send(d);
            });
            if let Some(doc) = receive(rx).await?
                && zephium_engine::page_reader::readable(doc.tab)
            {
                match self.request(&doc, Request::Ready).await {
                    Ok(Reply::Ready) if address(&doc.url)? == url => {
                        return Ok(Page {
                            _visit: visit,
                            _slot: slot,
                            doc,
                        })
                    }
                    Ok(_) => failure = Reason::DocumentChanged.into(),
                    Err(
                        e @ Error::Refused(
                            Reason::SignIn
                            | Reason::Challenge
                            | Reason::HttpError
                            | Reason::PageError,
                        ),
                    ) => {
                        return Err(e);
                    }
                    Err(e) => failure = e,
                }
            }
            sleep(Duration::from_millis(150)).await;
        }
        Err(failure)
    }

    pub(crate) async fn request(&self, d: &Document, request: Request) -> Result<Reply, Error> {
        if d.profile != self.profile() {
            return Err(Reason::ProfileMismatch.into());
        }
        let (tx, rx) = oneshot::channel();
        self.engine.workflow_request(d.clone(), request, move |r| {
            let _ = tx.send(r);
        });
        match receive(rx).await? {
            Some(Reply::Stale { why }) => Err(why.into()),
            Some(reply) => Ok(reply),
            None => Err(Reason::DocumentUnavailable.into()),
        }
    }

    pub(crate) async fn grab(
        &self,
        d: &Document,
        reply: Reply,
        expected: Option<&PagePlace>,
    ) -> Result<Grab, Error> {
        let Reply::Found { region } = reply else {
            return Err(Reason::InvalidReply.into());
        };
        struct Restore<'a>(&'a Browser, &'a Document, u32);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.engine.workflow_request(
                    self.1.clone(),
                    Request::Restore { token: self.2 },
                    |_| {},
                );
            }
        }
        let _restore = Restore(self, d, region.token);
        let mut picture = Picture::default();
        let mut current = region.clone();
        let png = loop {
            let (tx, rx) = oneshot::channel();
            self.engine
                .workflow_picture(d.clone(), *current, move |tile| {
                    let _ = tx.send(tile);
                });
            let tile = receive(rx).await??;
            let first = region.clone();
            let progress = tokio::task::spawn_blocking(move || picture.append(&first, tile))
                .await
                .map_err(|_| Reason::CaptureFailed)??;
            match progress {
                Progress::Done(bytes) => break bytes,
                Progress::More(partial, request) => {
                    picture = partial;
                    let Reply::Found { region: next } = self.request(d, request).await? else {
                        return Err(Reason::InvalidReply.into());
                    };
                    current = next;
                }
            }
        };
        Grab::new(d.profile, &d.url, *region, png, expected)
    }

    async fn locate(&self, page: &Page, at: &PagePlace) -> Result<Reply, Error> {
        if at.url != address(&page.doc.url)? || !at.valid() {
            return Err(Reason::InvalidTarget.into());
        }
        let request = if let Some(id) = at.selector.strip_prefix('#') {
            if !bounded(id, 120) || !bounded(&at.quote, 120) {
                return Err(Reason::InvalidTarget.into());
            }
            Request::Named {
                id: id.into(),
                quote: at.quote.clone(),
            }
        } else {
            let target = Target::read(at)?;
            if target.kind == Kind::Button {
                return Err(Reason::InvalidTarget.into());
            }
            Request::Find {
                anchor: target.anchor,
            }
        };
        let reply = self.request(&page.doc, request).await?;
        if let Some(id) = at.selector.strip_prefix('#') {
            let Reply::Found { region } = &reply else {
                return Err(Reason::InvalidReply.into());
            };
            let actual = &region.anchor;
            if actual.id != id
                || !actual.frames.is_empty()
                || (actual.label != at.quote && actual.heading != at.quote)
            {
                return Err(Reason::InvalidTarget.into());
            }
        }
        Ok(reply)
    }

    pub(crate) async fn reread(&self, page: &Page, at: &PagePlace) -> Result<Grab, Error> {
        let reply = self.locate(page, at).await?;
        let expected = (!at.selector.starts_with('#')).then_some(at);
        let mut grab = self.grab(&page.doc, reply, expected).await?;
        grab.at = at.clone();
        Ok(grab)
    }

    /// The visit ends with this read. No actions, picture or retained page.
    pub async fn watch_passages(
        engine: Arc<WebviewEngine>,
        partition: Partition,
        url: &str,
    ) -> Result<Vec<String>, Error> {
        let browser = Self {
            engine,
            partition,
            actions: None,
        };
        let page = browser.visit(url).await?;
        let d = &page.doc;
        let (tx, rx) = oneshot::channel();
        browser.engine.page_read(d.tab, d.epoch, move |read| {
            let _ = tx.send(read);
        });
        let read = receive(rx)
            .await?
            .map_err(|_| Reason::DocumentUnavailable)?;
        if read.epoch != d.epoch {
            return Err(Reason::DocumentChanged.into());
        }
        let mut left = 32768usize;
        Ok(read
            .passages
            .into_iter()
            .filter(|p| {
                p.region == 0
                    && p.verbatim
                    && matches!(
                        p.role,
                        PageRole::Heading(_) | PageRole::Text | PageRole::ListItem | PageRole::Cell
                    )
            })
            .map(|p| p.text)
            .filter(|s| !s.trim().is_empty() && s.len() <= 1024)
            .take(128)
            .take_while(|s| {
                left = left.saturating_sub(s.len());
                left > 0
            })
            .collect())
    }

    pub async fn read_place(
        engine: Arc<WebviewEngine>,
        partition: Partition,
        watch: &Watch,
    ) -> Result<(Observation, String), Error> {
        let browser = Self {
            engine,
            partition,
            actions: None,
        };
        let page = browser.visit(&watch.at.url).await?;
        let Reply::Found { region } = browser.locate(&page, &watch.at).await? else {
            return Err(Reason::InvalidReply.into());
        };
        let value = Value::parse(&region.anchor.tag, &region.text, &region.rows)
            .ok_or(Reason::ValueChanged)?;
        if !watch.at.selector.starts_with('#') {
            value.validate_place(&page.doc.url, &watch.at, &region.anchor)?;
        }
        let display = if region.rows.is_empty() {
            region.text
        } else {
            serde_json::to_string(&region.rows).map_err(|_| Reason::TooLarge)?
        };
        let observed = value
            .observation(&watch.condition, &display)
            .ok_or(Reason::ValueChanged)?;
        Ok((observed, display))
    }

    /// The caller has approved this exact step. Only a unique button in a fresh
    /// semantic read is actionable. A timeout is terminal, never a retry.
    pub(crate) async fn press(
        &self,
        shown: Shown,
        at: &PagePlace,
        cancel: &tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Error> {
        if !(shown.valid)() {
            return Err(Reason::DocumentChanged.into());
        }
        let d = &self.chosen(shown.item).await?;
        if d.epoch != shown.epoch {
            return Err(Reason::DocumentChanged.into());
        }
        let target = Target::read(at)?;
        if at.url != address(&d.url)? || target.kind != Kind::Button {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        let (tx, rx) = oneshot::channel();
        self.engine.page_read(d.tab, d.epoch, move |read| {
            let _ = tx.send(read);
        });
        let read = receive(rx)
            .await?
            .map_err(|_| Reason::DocumentUnavailable)?;
        let plan = planned_read(d.tab, read.read).ok_or(Error::Refused(Reason::ButtonChanged))?;
        if read.epoch != d.epoch || plan.epoch() != d.epoch {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        let mut matches = read
            .passages
            .iter()
            .filter(|p| p.role == PageRole::Button && p.text == at.quote)
            .map(|p| {
                p.verbatim
                    .then(|| plan.reference(p.id).map(|target| (p.id, target)))
                    .flatten()
            });
        let (passage, reference) = matches
            .next()
            .flatten()
            .ok_or(Error::Refused(Reason::ButtonChanged))?;
        if matches.any(|other| other.map(|(_, r)| r) != Some(reference)) {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        let Reply::Found { region } = self
            .request(
                d,
                Request::Button {
                    anchor: target.anchor.clone(),
                    label: at.quote.clone(),
                },
            )
            .await?
        else {
            return Err(Error::Refused(Reason::ButtonChanged));
        };
        self.engine.workflow_request(
            d.clone(),
            Request::Restore {
                token: region.token,
            },
            |_| {},
        );
        if region.anchor != target.anchor || region.text != at.quote {
            return Err(Error::Refused(Reason::InvalidTarget));
        }
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(Reason::Cancelled.into());
        }
        let (tx, rx) = oneshot::channel();
        self.engine.page_input(d.tab, d.epoch, move |input| {
            let _ = tx.send(input);
        });
        if receive(rx).await? != Some(false) {
            return Err(Reason::DocumentChanged.into());
        }
        let (tx, rx) = oneshot::channel();
        self.actions.as_ref().ok_or(Reason::Invisible)?.press(
            shown,
            read.read,
            passage,
            cancel.clone(),
            tx,
        );
        receive(rx).await.map_err(|_| Error::IncompleteReceipt)?
    }
}
