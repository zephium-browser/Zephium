use async_channel::Sender;
use gpui::{App, Task};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use zephium_engine::MainThreadDispatch;

type Job = Box<dyn FnOnce() + Send>;

pub struct Dispatcher {
    queue: Sender<Job>,
    drain: Task<()>,
}

impl Dispatcher {
    pub fn new(cx: &App) -> (Self, MainThreadDispatch) {
        let (queue, rx) = async_channel::bounded::<Job>(1024);
        let tx = queue.clone();
        let dispatch: MainThreadDispatch = Arc::new(move |job| tx.try_send(job).is_ok());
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
        (Self { queue, drain }, dispatch)
    }
    pub async fn shutdown(self) {
        self.queue.close();
        self.drain.await;
    }
}
