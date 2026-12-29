use super::*;
use std::collections::VecDeque;
use std::sync::{atomic::AtomicBool, Mutex};
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(target_os = "macos")]
pub(super) use platform::Observers;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

pub(super) struct Frame {
    pub bytes: Vec<u8>,
    pub peak: f32,
}
type Input = mpsc::Sender<Result<Frame, Fault>>;
#[derive(Default)]
struct Output {
    generation: u64,
    queue: VecDeque<i16>,
    submitted: usize,
    played: usize,
}
impl Output {
    fn take(&mut self, out: &mut [f32]) -> usize {
        let count = out.len().min(self.queue.len());
        for (dst, sample) in out.iter_mut().zip(self.queue.drain(..count)) {
            *dst = f32::from(sample) / 32768.;
        }
        self.submitted += count;
        count
    }
}

pub trait Audio: Send + Sync + 'static {
    /// Whether the system would ask the person before it lets us listen.
    fn undecided(&self) -> bool {
        false
    }
    /// Has the system ask them, and waits for what they say.
    fn allow(&self) -> Result<(), Fault> {
        Ok(())
    }
    fn run(&self, link: &Arc<Link>) -> Result<(), Fault>;
}
pub struct SystemAudio;
impl Audio for SystemAudio {
    #[cfg(target_os = "macos")]
    fn undecided(&self) -> bool {
        crate::apple::asks_microphone()
    }
    #[cfg(target_os = "macos")]
    fn allow(&self) -> Result<(), Fault> {
        crate::apple::ask_microphone()
    }
    fn run(&self, link: &Arc<Link>) -> Result<(), Fault> {
        platform::run(link)
    }
}
/// The most samples that wait to be heard: a minute. Speech is made faster than
/// it is spoken.
pub(super) const LONGEST: usize = 24000 * 60;
/// A single device epoch. Capture and render are mono, 24 kHz. A stopped
/// port never becomes active again, including after unmute.
pub struct Link {
    owner: Arc<Control>,
    stop: AtomicBool,
    output: Mutex<Output>,
    input: Input,
}
impl Link {
    pub fn capture(&self, pcm: &[i16; 480]) -> bool {
        let peak = pcm
            .iter()
            .map(|x| x.unsigned_abs())
            .max()
            .unwrap_or_default();
        let bytes = pcm.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.active()
            && self
                .input
                .try_send(Ok(Frame {
                    bytes,
                    peak: (f32::from(peak) / 32768.).sqrt(),
                }))
                .is_ok()
    }
    pub fn render(&self, pcm: &mut [f32]) -> usize {
        pcm.fill(0.);
        let Ok(mut out) = self.output.try_lock() else {
            return 0;
        };
        let n = out.take(pcm);
        out.played += n;
        n
    }
    pub fn active(&self) -> bool {
        !self.stop.load(Ordering::Acquire) && !self.owner.stopped() && !self.input.is_closed()
    }
}
pub(super) struct Device {
    pub input: mpsc::Receiver<Result<Frame, Fault>>,
    owner: Arc<Control>,
    link: Option<Arc<Link>>,
    last: Instant,
    meter: Instant,
    received: bool,
}
impl Drop for Device {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Device {
    pub fn new(owner: Arc<Control>) -> Self {
        Self {
            input: mpsc::channel(1).1,
            owner,
            link: None,
            last: Instant::now(),
            meter: Instant::now(),
            received: false,
        }
    }
    pub fn start(&mut self, audio: Arc<dyn Audio>) -> Result<(), Failure> {
        self.stop();
        // Two seconds, for a computer that is busy.
        let (input, rx) = mpsc::channel(100);
        self.input = rx;
        self.last = Instant::now();
        self.received = false;
        let link = Arc::new(Link {
            owner: self.owner.clone(),
            stop: AtomicBool::new(false),
            output: Mutex::default(),
            input,
        });
        self.link = Some(link.clone());
        std::thread::Builder::new()
            .name("live-audio".into())
            .spawn(move || {
                if let Err(fault) = audio.run(&link) {
                    let _ = link.input.try_send(Err(fault));
                    link.stop.store(true, Ordering::Release);
                }
            })
            .map_err(|_| Failure::Device(Fault::NoMicrophone))?;
        Ok(())
    }
    pub fn stop(&mut self) {
        if let Some(link) = self.link.take() {
            link.stop.store(true, Ordering::Release);
        }
    }
    pub fn check(&self) -> Result<(), Failure> {
        if self.link.as_ref().is_none_or(|l| !l.active())
            || self.last.elapsed() > Duration::from_secs(if self.received { 2 } else { 30 })
        {
            return Err(Failure::Device(Fault::DeviceLost));
        }
        Ok(())
    }
    pub fn meter_due(&mut self) -> bool {
        self.last = Instant::now();
        let due = !self.received || self.meter.elapsed() >= Duration::from_millis(75);
        self.received = true;
        if due {
            self.meter = self.last
        }
        due
    }
    pub fn empty(&self) -> bool {
        self.link.as_ref().is_none_or(|l| {
            l.output
                .lock()
                .is_ok_and(|o| o.queue.is_empty() && o.played == o.submitted)
        })
    }
    pub fn interrupt(&self) -> usize {
        let Some(mut out) = self.link.as_ref().and_then(|l| l.output.lock().ok()) else {
            return 0;
        };
        let ms = out.played / 24;
        out.generation += 1;
        out.queue.clear();
        out.played = 0;
        out.submitted = 0;
        ms
    }
    pub fn enqueue(&self, data: &[u8]) -> Result<(), Failure> {
        let mut out = self
            .link
            .as_ref()
            .and_then(|l| l.output.lock().ok())
            .ok_or(Failure::Stopped)?;
        if !data.len().is_multiple_of(2) || out.queue.len() + data.len() / 2 > LONGEST {
            return Err(Failure::Protocol);
        }
        out.queue.extend(
            data.as_chunks::<2>()
                .0
                .iter()
                .map(|p| i16::from_le_bytes([p[0], p[1]])),
        );
        Ok(())
    }
}

// Sample positions span device packets. Average when reducing the rate and
// repeat at fractional boundaries for low-rate communication devices.
struct Encoder {
    rate: f64,
    phase: f64,
    sum: f32,
    count: u32,
    peak: f32,
    bytes: Vec<u8>,
}
impl Encoder {
    fn new(rate: f64) -> Self {
        Self {
            rate,
            phase: 0.,
            sum: 0.,
            count: 0,
            peak: 0.,
            bytes: Vec::with_capacity(960),
        }
    }
    fn push(&mut self, src: &[f32], input: &Input) {
        for &x in src {
            self.sum += x;
            self.count += 1;
            self.phase += 24000.;
            if self.phase < self.rate {
                continue;
            }
            let value = (self.sum / self.count as f32).clamp(-1., 1.);
            self.count = 0;
            self.sum = 0.;
            while self.phase >= self.rate {
                self.phase -= self.rate;
                self.peak = self.peak.max(value.abs());
                self.bytes
                    .extend_from_slice(&((value * 32767.) as i16).to_le_bytes());
                if self.bytes.len() == 960 {
                    let bytes = std::mem::replace(&mut self.bytes, Vec::with_capacity(960));
                    let _ = input.try_send(Ok(Frame {
                        bytes,
                        peak: self.peak.sqrt(),
                    }));
                    self.peak = 0.;
                }
            }
        }
    }
}

/// How many quiet frames end the speech. Fewer lie between two words.
const PAUSE: u8 = 12;

/// Low latency hints only. The remote turn detector still owns commitment.
/// Peaks are square-root scaled. Track the room while quiet. A click is shorter
/// than three frames of 20 ms. While Zephium speaks, what is left of its own
/// voice in the microphone must not count: it takes a voice above that.
pub(super) struct Speech {
    floor: f32,
    echo: f32,
    active: bool,
    quiet: u8,
    loud: u8,
}
impl Default for Speech {
    fn default() -> Self {
        Self {
            floor: 0.,
            // Taken as loud until it was heard.
            echo: 0.19,
            active: false,
            quiet: 0,
            loud: 0,
        }
    }
}
impl Speech {
    pub fn talking(&self) -> bool {
        self.active
    }
    pub fn observe(&mut self, peak: f32, over: bool) -> Option<bool> {
        if !self.active {
            let least = if over {
                (self.echo * 1.6).clamp(0.18, 0.5)
            } else {
                (self.floor * 1.8).clamp(0.13, 0.42)
            };
            if peak < least {
                self.loud = 0;
                if over {
                    let rate = if peak > self.echo { 0.1 } else { 0.01 };
                    self.echo += (peak - self.echo) * rate;
                } else {
                    self.floor += (peak - self.floor) * 0.04;
                }
                return None;
            }
            self.loud += 1;
            if self.loud < 3 {
                return None;
            }
            self.loud = 0;
            self.active = true;
            self.quiet = 0;
            return Some(true);
        }
        if peak > (self.floor * 1.25).max(0.085) {
            self.quiet = 0;
        } else {
            self.quiet += 1;
            if self.quiet == PAUSE {
                self.active = false;
                return Some(false);
            }
        }
        None
    }
}

/// Keeps Zephium's own voice from the service while it speaks, which would
/// take it for the person and answer itself. The start of what they say into it
/// is kept and handed on once it is known to be theirs.
#[derive(Default)]
pub(super) struct Gate {
    before: VecDeque<Vec<u8>>,
    until: Option<Instant>,
}
impl Gate {
    /// How long a room goes on sounding.
    const TAIL: Duration = Duration::from_millis(300);
    /// A third of a second.
    const KEPT: usize = 16;

