//! What a person does in a few minutes of talking, from sound files. The
//! server's `scripts/live-voice.ts` makes the files and runs this.
use super::*;
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Mutex,
};
use zephium_host::voice::live::{Audio, Link};

/// Samples in a frame, and the time it lasts.
const FRAME: usize = 480;
fn frame_time() -> Duration {
    Duration::from_secs(1) * FRAME as u32 / 24_000
}

/// How Zephium's own voice comes back into the microphone.
#[derive(Clone, Copy, Debug)]
enum Room {
    Headphones,
    /// The system's canceller, which needs a moment to learn the room.
    Cancelled,
    /// Speakers, and nothing that takes them out.
    Speakers,
}
impl Room {
    fn named(name: &str) -> Self {
        match name {
            "headphones" => Self::Headphones,
            "speakers" => Self::Speakers,
            _ => Self::Cancelled,
        }
    }
    /// The way over the desk and two walls: the delay in samples, the loudness.
    fn paths(self, heard: usize) -> [(usize, f32); 3] {
        let gain = match self {
            Self::Headphones => 0.,
            Self::Cancelled if heard > 12_000 => 0.006,
            Self::Cancelled | Self::Speakers => 0.25,
        };
        [(2_880, gain), (3_650, gain * 0.5), (5_300, gain * -0.3)]
    }
}

/// Speaks the files into the session as a microphone in a room would: with a
/// little noise, and with what comes back of the speakers.
struct Files {
    room: Room,
    /// Headphones are put on or taken off.
    change: Arc<AtomicBool>,
    /// How long it went on speaking after somebody began to.
    stopped: mpsc::Sender<Duration>,
    requests: Mutex<mpsc::Receiver<Vec<i16>>>,
    ended: mpsc::Sender<(Instant, Instant)>,
    sound: mpsc::Sender<Instant>,
}

impl Audio for Files {
    fn run(&self, port: &Arc<Link>) -> Result<(), Fault> {
        let mut input = vec![].into_iter();
        let mut waiting = false;
        let mut next = Instant::now();
        let mut started = next;
        const REACH: usize = 6_000;
        let mut played: VecDeque<f32> = std::iter::repeat_n(0., REACH).collect();
        let mut heard = 0;
        let mut sounding = Instant::now() - Duration::from_secs(1);
        let mut into: Option<Instant> = None;
        let path = std::env::var("VOICE_RECORD").ok().filter(|p| !p.is_empty());
        let mut record = path.and_then(|p| {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p);
            file.ok().map(std::io::BufWriter::new)
        });
        let mut noise = 1_u32;
        let requests = self.requests.lock().map_err(|_| Fault::DeviceLost)?;
        while port.active() {
            if self.change.swap(false, Ordering::AcqRel) {
                port.moved();
                return Ok(());
            }
            if let Ok(samples) = requests.try_recv() {
                started = Instant::now();
                into = (sounding.elapsed() < frame_time() * 3).then_some(started);
                input = samples.into_iter();
            }
            let before = input.len();
            let paths = self.room.paths(heard);
            let frame = std::array::from_fn(|i| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let room = (noise >> 24) as i16 / 2 - 64;
                let back: f32 = paths.iter().map(|(d, g)| played[REACH + i - d] * g).sum();
                let back = (back * 32767.) as i16;
                let said: i16 = input.next().unwrap_or_default();
                said.saturating_add(back).saturating_add(room)
            });
            if !port.capture(&frame) {
                return Ok(());
            }
            if before > 0 && input.len() == 0 {
                let _ = self.ended.send((started, Instant::now()));
                waiting = true;
            }
            let mut output = [0.; FRAME];
            port.render(&mut output);
            if let Some(file) = &mut record {
                for (said, heard) in frame.iter().zip(output) {
                    let both = said.saturating_add((heard * 32767.) as i16);
                    let _ = file.write_all(&both.to_le_bytes());
                }
            }
            played.extend(output);
            played.drain(..FRAME);
            if output.iter().any(|v| v.abs() > 0.001) {
                heard += FRAME;
                sounding = Instant::now();
            } else if sounding.elapsed() > frame_time() * 8
                && let Some(at) = into.take()
            {
                let _ = self.stopped.send(sounding.duration_since(at));
            }
            if waiting && input.len() == 0 && output.iter().any(|v| v.abs() > 0.001) {
                let _ = self.sound.send(Instant::now());
                waiting = false;
            }
            next += frame_time();
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}

