#[cfg(feature = "work-product")]
mod executor;
#[cfg(feature = "work-product")]
mod model;
use super::*;
use std::time::Duration;
use zephium_app::system::automations::{self, Job, WatchReader};
use zephium_core::automations::{
    port::{Operation, Response},
    *,
};
use zephium_map::{
    doc::{watch_text, DocLimits},
    session::Expect,
};
use zephium_map_driver::{media::RobotsBook, FetchRequest, Fetcher, PublicIo};

struct Reader(AppHandle);
impl WatchReader for Reader {
    fn read<'a>(&'a self, raw: &'a str, selector: Option<&'a str>) -> Job<'a, String> {
        Box::pin(async move {
            let reader = self
                .0
                .try_state::<zephium_public_fetch::PublicReader>()
                .ok_or(AutomationRefusal::Unavailable)?;
            let url = public_url(raw)?;
            let io = PublicIo::for_origin(&reader, &url);
            read_page(&io, url, selector).await
        })
    }
}

fn public_url(raw: &str) -> Result<tauri::Url, AutomationRefusal> {
    let url = tauri::Url::parse(raw).map_err(|_| AutomationRefusal::Invalid)?;
    zephium_public_fetch::guard::public_target(&url)
        .then_some(url)
        .ok_or(AutomationRefusal::ReadRefused)
}

async fn read_page(
    io: &dyn Fetcher,
    url: tauri::Url,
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

pub(super) async fn worker(
    app: AppHandle,
    profile: ProfileId,
    signals: tokio::sync::watch::Receiver<zephium_app::system::github_sync::Environment>,
) {
    let Some(store) = store() else { return };
    #[cfg(feature = "work-product")]
    let executor = executor::Executor {
        reader: Reader(app.clone()),
        profile,
    };
    #[cfg(not(feature = "work-product"))]
    let executor = automations::UnavailableExecutor;
    automations::run(
        store,
        profile,
        signals,
        Reader(app.clone()),
        executor,
        |inbox, notice| {
            if let Some(a) = notice {
                crate::focus_alerts::notify(
                    &format!("automation-{}", a.id),
                    &crate::menu_text::message("left_automations", "Automations"),
                    &a.draft.name,
                );
            }
            use SystemTopicV1::*;
            invalidate(
                &app,
                profile,
                if inbox {
                    &[Automations, Inbox]
                } else {
                    &[Automations]
                },
            )
        },
    )
    .await;
}

#[cfg(feature = "work-product")]
fn enabled(app: &AppHandle) -> Result<(), AutomationRefusal> {
    if app
        .try_state::<crate::keymap::Keymap>()
        .is_some_and(|k| k.ai_enabled())
    {
        Ok(())
    } else {
        Err(AutomationRefusal::ExecutorUnavailable)
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn automation_draft(
    caller: WebviewWindow,
    text: String,
    area: SpaceId,
) -> Result<AutomationDraft, AutomationRefusal> {
    if !authorize(&caller, CallerPolicy::Main, "automation_draft") {
        return Err(AutomationRefusal::Unavailable);
    }
    let profile = caller
        .state::<SystemState>()
        .scope()
        .ok_or(AutomationRefusal::Unavailable)?
        .profile;
    let scope = current_scope(caller.app_handle(), profile)?;
    checked_request(&text, bounded(&text, 4096))?;
    if !scope.spaces.iter().any(|s| s.id == area.to_string()) {
        return Err(AutomationRefusal::NotFound);
    }
    #[cfg(not(feature = "work-product"))]
    return Err(AutomationRefusal::ExecutorUnavailable);
    #[cfg(feature = "work-product")]
    {
        enabled(caller.app_handle())?;
        let _permit = permit()?;
        let db = store().ok_or(AutomationRefusal::Unavailable)?;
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
        let current = current_scope(caller.app_handle(), scope.profile)?;
        if !current.spaces.iter().any(|s| s.id == area.to_string()) {
            return Err(AutomationRefusal::NotFound);
        }
        Ok(draft)
    }
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn automation_call(
    caller: WebviewWindow,
    expected_profile: String,
    area: SpaceId,
    call: AutomationCall,
) -> AutomationReply {
    let result = async {
        let scope = caller_scope(
            &caller,
            CallerPolicy::Main,
            "automation_call",
            &expected_profile,
        )?;
        checked_request(&call, call.valid())?;
        if let AutomationCall::Create { draft } | AutomationCall::Update { draft, .. } = &call {
            if let AutomationTrigger::V1(TriggerV1::PageChange { url, .. }) = &draft.trigger {
                public_url(url)?;
            }
        }
        if !scope.spaces.iter().any(|s| s.id == area.to_string()) {
            return Err(AutomationRefusal::NotFound);
        }
        let _permit = permit()?;
        let store = store().ok_or(AutomationRefusal::Unavailable)?;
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
            workers::automation_changed(caller.app_handle(), scope.profile);
            invalidate(
                caller.app_handle(),
                scope.profile,
                &[SystemTopicV1::Automations, SystemTopicV1::Inbox],
            );
        }
        current_scope(caller.app_handle(), scope.profile)?;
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