    pub fn over(&mut self, playing: bool) -> bool {
        let now = Instant::now();
        if playing {
            self.until = Some(now + Self::TAIL);
        }
        self.until.is_some_and(|until| now < until)
    }
    /// What the service may hear of this frame.
    pub fn pass(&mut self, frame: Vec<u8>, over: bool, talking: bool) -> Vec<u8> {
        if over && !talking {
            let silent = vec![0; frame.len()];
            if self.before.len() == Self::KEPT {
                self.before.pop_front();
            }
            self.before.push_back(frame);
            return silent;
        }
        if !talking {
            self.before.clear();
            return frame;
        }
        let mut all: Vec<u8> = self.before.drain(..).flatten().collect();
        all.extend(frame);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_edges_reject_room_noise_and_single_gaps() {
        let mut speech = Speech::default();
        for _ in 0..50 {
            assert_eq!(speech.observe(0.06, false), None)
        }
        for level in [0.6, 0.6, 0.] {
            assert_eq!(speech.observe(level, false), None, "a click")
        }
        for level in [0.2, 0.2, 0.2, 0.2] {
            assert_eq!(speech.observe(level, true), None, "its own voice")
        }
        for level in [0.45, 0.45] {
            assert_eq!(speech.observe(level, true), None)
        }
        assert_eq!(speech.observe(0.45, true), Some(true));
        for level in [0., 0., 0.4].into_iter().chain([0.; PAUSE as usize - 1]) {
            assert_eq!(speech.observe(level, false), None)
        }
        assert_eq!(speech.observe(0., false), Some(false));
        assert_eq!(speech.observe(0., false), None);
    }

    #[test]
    fn its_own_voice_is_silence_until_somebody_speaks_into_it() {
        let mut gate = Gate::default();
        assert!(!gate.over(false));
        assert_eq!(gate.pass(vec![1, 1], false, false), [1, 1]);
        assert!(gate.over(true) && gate.over(false), "the room still sounds");
        assert_eq!(gate.pass(vec![2, 2], true, false), [0, 0]);
        assert_eq!(gate.pass(vec![3, 3], true, true), [2, 2, 3, 3]);
        assert_eq!(gate.pass(vec![4, 4], true, true), [4, 4]);
    }

    #[test]
    fn interruption_discards_unplayed_samples_and_stopping_revokes_capture() {
        let mut device = Device::new(Arc::default());
        let (input, _rx) = mpsc::channel(2);
        let port = Arc::new(Link {
            owner: device.owner.clone(),
            stop: AtomicBool::new(false),
            output: Mutex::default(),
            input,
        });
        device.link = Some(port.clone());
        assert_eq!(device.enqueue(&[1]), Err(Failure::Protocol));
        device.enqueue(&[1; 1920]).unwrap();
        let mut frame = [0.; 480];
        assert_eq!(port.render(&mut frame), 480);
        assert_eq!(device.interrupt(), 20);
        assert_eq!(port.render(&mut frame), 0);
        assert_eq!(frame, [0.; 480]);
        assert!(port.capture(&[1; 480]));
        device.stop();
        assert!(!port.capture(&[1; 480]));
    }
}
