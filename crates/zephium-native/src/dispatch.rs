use async_channel::Sender;
use gpui::{App, Task};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use zephium_core::ports::engine::Engine;
use zephium_engine::{MainThreadDispatch, WebviewEngine};

type Job = Box<dyn FnOnce() + Send>;

pub struct Dispatcher {
    queue: Sender<Job>,
    drain: Task<()>,
    shutdown_slot: Arc<AtomicBool>,
    directory: tempfile::TempDir,
}

impl Dispatcher {
    pub fn new(cx: &App, directory: tempfile::TempDir) -> (Self, MainThreadDispatch) {
        let (queue, rx) = async_channel::bounded::<Job>(1024);
        let tx = queue.clone();
        let owner = std::thread::current().id();
        let shutdown_slot = Arc::new(AtomicBool::new(false));
        let slot = shutdown_slot.clone();
        let dispatch: MainThreadDispatch = Arc::new(move |job| {
            if !tx.is_closed() {
                return tx.try_send(job).is_ok();
            }
            // Only shutdown itself can consume this final dispatch. The queue
            // is already drained and the slot closes before any native call.
            if std::thread::current().id() == owner && slot.swap(false, Ordering::AcqRel) {
                job();
                return true;
            }
            false
        });
        // Run outside App::update. A nested COM message pump cannot poll this
        // future again while it is executing a controller constructor.
        let drain = cx.spawn(async move |cx| {
            while let Ok(job) = rx.recv().await {
                let start = Instant::now();
                job();
                while start.elapsed() < Duration::from_millis(2) {
                    let Ok(next) = rx.try_recv() else {
                        break;
                    };
                    next();
                }
                if !rx.is_empty() {
                    cx.background_executor()
                        .timer(Duration::from_millis(1))
                        .await;
                }
            }
        });
        (
            Self {
                queue,
                drain,
                shutdown_slot,
                directory,
            },
            dispatch,
        )
    }

    pub async fn shutdown_host(self, host: zephium_host::Host, executor: gpui::BackgroundExecutor) {
        if !matches!(host.shutdown().await, zephium_host::ShutdownOutcome::Clean) {
            eprintln!("Browser shutdown incomplete");
        }
        self.queue.close();
        self.drain.await;
        if executor
            .spawn(async move { self.directory.close() })
            .await
            .is_err()
        {
            eprintln!("Could not remove temporary browser storage");
        }
    }

    pub fn shutdown(self, engine: Arc<WebviewEngine>) -> impl Future<Output = ()> {
        self.queue.close();
        async move {
            self.drain.await;
            let (tx, rx) = async_channel::bounded(1);
            self.shutdown_slot.store(true, Ordering::Release);
            engine.shutdown(Box::new(move |clean| {
                let _ = tx.try_send(clean);
            }));
            if rx.recv().await != Ok(true) {
                eprintln!("Native page shutdown incomplete");
            }
            if !matches!(
                tokio::task::spawn_blocking(move || self.directory.close()).await,
                Ok(Ok(()))
            ) {
                eprintln!("Could not remove temporary browser storage");
            }
        }
    }
}
