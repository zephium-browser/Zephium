mod executor;
mod model;
use super::*;
use std::time::Duration;
use zephium_app::system::automations::{self, Job, WatchReader};
use zephium_core::automations::bounded;
use zephium_core::automations::{
    port::{Operation, Response},
    *,
};
use zephium_map::{
    doc::{watch_text, DocLimits},
    session::Expect,
};
use zephium_map_driver::{media::RobotsBook, FetchRequest, Fetcher, PublicIo};

struct Reader(Weak<Services>);
impl WatchReader for Reader {
    fn read<'a>(&'a self, raw: &'a str, selector: Option<&'a str>) -> Job<'a, String> {
        Box::pin(async move {
            let reader = self
                .0
                .upgrade()
                .ok_or(AutomationRefusal::Unavailable)?
                .reader
                .clone();
            let url = public_url(raw)?;
            let io = PublicIo::for_origin(&reader, &url);
            read_page(&io, url, selector).await
        })
    }
}

fn public_url(raw: &str) -> Result<url::Url, AutomationRefusal> {
    let url = url::Url::parse(raw).map_err(|_| AutomationRefusal::Invalid)?;
    zephium_public_fetch::guard::public_target(&url)
        .then_some(url)
        .ok_or(AutomationRefusal::ReadRefused)
}

async fn read_page(
    io: &dyn Fetcher,
    url: url::Url,
    selector: Option<&str>,
) -> Result<String, AutomationRefusal> {
    let robots = RobotsBook::default();
    if !robots.allows(io, &url).await {
        return Err(AutomationRefusal::RobotsDenied);
    }
    let result = io
        .fetch(FetchRequest {
            url,
            expect: Expect::Html,
            max_bytes: DocLimits::GLANCE.input_bytes,
            timeout: Duration::from_secs(15),
        })
        .await
        .map_err(|_| AutomationRefusal::ReadRefused)?;
    if result.truncated || result.bytes.len() > DocLimits::GLANCE.input_bytes as usize {
        return Err(AutomationRefusal::Capacity);
    }
    if !result.media(Expect::Html) {
        return Err(AutomationRefusal::ReadRefused);
    }
    if !robots.allows(io, &result.final_url).await {
        return Err(AutomationRefusal::RobotsDenied);
    }
    let selector = selector.map(str::to_owned);
    tokio::task::spawn_blocking(move || {
        watch_text(
            &result.bytes,
            result.charset.as_deref(),
            selector.as_deref(),
        )
    })
    .await
    .map_err(|_| AutomationRefusal::Unavailable)?
}

use std::sync::Weak;
use zephium_app::system::github_sync::Environment;

struct Monitor {
    signals: watch::Sender<Environment>,
    task: tokio::task::JoinHandle<()>,
}
impl Monitor {
    fn start(app: &Arc<Services>, profile: ProfileId, env: Environment) -> Self {
        let (signals, changes) = watch::channel(env);
        let store: SharedStore = app.store.clone();
        let events = app.events.clone();
        let reader = Reader(Arc::downgrade(app));
        let executor = executor::Executor {
            reader: Reader(Arc::downgrade(app)),
            profile,
        };
        let task = tokio::spawn(async move {
            automations::run(
                store,
                profile,
                changes,
                reader,
                executor,
                |inbox, notice| {
                    use SystemTopicV1::*;
                    if let Some(a) = notice {
                        events.send(Event::MonitorNotice(profile, a.draft.name.clone()));
                    }
                    let topics = if inbox {
                        vec![Automations, Inbox]
                    } else {
                        vec![Automations]
                    };
                    events.send(Event::System(profile, topics));
                },
            )
            .await;
        });
        Self { signals, task }
    }

    async fn stop(self) -> bool {
        drop(self.signals);
        self.task.abort();
        match self.task.await {
            Ok(()) => true,
            Err(e) => e.is_cancelled(),
        }
    }
}

#[derive(Default)]
pub(super) struct Monitors(Mutex<HashMap<ProfileId, Monitor>>);

impl Monitors {
    pub(super) fn follow(&self, app: &Arc<Services>, profiles: &[WorkerProfile]) {
        let Ok(mut monitors) = self.0.lock() else {
            return;
        };
        if app.closing.load(Ordering::Acquire) {
            return;
        }
        for (&profile, monitor) in monitors.iter() {
            if !profiles.iter().any(|p| p.profile == profile) {
                // Keep the handle for the retirement barrier before data erasure.
                monitor.task.abort();
            }
        }
        let env = Environment {
            focused: false,
            low_power: false,
            network_generation: 0,
        };
        for profile in profiles {
            monitors
                .entry(profile.profile)
                .or_insert_with(|| Monitor::start(app, profile.profile, env));
        }
    }
    pub async fn retire(&self, profile: ProfileId) -> bool {
        let monitor = match self.0.lock() {
            Ok(mut monitors) => monitors.remove(&profile),
            Err(_) => return false,
        };
        match monitor {
            Some(worker) => worker.stop().await,
            None => true,
        }
    }
    pub async fn shutdown(&self) -> bool {
        let monitors = match self.0.lock() {
            Ok(mut monitors) => std::mem::take(&mut *monitors),
            Err(_) => return false,
        };
        let mut clean = true;
        for monitor in monitors.into_values() {
            clean &= monitor.stop().await;
        }
        clean
    }
}

fn enabled(app: &Weak<Services>) -> Result<(), AutomationRefusal> {
    if app
        .upgrade()
        .is_some_and(|s| !s.closing.load(Ordering::Acquire) && s.keymap.ai_enabled())
    {
        Ok(())
    } else {
        Err(AutomationRefusal::ExecutorUnavailable)
    }
}