/// Passes everything on until the line is cut.
fn line(to: u16, cut: Arc<AtomicBool>) -> anyhow::Result<u16> {
    let runtime = tokio::runtime::Handle::current();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
    let port = listener.local_addr()?.port();
    runtime.spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            let cut = cut.clone();
            tokio::spawn(async move {
                let Ok(mut far) = tokio::net::TcpStream::connect(("127.0.0.1", to)).await else {
                    return;
                };
                let _ = near.set_nodelay(true);
                let _ = far.set_nodelay(true);
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                    _ = async {
                        while !cut.swap(false, Ordering::AcqRel) {
                            tokio::time::sleep(Duration::from_secs(1) / 50).await;
                        }
                    } => {}
                }
            });
        }
    });
    Ok(port)
}

struct Step {
    say: String,
    expect: Vec<String>,
    all: Vec<String>,
    want: String,
    select: String,
    over: bool,
    softly: bool,
    listen: u64,
    moves: bool,
    late: String,
    results: bool,
    silence: u64,
    click: bool,
    broken: bool,
}
impl From<&serde_json::Value> for Step {
    fn from(v: &serde_json::Value) -> Self {
        let is = |name: &str| v[name].as_bool().unwrap_or_default();
        let word = |name: &str| v[name].as_str().unwrap_or_default().to_owned();
        let list = |name: &str| -> Vec<String> {
            let all = v[name].as_array().into_iter().flatten();
            all.filter_map(|e| Some(e.as_str()?.into())).collect()
        };
        Self {
            say: word("say"),
            expect: list("expect"),
            all: list("all"),
            want: word("want"),
            select: word("select"),
            over: is("over"),
            softly: is("softly"),
            listen: v["listen"].as_u64().unwrap_or_default(),
            moves: is("moves"),
            late: word("late"),
            results: is("results"),
            silence: v["silence"].as_u64().unwrap_or_default(),
            click: is("click"),
            broken: is("broken"),
        }
    }
}

struct Talk<'a> {
    b: &'a mut bench::Bench,
    events: tokio::sync::mpsc::Receiver<Event>,
    /// What the island said, in order.
    states: Vec<String>,
    usage: u64,
}

/// What came of one thing that was said.
#[derive(Default)]
struct Came {
    thinking: Option<Instant>,
    words: Option<Instant>,
    drawn: Option<Instant>,
    speaking: bool,
    settled: bool,
    interrupted: bool,
    /// What Zephium said, sentence by sentence.
    said: Vec<String>,
    ended: Option<Failure>,
    calls: Vec<(String, String, String)>,
}

impl Talk<'_> {
    fn pump(&mut self, came: &mut Came) -> anyhow::Result<bool> {
        let Ok(event) = self.events.try_recv() else {
            self.b.cx.run_until_parked();
            std::thread::sleep(frame_time() / 10);
            return Ok(false);
        };
        let mut call = None;
        let now = Instant::now();
        match &event {
            Event::Thinking => {
                came.thinking.get_or_insert(now);
            }
            Event::Hearing => {
                came.settled = false;
                came.thinking = None;
            }
            Event::Caption { own: true, .. } => {
                came.words.get_or_insert(now);
            }
            Event::Call(c) => {
                let name = serde_json::to_value(c.action)?;
                call = Some((name.as_str().unwrap_or_default().to_owned(), c.text.clone()));
            }
            Event::Usage(micros) => self.usage = *micros,
            Event::Speaking => came.speaking = true,
            Event::Caption {
                own: false,
                words,
                complete: true,
            } => came.said.push(words.clone()),
            Event::Interrupted => came.interrupted = true,
            Event::Waiting => came.settled = true,
            Event::Ended(e) => came.ended = Some(*e),
            _ => {}
        }
        self.b.update(|s, w, cx| s.live_event(event, w, cx))?;
        let said = self.b.update(|s, _, cx| match &s.capsule.voice {
            Some(Voice::Live(line, _)) => line.read(cx).words.to_string(),
            Some(Voice::Disconnected(why, ..)) => (*why).to_owned(),
            _ => String::new(),
        })?;
        if let Some((name, text)) = call {
            came.calls.push((name, text, said.clone()));
            self.b.cx.run_until_parked();
            let window = self.b.window;
            self.b
                .cx
                .update_window(window, |_, w, cx| w.draw(cx).clear(cx))?;
            came.drawn.get_or_insert_with(Instant::now);
        }
        if self.states.last() != Some(&said) {
            self.states.push(said);
        }
        Ok(true)
    }

    fn until(
        &mut self,
        came: &mut Came,
        most: Duration,
        done: impl Fn(&Came) -> bool,
    ) -> anyhow::Result<bool> {
        let began = Instant::now();
        while !done(came) {
            if began.elapsed() > most {
                return Ok(false);
            }
            self.pump(came)?;
        }
        Ok(true)
    }
}

