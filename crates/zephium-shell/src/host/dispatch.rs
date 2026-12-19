use async_channel::Sender;
use gpui::{App, Task};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use zephium_host::cards::MainThreadDispatch;

type Job = Box<dyn FnOnce() + Send>;

pub struct Dispatcher {
    queue: Sender<Job>,
    drain: Task<()>,
    receiver: async_channel::Receiver<Job>,
}

impl Dispatcher {
    pub fn new(cx: &App) -> (Self, MainThreadDispatch) {
        let (queue, rx) = async_channel::bounded::<Job>(1024);
        let receiver = rx.clone();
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
        (
            Self {
                queue,
                drain,
                receiver,
            },
            dispatch,
        )
    }
    // GPUI no longer schedules its normal drain during Windows end-session.
    // Keep serving engine work in the shutdown future itself.
    pub async fn during_shutdown(self, work: impl Future<Output = bool>) -> bool {
        drop(self.drain);
        tokio::pin!(work);
        let clean = loop {
            tokio::select! {
                clean=&mut work=>break clean,
                Ok(job)=self.receiver.recv()=>job(),
            }
        };
        self.queue.close();
        while let Ok(job) = self.receiver.try_recv() {
            job()
        }
        clean
    }
}