pub async fn automation_draft(
    caller: &Client,
    text: String,
    area: SpaceId,
) -> Result<AutomationDraft, AutomationRefusal> {
    if !caller.current() {
        return Err(AutomationRefusal::Unavailable);
    }
    let scope = caller_scope(caller, &caller.owner.profile_id)?;
    checked_request(&text, bounded(&text, 4096))?;
    if !scope.spaces.iter().any(|s| s.id == area.to_string()) {
        return Err(AutomationRefusal::NotFound);
    }

    {
        enabled(&Arc::downgrade(&caller.services))?;
        let _permit = permit()?;
        let db: SharedStore = caller.services.store.clone();
        let desk = match automations::operation(&db, scope.profile, Operation::DraftDesk { area })
            .await?
        {
            Response::Desk(desk) => desk,
            Response::User(AutomationReply::Error { error }) => return Err(error),
            _ => return Err(AutomationRefusal::Unavailable),
        };
        let draft = tokio::time::timeout(
            Duration::from_secs(30),
            model::draft(scope.profile, text, desk),
        )
        .await
        .map_err(|_| AutomationRefusal::TimeLimit)??;
        let current = current_scope(caller, scope.profile)?;
        if !current.spaces.iter().any(|s| s.id == area.to_string()) {
            return Err(AutomationRefusal::NotFound);
        }
        Ok(draft)
    }
}

pub async fn automation_call(
    caller: &Client,
    expected_profile: String,
    area: SpaceId,
    call: AutomationCall,
) -> AutomationReply {
    let result = async {
        let scope = caller_scope(caller, &expected_profile)?;
        checked_request(&call, call.valid())?;
        if let AutomationCall::Create { draft } | AutomationCall::Update { draft, .. } = &call
            && let AutomationTrigger::V1(TriggerV1::PageChange { url, .. }) = &draft.trigger
        {
            public_url(url)?;
        }
        if !scope.spaces.iter().any(|s| s.id == area.to_string()) {
            return Err(AutomationRefusal::NotFound);
        }
        let _permit = permit()?;
        let store: SharedStore = caller.services.store.clone();
        let op = Operation::User { area, call };
        let Response::User(mut reply) = automations::operation(&store, scope.profile, op).await?
        else {
            return Err(AutomationRefusal::Unavailable);
        };
        automations::with_next_runs(&store, scope.profile, &mut reply).await;
        if matches!(
            reply,
            AutomationReply::Saved { .. } | AutomationReply::Deleted | AutomationReply::Run { .. }
        ) {
            if let Ok(monitors) = caller.services.workers.monitors.0.lock()
                && let Some(monitor) = monitors.get(&scope.profile)
            {
                monitor.signals.send_modify(|_| {});
            }
            invalidate(
                caller,
                scope.profile,
                &[SystemTopicV1::Automations, SystemTopicV1::Inbox],
            );
        }
        current_scope(caller, scope.profile)?;
        if !within_budget(&reply) {
            return Err(AutomationRefusal::Capacity);
        }
        Ok(reply)
    }
    .await;
    result.unwrap_or_else(|error| AutomationReply::Error { error })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zephium_map::session::{Failure, FetchResult};
    use zephium_map_driver::Reading;
    struct Pages {
        html_reads: AtomicUsize,
        rules: &'static str,
        truncated: bool,
        fail: bool,
    }
    impl Fetcher for Pages {
        fn fetch(&self, req: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
            let policy = req.url.path() == "/robots.txt";
            if !policy {
                self.html_reads.fetch_add(1, Ordering::Relaxed);
                assert_eq!(req.max_bytes, DocLimits::GLANCE.input_bytes);
            }
            let result = if self.fail && !policy {
                Err(Failure::Unavailable)
            } else {
                Ok(FetchResult {
                    final_url: req.url,
                    content_type: if policy { "text/plain" } else { "text/html" }.into(),
                    charset: None,
                    bytes: if policy {
                        self.rules.as_bytes()
                    } else {
                        b"<main>Release notes</main>"
                    }
                    .to_vec(),
                    truncated: !policy && self.truncated,
                })
            };
            Box::pin(async move { result })
        }
    }
    #[tokio::test]
    async fn robots_refusal_stops_before_html_and_reader_limits_survive() {
        let url = public_url("https://example.com/releases").unwrap();
        let mut pages = Pages {
            html_reads: AtomicUsize::new(0),
            rules: "User-agent: *\nDisallow: /releases",
            truncated: false,
            fail: false,
        };
        assert_eq!(
            read_page(&pages, url.clone(), None).await,
            Err(AutomationRefusal::RobotsDenied)
        );
        assert_eq!(pages.html_reads.load(Ordering::Relaxed), 0);
        pages.rules = "User-agent: *\nAllow: /";
        assert_eq!(
            read_page(&pages, url.clone(), Some("main")).await.unwrap(),
            "Release notes"
        );
        pages.truncated = true;
        assert_eq!(
            read_page(&pages, url.clone(), None).await,
            Err(AutomationRefusal::Capacity)
        );
        pages.fail = true;
        assert_eq!(
            read_page(&pages, url, None).await,
            Err(AutomationRefusal::ReadRefused)
        );
        for raw in [
            "https://127.0.0.1",
            "https://localhost",
            "http://example.com",
            "https://user@example.com",
            "https://example.com:8443",
        ] {
            assert_eq!(public_url(raw), Err(AutomationRefusal::ReadRefused));
        }
        assert_eq!(public_url("invalid"), Err(AutomationRefusal::Invalid));
    }
}