#[test]
#[ignore = "uses the local live voice server and its sound files"]
fn spoken() -> anyhow::Result<()> {
    let path = std::path::PathBuf::from(std::env::var("VOICE_FILES")?);
    let server = std::env::var("VOICE_PORT")?.parse()?;
    let flag = |name| std::env::var(name).as_deref() == Ok("1");
    let steps: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(path.join("steps.json"))?)?;
    let steps: Vec<Step> = steps.iter().map(Step::from).collect();
    bench::run(|b| {
        let cut = Arc::new(AtomicBool::new(false));
        let port = line(server, cut.clone())?;
        let (start, requests) = mpsc::channel();
        let (ended, ends) = mpsc::channel();
        let (sound, sounds) = mpsc::channel();
        let (stopped, stops) = mpsc::channel();
        let change = Arc::new(AtomicBool::new(false));
        let room = Room::named(&std::env::var("VOICE_ROOM").unwrap_or_default());
        println!("{room:?}");
        let (session, events) = Session::with_audio(
            port,
            m::ResourceId::generate().to_string(),
            Arc::default(),
            Arc::new(Files {
                room,
                change: change.clone(),
                stopped,
                requests: Mutex::new(requests),
                ended,
                sound,
            }),
        );
        b.update(|s, _, cx| {
            s.draw_searches(true);
            s.attach_live(session, cx)
        })?;
        let mut talk = Talk {
            b,
            events,
            states: vec![],
            usage: 0,
        };
        let mut missed = 0;
        let ready = Duration::from_secs(12);
        let listens = |t: &mut Talk| -> anyhow::Result<()> {
            let began = Instant::now();
            loop {
                t.pump(&mut Came::default())?;
                if t.states.last().is_some_and(|s| s == "Listening") {
                    return Ok(());
                }
                anyhow::ensure!(began.elapsed() < ready, "never listened: {:?}", t.states);
            }
        };
        listens(&mut talk)?;
        if flag("VOICE_LIMIT") {
            let mut came = Came::default();
            talk.until(&mut came, Duration::from_secs(20), |c| c.ended.is_some())?;
            println!("limit: {:?}, states {:?}", came.ended, talk.states);
            anyhow::ensure!(came.ended == Some(Failure::Limit));
            return Ok(());
        }
        for (i, step) in steps.iter().enumerate() {
            let n = i + 1;
            let mut came = Came::default();
            if step.broken {
                talk.states.clear();
                let at = Instant::now();
                cut.store(true, Ordering::Release);
                while !talk.states.iter().any(|s| s.contains("again")) {
                    talk.pump(&mut came)?;
                    anyhow::ensure!(at.elapsed() < ready, "the loss went unseen");
                }
                listens(&mut talk)?;
                println!("     connection back after {} ms", at.elapsed().as_millis());
            }
            talk.states.clear();
            if step.silence > 0 {
                let before = talk.usage;
                if step.click {
                    start.send(vec![20_000; FRAME])?;
                }
                let most = Duration::from_secs(step.silence);
                let heard = talk.until(&mut came, most, |c| c.settled || c.speaking)?;
                println!(
                    "{n:2}. silence: states {:?}, cost {}",
                    talk.states,
                    talk.usage - before
                );
                missed += usize::from(heard || !came.calls.is_empty());
                let _ = ends.recv_timeout(Duration::from_secs(1) / 1000);
                continue;
            }
            if !step.select.is_empty() {
                talk.b.update(|s, _, cx| {
                    let mut cards = s.cards().iter();
                    let card = cards.find(|c| c.title.to_lowercase().contains(&step.select));
                    let id = card.map(|c| c.id);
                    id.map(|id| s.select(id, cx))
                })?;
            }
            let bytes = std::fs::read(path.join(format!("{n}.pcm")))?;
            anyhow::ensure!(!bytes.is_empty() && bytes.len() < 720_000);
            while sounds.try_recv().is_ok() {}
            let samples = bytes.as_chunks::<2>().0.iter();
            let part = if step.softly { 0.1 } else { 1. };
            while stops.try_recv().is_ok() {}
            let samples = samples.map(|p| (f32::from(i16::from_le_bytes(*p)) * part) as i16);
            start.send(samples.collect())?;
            if !step.late.is_empty() {
                talk.until(&mut came, Duration::from_secs(1), |_| false)?;
                let late = step.late.clone();
                talk.b.update(|s, _, _| {
                    if let Some(live) = &s.voice.live {
                        live.session.announce(late);
                    }
                })?;
            }
            let (_, end) = loop {
                if let Ok(at) = ends.try_recv() {
                    break at;
                }
                talk.pump(&mut came)?;
                anyhow::ensure!(
                    came.ended.is_none() && !talk.states.iter().any(|s| s.contains("again")),
                    "lost while speaking: {:?} {:?}",
                    came.ended,
                    talk.states
                );
            };
            let early = came.speaking && !step.over;
            let calls = came.calls.len();
            came.speaking = false;
            came.settled = false;
            // The next one talks into this answer: stop at its first sound.
            let next = steps.get(n).is_some_and(|s| s.over);
            let done = talk.until(&mut came, Duration::from_secs(16), |c| {
                c.ended.is_some() || c.speaking && (next || c.settled)
            })?;
            let ms = |at: Option<Instant>| {
                at.map_or_else(
                    || "-".to_owned(),
                    |at| at.saturating_duration_since(end).as_millis().to_string(),
                )
            };
            let actions: Vec<_> = came.calls.iter().map(|(name, ..)| name.as_str()).collect();
            let right = match actions[..] {
                [] => step.expect.iter().any(|e| e == "spoken"),
                [one] => step.expect.iter().any(|e| e == one) && came.calls[0].2 != REFUSED,
                _ => actions == step.all && came.calls.iter().all(|c| c.2 != REFUSED),
            } && came
                .calls
                .first()
                .is_none_or(|c| c.1.to_lowercase().contains(&step.want))
                && done
                && came.ended.is_none();
            missed += usize::from(!right);
            println!(
                "{n:2}. {} “{}”\n     thinking {} words {} action {} sound {} ms, USD {:.4}{}{}\n     {:?}\n     {:?}",
                if right { "ok  " } else { "MISS" },
                step.say,
                ms(came.thinking),
                ms(came.words),
                ms(came.drawn),
                ms(sounds.recv_timeout(Duration::from_secs(1) / 5).ok()),
                talk.usage as f64 / 1e6,
                if early { ", spoke before the end" } else { "" },
                if calls > 0 { ", acted before the end" } else { "" },
                came.calls,
                talk.states,
            );
            if let Some((_, text, _)) = came.calls.iter().find(|(name, ..)| name == "task") {
                let words = text.replace('\n', " ");
                let today = talk.b.read(|s| s.today());
                let task = places::words::read(&words, today);
                println!("     task “{}” due {:?}", task.title, task.due);
                missed += usize::from(task.due != today.add_days(1));
            }
            if step.over {
                let after = stops.recv_timeout(Duration::from_secs(1));
                println!("     stopped after {after:?}");
                missed += usize::from(after.is_err());
            }
            if !step.late.is_empty() {
                let most = Duration::from_secs(14);
                let told = talk.until(&mut came, most, |c| c.said.len() > 1)?;
                println!("     told late: {told} {:?}", came.said);
                missed += usize::from(!told);
            }
            if step.listen > 0 && came.ended.is_none() {
                came.interrupted = false;
                change.store(step.moves, Ordering::Release);
                let most = Duration::from_secs(step.listen);
                let broke = talk.until(&mut came, most, |c| c.interrupted || c.settled)?;
                println!(
                    "     spoke on for {} s: {}",
                    step.listen,
                    if broke { "NO" } else { "yes" }
                );
                missed += usize::from(broke);
            }
            if let Some(why) = came.ended {
                anyhow::bail!("ended {why:?}");
            }
            if step.results {
                let rows = [
                    ("sound.example/quiet", "Quiet headphones, compared"),
                    ("shop.example/hush", "Hush 4 headphones"),
                ];
                let found = crate::shell::search::tests::found("quiet headphones", &rows)?;
                let found = found.as_ref().clone();
                crate::shell::pictures::search::show(talk.b, "", found, None, false)?;
                let window = talk.b.window;
                for _ in 0..4 {
                    talk.b.cx.run_until_parked();
                    talk.b.cx.update_window(window, |_, w, cx| {
                        w.simulate_next_frame(cx);
                        w.draw(cx).clear(cx)
                    })?;
                }
            }
        }
        talk.b.update(|s, _, cx| {
            let cards: Vec<_> = s.cards().iter().map(|c| c.title.to_string()).collect();
            println!("cards {cards:?}");
            s.cancel_voice(cx)
        })?;
        anyhow::ensure!(missed == 0, "{missed} steps went wrong");
        Ok(())
    })
}
