//! Run only on an isolated Mac. No installed profile, visible window or public network.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> Result<(), String> {
    mac::run()
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{rc::autoreleasepool, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{
        ns_string, MainThreadMarker, NSBundle, NSDate, NSPoint, NSProcessInfo, NSRect, NSRunLoop,
        NSSize, NSString,
    };
    use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
    use std::{
        ptr::NonNull,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        sync::{mpsc, oneshot, watch},
    };
    use zephium_app::product::ProductService;
    use zephium_core::{
        blocker::{ContentPolicyGeneration, ContentRuleDigest, ContentRules},
        geometry::Rect,
        ports::engine::{
            ContentRuleSettlement, Engine, EngineEvent, NativeDispatch, Partition,
            ProfileDataErasureOutcome, UserContent, UserContentGeneration,
        },
        product::*,
        profiles::ProfileKind,
        session::PersistedProfile,
    };
    use zephium_engine::{
        page_reader::{readable, PageReaderPolicy},
        InitialUserContent, WebviewEngine,
    };
    use zephium_workflows::{Browser, Error, Recording, Runner};

    fn floor() -> Option<zephium_core::runtime_security::RuntimeSecurityAdvisories> {
        let os = NSProcessInfo::processInfo().operatingSystemVersion();
        let version = format!(
            "{}.{}.{}",
            os.majorVersion, os.minorVersion, os.patchVersion
        );
        let browser = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))?;
        // SAFETY: this is the system browser framework's loaded class.
        let kit = unsafe { NSBundle::bundleForClass(objc2::class!(WKWebView)) };
        let info = |bundle: &NSBundle, key: &NSString| {
            Some(
                bundle
                    .infoDictionary()?
                    .objectForKey(key)?
                    .downcast::<NSString>()
                    .ok()?
                    .to_string(),
            )
        };
        zephium_core::macos::assess_runtime(
            &version,
            &info(&browser, ns_string!("CFBundleShortVersionString"))?,
            &info(&browser, ns_string!("CFBundleVersion"))?,
            &info(&kit, ns_string!("CFBundleVersion"))?,
            jiff::Timestamp::now().as_second() as u64,
        )
        .ok()
    }

    async fn serve(server: tokio::net::TcpListener, changed: Arc<AtomicBool>) {
        while let Ok((mut socket, _)) = server.accept().await {
            let mut buf = [0; 4096];
            let Ok(Ok(n)) =
                tokio::time::timeout(Duration::from_secs(2), socket.read(&mut buf)).await
            else {
                continue;
            };
            let frame = buf[..n].starts_with(b"GET /frame ");
            let body = if buf[..n].starts_with(b"GET /comments ") {
                String::from("<iframe style='display:block;border:0' src='/frame'></iframe>")
            } else {
                let amount = match (frame, changed.load(Ordering::Acquire)) {
                    (false, false) => "$71",
                    (false, true) => "$84",
                    (true, false) => "3 comments",
                    (true, true) => "5 comments",
                };
                let label = if frame { "Comments" } else { "Revenue" };
                format!("<section><div id='metric' aria-label='{label}' style='width:180px;height:60px;background:#cae;font:24px sans-serif'>{amount}</div></section>")
            };
            let page =
                format!("<!doctype html><meta charset=utf-8><body style='margin:0'>{body}</body>");
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}", page.len());
            let _ = socket.write_all(response.as_bytes()).await;
        }
    }

    async fn exercise(
        engine: Arc<WebviewEngine>,
        store: ProductService,
        profile: ProfileId,
    ) -> Result<(), Error> {
        let mut scope = Scope {
            profile,
            space: SpaceId::generate(),
            workspace: None,
        };
        let op = store
            .submit(
                scope,
                0,
                Intent::SaveSpace(Space {
                    id: scope.space,
                    name: "Studio".into(),
                    order: 0,
                    look: Default::default(),
                    context: String::new(),
                }),
            )
            .await?;
        let today = store.submit(scope, op.revision, Intent::Today).await?;
        scope.workspace = today.workspace;
        let server = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| Error::Unavailable)?;
        let base = format!(
            "http://{}",
            server.local_addr().map_err(|_| Error::Unavailable)?
        );
        let changed = Arc::new(AtomicBool::new(false));
        let next = changed.clone();
        let mut servers = tokio::task::JoinSet::new();
        servers.spawn(serve(server, next));
        let origin = format!("{base}/");
        engine.set_page_reader(Some(PageReaderPolicy {
            sensitive: Arc::new(move |url| !url.starts_with(&origin)),
            human_input: Arc::new(|_| {}),
        }));
        let partition = Partition::Persistent(profile);
        let browser = Browser::new(engine.clone(), partition)?;
        let mut rec = Recording::new(browser.clone(), "Morning".into(), "/morning".into());
        let mut tabs = vec![];
        for name in ["revenue", "comments"] {
            let tab = ItemId::generate();
            if !engine.create_view(
                tab,
                partition,
                &format!("{base}/{name}"),
                Rect::new(0., 0., 1024., 768.),
            ) {
                return Err(Error::Unavailable);
            }
            tabs.push(tab);
            for _ in 0..100 {
                if readable(tab) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            rec.choose(tab).await?;
            for attempt in 0..30 {
                match rec.point(tab, 32, 28, name.into()).await {
                    Ok(_) => break,
                    Err(Error::Refused(_)) if attempt < 29 => {
                        tokio::time::sleep(Duration::from_millis(100)).await
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        let draft = rec.finish().await?;
        for tab in tabs {
            if engine.close(tab) != NativeDispatch::Scheduled {
                return Err(Error::Unavailable);
            }
        }
        let id = draft.workflow().id;
        let (pauses, _) = mpsc::channel(1);
        let runner = Runner::new(scope, store.clone(), browser, pauses)?;
        let first = runner
            .save(today.revision, draft)
            .await?
            .ok_or(Error::StoreRecordNotFound)?;
        if first.board.pieces.len() != 2 || first.board.pieces[0].value != "$71" {
            return Err(Error::InvalidWorkflow);
        }
        changed.store(true, Ordering::Release);
        let (_cancel, rx) = watch::channel(false);
        let outcome = runner.run(id, &[], rx).await?;
        let View::RunResult(board) = store.read(scope, Query::RunResult(outcome.run)).await? else {
            return Err(Error::StoreRecordNotFound);
        };
        if outcome.state != TaskState::Done
            || board.pieces.len() != 2
            || board.pieces[0].value != "$84"
            || board.pieces[1].value != "5 comments"
        {
            return Err(Error::InvalidWorkflow);
        }
        servers.shutdown().await;
        Ok(())
    }

    pub fn run() -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("main thread required")?;
        let _ = NSApplication::sharedApplication(mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let rt = tokio::runtime::Runtime::new().map_err(|_| "runtime unavailable")?;
        let _enter = rt.enter();
        let temp = tempfile::tempdir().map_err(|_| "temporary directory unavailable")?;
        let root = temp.path().to_owned();
        let profile = ProfileId::generate();
        // SAFETY: AppKit is on the main thread. The window outlives shutdown and stays unordered.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0., 0.), NSSize::new(1280., 900.)),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        let view = window.contentView().ok_or("no content view")?;
        let handle = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*view).cast()));
        let (tx, rx) = std::sync::mpsc::channel();
        let (ready, mut wait) = mpsc::channel(1);
        let engine = Arc::new(
            zephium_engine::install(
                handle,
                Arc::new(move |job| tx.send(job).is_ok()),
                root.clone(),
                floor().ok_or("unsupported runtime")?,
                InitialUserContent::new(
                    UserContentGeneration::new(1).ok_or("generation")?,
                    UserContent {
                        scripts: vec![],
                        styles: vec![],
                    },
                ),
                move |event| {
                    if let EngineEvent::ContentRulesSettled {
                        profile: id,
                        settlement: ContentRuleSettlement::Applied { .. },
                        ..
                    } = event
                        && id == profile
                    {
                        let _ = ready.try_send(());
                    }
                },
                |_| std::process::abort(),
            )
            .map_err(|_| "engine installation failed")?,
        );
        if engine.install_content_rules(
            profile,
            ContentPolicyGeneration::new(1).ok_or("generation")?,
            ContentRules::allow_all(ContentRuleDigest::from_bytes([0; 32])),
        ) != NativeDispatch::Scheduled
        {
            return Err("policy refused".into());
        }
        let worker = rt.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(90), async {
                wait.recv().await.ok_or(Error::Unavailable)?;
                let store = ProductService::open(
                    root,
                    PersistedProfile {
                        id: profile,
                        name: "Fixture".into(),
                        kind: ProfileKind::Named,
                    },
                    None,
                )
                .await?;
                let result = exercise(engine.clone(), store.clone(), profile).await;
                store.close().await?;
                result
            })
            .await;
            engine.set_page_reader(None);
            let (tx, rx) = oneshot::channel();
            engine.erase_profile_data(
                profile,
                Box::new(move |outcome| {
                    let _ = tx.send(outcome);
                }),
            );
            let erased = rx.await;
            let (tx, rx) = oneshot::channel();
            engine.shutdown(Box::new(move |done| {
                let _ = tx.send(done);
            }));
            if rx.await != Ok(true) || !matches!(erased, Ok(ProfileDataErasureOutcome::Verified)) {
                return Err("fixture cleanup not verified".to_owned());
            }
            result
                .map_err(|_| "workflow timed out")?
                .map_err(|e| format!("fixture failed {e:?}"))
        });
        let start = Instant::now();
        while !worker.is_finished() {
            if start.elapsed() > Duration::from_secs(180) {
                return Err("native deadline".into());
            }
            autoreleasepool(|_| {
                for job in rx.try_iter().take(128) {
                    job();
                }
                NSRunLoop::mainRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.002));
            });
        }
        rt.block_on(worker).map_err(|_| "worker stopped")??;
        println!("Recorded and refreshed both local pieces.");
        Ok(())
    }
}
