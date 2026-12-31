//! Device callbacks and the window share one replaceable snapshot per turn.
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
pub use zephium_agents::contains_recognized_secret;
pub use zephium_voice::{
    live, Control, Conversation, Ending, Fault, Listener, Stop, SystemVoice, Utterance, HOLD,
    MAX_MS,
};
#[cfg(windows)]
mod window;
#[cfg(windows)]
pub use window::VoiceWindow;
#[cfg(windows)]
pub use zephium_engine::VoiceChord;
struct Latest {
    level: [f32; 5],
    words: Option<String>,
    last: Instant,
    ready: bool,
    result: Option<Result<Utterance, Fault>>,
}

struct Events {
    latest: Mutex<Latest>,
    wake: async_channel::Sender<()>,
    control: Arc<Control>,
}

impl Events {
    fn update(&self, write: impl FnOnce(&mut Latest)) {
        if let Ok(mut state) = self.latest.lock() {
            write(&mut state);
            let _ = self.wake.try_send(());
        }
    }
}
impl Listener for Events {
    fn active(&self) -> bool {
        !self.control.stopped()
    }
    fn ready(&self) {
        self.update(|l| {
            l.ready = true;
            l.last = Instant::now();
        })
    }
    fn receiving(&self) -> bool {
        self.latest
            .lock()
            .is_ok_and(|l| l.last.elapsed() < Duration::from_secs(3))
    }
    fn levels(&self, levels: &[f32]) {
        self.update(|l| {
            l.last = Instant::now();
            let n = levels.len().min(l.level.len());
            l.level.rotate_left(n);
            l.level[5 - n..].copy_from_slice(&levels[levels.len() - n..]);
        });
    }
    fn partial(&self, words: &str) {
        let start = words.char_indices().rev().nth(59).map_or(0, |(i, _)| i);
        self.update(|l| {
            l.words = Some(if start == 0 {
                words.to_owned()
            } else {
                format!("…{}", &words[start..])
            })
        });
    }
    fn ended(&self, end: Ending) {
        self.control.signal(Stop::End(end))
    }
}

pub struct Input {
    events: Arc<Events>,
    rx: async_channel::Receiver<()>,
}
pub struct Update {
    pub level: [f32; 5],
    pub words: Option<String>,
    pub ready: bool,
    pub result: Option<Result<Utterance, Fault>>,
}
impl Input {
    pub async fn next(&self) -> Option<Update> {
        self.rx.recv().await.ok()?;
        let mut l = self.events.latest.lock().ok()?;
        Some(Update {
            result: l.result.take(),
            level: l.level,
            words: l.words.take(),
            ready: l.ready,
        })
    }
}

pub fn listen(voice: Arc<dyn Conversation>, control: Arc<Control>) -> Result<Input, Fault> {
    crate::diagnostics::hear_voice();
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        #[cfg(windows)]
        return Err(Fault::WorkerBusy);
        #[cfg(not(windows))]
        return Err(Fault::NoMicrophone);
    }
    let (wake, rx) = async_channel::bounded(1);

    let events = Arc::new(Events {
        control: control.clone(),
        wake,
        latest: Mutex::new(Latest {
            level: [0.; 5],
            words: None,
            ready: false,
            last: Instant::now(),
            result: None,
        }),
    });
    let worker = events.clone();
    let started = std::thread::Builder::new()
        .name("voice-input".into())
        .spawn(move || {
            let result = voice.listen(worker.clone(), &worker.control);
            BUSY.store(false, Ordering::Release);
            worker.update(|l| l.result = Some(result));
        });

    if started.is_err() {
        BUSY.store(false, Ordering::Release);
        return Err(Fault::Recognizer);
    }
    Ok(Input { events, rx })
}
pub fn speak(
    voice: Arc<dyn Conversation>,
    words: String,
    worker: Arc<Control>,
) -> async_channel::Receiver<Result<(), Fault>> {
    let (tx, rx) = async_channel::bounded(1);
    let _ = std::thread::Builder::new()
        .name("voice-output".into())
        .spawn(move || {
            let _ = tx.try_send(voice.answer(&words, &worker));
        });
    rx
}

/// A page can deliver a shortcut before focus moves to the shell, so its
/// release may still go to the page. Only sample the shortcut while held.
#[cfg(windows)]
pub fn pressed(key: u32) -> bool {
    // SAFETY: this reads the current state of a single virtual key.
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key as i32) < 0 }
}

#[derive(serde::Serialize)]
pub struct Card {
    #[serde(rename = "ref")]
    pub reference: usize,
    pub name: String,
    pub site: Option<String>,
    pub front: bool,
    /// Which it was of those they pointed at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointed: Option<usize>,
    pub selected: bool,
}

/// A page a search found, as it is numbered on the canvas.
#[derive(serde::Serialize)]
pub struct Found {
    pub number: usize,
    pub name: String,
    pub site: String,
}

#[derive(serde::Serialize)]
pub struct Agent {
    pub name: Option<String>,
    /// What it was asked for, in the person's words.
    pub work: String,
    pub state: zephium_core::product::TaskState,
    pub waiting: bool,
}

/// A piece of the page in front they pointed at. What it says is not told.
#[derive(serde::Serialize)]
pub struct Pointed {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: &'static str,
}

/// How much of the screen is told in bytes, results and cards together.
const TOLD: usize = 2500;
const TOLD_RESULTS: usize = 1100;

fn fits<T: serde::Serialize>(
    rows: impl Iterator<Item = T>,
    size: &mut usize,
    most: usize,
) -> Vec<T> {
    rows.take_while(|row| {
        *size += serde_json::to_string(row).map_or(most, |row| row.len() + 1);
        *size <= most
    })
    .collect()
}

/// Cards arrive in priority order, with stable references in spatial order.
pub fn describe(
    workspace: String,
    local_time: String,
    cards: impl Iterator<Item = Card>,
    results: impl Iterator<Item = Found>,
    agents: Vec<Agent>,
    pointed: Vec<Pointed>,
    question: bool,
) -> String {
    let mut size = 0;
    let results = fits(results, &mut size, TOLD_RESULTS);
    size = size.min(TOLD_RESULTS);
    let mut visible = fits(cards, &mut size, TOLD);
    visible.sort_by_key(|card| card.reference);
    serde_json::json!({
        "workspace": workspace, "local_time": local_time,
        "cards_left_to_right": visible, "results": results, "agents": agents,
        "pointed_on_page": pointed, "question": question
    })
    .to_string()
}
