//! A scripted turn owns the reads until it answers or the run stops.
use super::*;
use zephium_engine::workflow;
use zephium_public_fetch::PublicReader;

#[derive(Clone, Copy, PartialEq)]
pub enum Case {
    Two,
    Stop,
    Failed,
    Quit,
}

struct Reads {
    runs: Runs,
    key: watch::Receiver<Option<Key>>,
    case: Case,
    answered: std::sync::atomic::AtomicBool,
}

impl Reads {
    async fn read(&self) -> Result<&'static str> {
        let mut keys = self.key.clone();
        let key = keys
            .wait_for(Option::is_some)
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Missing)?;
        let runs = &self.runs;
        let reader = PublicReader::new(Default::default(), runs.search.routes.clone());
        let real = real::Real {
            engine: &runs.engine,
            partition: runs.search.partition(),
            native: runs.jobs.actions.get().ok_or(Error::Unavailable)?,
            reader: &reader,
            sites: &runs.jobs.sites,
            refuses_cookies: runs.rules().refuses_cookies(),
        };
        let port = page_reader::CAMERA_REPLAY.get().ok_or(Error::Invalid)?;
        for (path, word) in [("a7c-ii", "sandstone"), ("a7-iii", "limestone")] {
            runs.check(key)?;
            let url = url::Url::parse(&format!("http://127.0.0.1:{port}/{path}"))
                .map_err(|_| Error::Invalid)?;
            let admits = |to: &str| page_reader::camera_page(to) && runs.allowed_site(to);
            let read = real.read(key, &url, &admits).await;
            runs.check(key)?;
            match self.case {
                Case::Two
                    if read.as_ref().is_ok_and(|found| {
                        found.passages.iter().any(|p| p.text.contains(word))
                    }) => {}
                Case::Failed if matches!(read, Err(Error::Unavailable | Error::Invalid)) => {
                    return Ok("The page did not load.");
                }
                _ => return Err(Error::Invalid),
            }
        }
        Ok("The walks cross sandstone and limestone.")
    }
}

impl WorkModelClient for Reads {
    fn call<'a>(
        &'a self,
        _: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let words = self.read().await.map_err(|_| WorkModelError::Protocol)?;
            self.answered.store(true, Ordering::Release);
            events(WorkModelEvent::Text(words.into()));
            Ok(WorkModelOutcome {
                stop: WorkModelStop::EndTurn,
                usage: WorkModelUsage::default(),
                assistant: vec![WorkModelPart::Text(words.into())],
            })
        })
    }
}

pub struct Run {
    session: Session,
    reads: Arc<Reads>,
    before: usize,
}

impl Run {
    pub async fn start(runs: Runs, port: u16, case: Case) -> Result<Self> {
        if !matches!(runs.partition, Partition::Ephemeral(_))
            || runs.partition == runs.search.partition()
            || port == 0
            || *page_reader::CAMERA_REPLAY.get_or_init(|| port) != port
            || !workflow::check_reads(runs.search.partition())
        {
            return Err(Error::Invalid);
        }
        let before = workflow::closed_reads();
        let (send, key) = watch::channel(None);
        let reads = Arc::new(Reads {
            runs: runs.clone(),
            key,
            case,
            answered: Default::default(),
        });
        let request = Request {
            words: "Which rocks do the walks cross?".into(),
            typed: false,
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: false,
            after: None,
        };
        let session = runs
            .launch(Ok((request, 0)), model(reads.clone()), HashMap::new())
            .await?;
        send.send(Some(session.key))
            .map_err(|_| Error::Unavailable)?;
        Ok(Self {
            session,
            reads,
            before,
        })
    }

    pub fn stop(&self) -> Result<()> {
        self.session.control.stop()
    }

    pub async fn draining(mut self) {
        while let Some(update) = self.session.events.recv().await {
            if matches!(update, Update::End(_)) {
                break;
            }
        }
    }

    pub fn ended(&mut self) -> Result<bool> {
        use tokio::sync::mpsc::error::TryRecvError;
        loop {
            match self.session.events.try_recv() {
                Ok(Update::End(status)) => {
                    let stopped = self.reads.case == Case::Stop;
                    let expected = if stopped {
                        p::TaskState::Cancelled
                    } else {
                        p::TaskState::Done
                    };
                    if status? != expected || self.reads.answered.load(Ordering::Acquire) == stopped
                    {
                        return Err(Error::Invalid);
                    }
                    return Ok(true);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => return Err(Error::Unavailable),
            }
        }
    }

    pub fn closed(&self) -> bool {
        workflow::closed_reads() == self.before + if self.reads.case == Case::Two { 2 } else { 1 }
    }
}
