use super::*;
use std::sync::{mpsc, Mutex};
use zephium_host::voice::live::{Audio, Link};

fn frame_time() -> Duration {
    Duration::from_secs(1) * 480 / 24_000
}

struct Files {
    requests: Mutex<mpsc::Receiver<Vec<i16>>>,
    end: mpsc::Sender<Instant>,
    sound: mpsc::Sender<Instant>,
}

impl Audio for Files {
    fn run(&self, port: &Arc<Link>) -> Result<(), Fault> {
        let mut input = vec![].into_iter();
        let mut waiting = false;
        let mut next = Instant::now();
        let requests = self.requests.lock().map_err(|_| Fault::DeviceLost)?;
        while port.active() {
            if let Ok(samples) = requests.try_recv() {
                input = samples.into_iter();
                waiting = true;
            }
            let before = input.len();
            let frame = std::array::from_fn(|_| input.next().unwrap_or_default());
            if !port.capture(&frame) {
                return Err(Fault::DeviceLost);
            }
            if before > 0 && input.len() == 0 {
                let _ = self.end.send(Instant::now());
            }
            let mut output = [0.; 480];
            port.render(&mut output);
            if waiting && output.iter().any(|v| v.abs() > 0.001) {
                let _ = self.sound.send(Instant::now());
                waiting = false;
            }
            next += frame_time();
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}

#[test]
#[ignore = "uses the local live voice server and six PCM files"]
fn spoken_requests() -> anyhow::Result<()> {
    let path = std::path::PathBuf::from(std::env::var("VOICE_FILES")?);
    let port = std::env::var("VOICE_PORT")?.parse()?;
    bench::run(|b| {
        let (start, requests) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        let (sound, sounds) = mpsc::channel();
        let (session, mut rx) = Session::with_audio(
            port,
            m::ResourceId::generate().to_string(),
            Arc::default(),
            Arc::new(Files {
                requests: Mutex::new(requests),
                end,
                sound,
            }),
        );
        b.update(|s, _, cx| s.attach_live(session, cx))?;
        let mut usage = 0;
        let mut missed = 0;
        for i in 1..=6 {
            let bytes = std::fs::read(path.join(format!("{i}.pcm")))?;
            anyhow::ensure!(!bytes.is_empty() && bytes.len() < 480000);
            start.send(
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| i16::from_le_bytes(*p))
                    .collect(),
            )?;
            let begin = Instant::now();
            let mut drawn = None;
            let mut action = None;
            let mut speaking = false;
            loop {
                anyhow::ensure!(
                    begin.elapsed() < Duration::from_secs(22),
                    "request timed out"
                );
                let Ok(event) = rx.try_recv() else {
                    b.cx.run_until_parked();
                    std::thread::sleep(frame_time() / 10);
                    continue;
                };
                let call = matches!(event, Event::Call(_));
                match &event {
                    Event::Ended(e) => anyhow::bail!("session ended {e:?}"),
                    Event::Call(c) => {
                        action = Some(c.action);
                        // Only exercise benign local commands in the throwaway profile.
                        if !matches!(c.action, Action::Search | Action::Note | Action::Task) {
                            if let Event::Call(c) = event {
                                c.finish(Status::Unavailable)
                            }
                            continue;
                        }
                    }
                    Event::Usage(micros) => usage = *micros,
                    Event::Speaking => speaking = true,
                    Event::Listening(_) if speaking => break,
                    _ => {}
                }
                b.update(|s, w, cx| s.live_event(event, w, cx))?;
                if call
                    && b.update(|s, _, cx| {
                        s.voice.live.as_ref().is_some_and(|active| {
                            action.is_some_and(|a| active.line.read(cx).words == label(a))
                        })
                    })?
                {
                    b.cx.run_until_parked();
                    b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
                    drawn = Some(Instant::now());
                }
            }
            let end = ended.recv_timeout(Duration::from_secs(1))?;
            let first = sounds.recv_timeout(Duration::from_secs(1))?;
            let expected = match i {
                5 => Action::Note,
                6 => Action::Task,
                _ => Action::Search,
            };
            if action != Some(expected) || drawn.is_none() {
                missed += 1
            }
            println!(
                "request {i} {action:?} action frame {} ms, sound {} ms, cumulative USD {:.6}",
                drawn.map_or_else(
                    || "missing".into(),
                    |d| d.saturating_duration_since(end).as_millis().to_string()
                ),
                first.saturating_duration_since(end).as_millis(),
                usage as f64 / 1e6
            );
        }
        b.update(|s, _, cx| s.cancel_voice(cx))?;
        anyhow::ensure!(missed == 0, "{missed} unexpected actions");
        Ok(())
    })
}

#[test]
fn no_navigation_to_local_resources_or_calls_after_a_selection_change() -> anyhow::Result<()> {
    bench::run(|b| {
        for target in [
            "127.0.0.1",
            "localhost",
            "user@example.org",
            "file:///tmp/x",
            "example.org/confirm",
            "example.org?token=a",
        ] {
            b.update(|s, w, cx| {
                let turn = Turn::capture(s, cx);
                assert!(matches!(
                    s.act_live(Action::Open, target, turn, w, cx),
                    Status::Unavailable
                ));
            })?;
        }
        let turn = b.update(|s, _, cx| Turn::capture(s, cx))?;
        b.update(|s, _, _| s.new_note("Selection".into()))?;
        b.settle(
            |_| true,
            |s| {
                s.cards()
                    .iter()
                    .any(|c| matches!(c.kind, CardKind::Note(_)))
            },
        )?;
        b.update(|s, _, cx| {
            let card = s
                .cards()
                .iter()
                .find(|c| matches!(c.kind, CardKind::Note(_)))
                .unwrap()
                .id;
            s.select(card, cx);
            assert!(!turn.valid(s, cx));
        })
    })
}
