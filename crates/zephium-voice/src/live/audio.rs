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
    /// The peaks that may still be heard in the room.
    peaks: VecDeque<(Instant, f32)>,
}
/// What was not heard yet when somebody spoke into it.
#[derive(Default)]
pub(super) struct Cut {
    rest: VecDeque<i16>,
    played: usize,
}
impl Cut {
    pub fn ms(&self) -> usize {
        self.played / 24
    }
    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }
}
impl Output {
    fn take(&mut self, out: &mut [f32]) -> usize {
        let count = out.len().min(self.queue.len());
        for (dst, sample) in out.iter_mut().zip(self.queue.drain(..count)) {
            *dst = f32::from(sample) / 32768.;
        }
        self.submitted += count;
        let peak = out[..count].iter().fold(0_f32, |m, x| m.max(x.abs()));
        self.level();
        if count > 0 {
            self.peaks.push_back((Instant::now(), peak.sqrt()));
        }
        count
    }
    fn level(&mut self) -> f32 {
        while self
            .peaks
            .front()
            .is_some_and(|(at, _)| at.elapsed() > Gate::TAIL)
        {
            self.peaks.pop_front();
        }
        self.peaks.iter().fold(0., |m, (_, peak)| m.max(*peak))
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
/// Says without words that something was done: two soft notes up. One low note
/// when it couldn't be.
pub(super) fn sign(well: bool) -> Vec<u8> {
    let notes: &[f32] = if well { &[587.33, 880.] } else { &[311.13] };
    let long = 24000 * 11 / 100;
    let note = |pitch: f32| {
        (0..long).flat_map(move |i| {
            let at = i as f32 / long as f32;
            let swell = (at * 12.).min(1.) * (1. - at).powi(2);
            let wave = (i as f32 / 24000. * pitch * std::f32::consts::TAU).sin();
            ((wave * swell * 0.09 * 32767.) as i16).to_le_bytes()
        })
    };
    notes.iter().flat_map(|&pitch| note(pitch)).collect()
}
/// A single device epoch. Capture and render are mono, 24 kHz. A stopped
/// port never becomes active again, including after unmute.
pub struct Link {
    owner: Arc<Control>,
    stop: AtomicBool,
    /// The speakers or the microphone are others now.
    moved: AtomicBool,
    output: Mutex<Output>,
    input: Input,
}
impl Link {
    /// Ends this epoch. The conversation goes on with the device now in use.
    pub fn moved(&self) {
        self.moved.store(true, Ordering::Release);
        self.stop.store(true, Ordering::Release);
    }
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
    began: Instant,
    moves: u8,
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
            began: Instant::now(),
            moves: 0,
        }
    }
    pub fn start(&mut self, audio: Arc<dyn Audio>) -> Result<(), Failure> {
        self.moves = 0;
        self.open(audio, Output::default())
    }
    /// Goes on with other speakers or another microphone, and with what is
    /// still to be said. True once it did.
    pub fn follow(&mut self, audio: Arc<dyn Audio>) -> Result<bool, Failure> {
        let Some(link) = self.link.as_ref() else {
            return Ok(false);
        };
        if !link.moved.load(Ordering::Acquire) || self.began.elapsed() < Self::SETTLE {
            return Ok(false);
        }
        if self.began.elapsed() > Duration::from_secs(10) {
            self.moves = 0;
        }
        self.moves += 1;
        if self.moves > 8 {
            return Err(Failure::Device(Fault::DeviceLost));
        }
        let mut output = std::mem::take(&mut *link.output.lock().map_err(|_| Failure::Stopped)?);
        output.submitted = output.played;
        output.peaks.clear();
        self.open(audio, output)?;
        Ok(true)
    }
    /// Headphones that connect need a moment.
    const SETTLE: Duration = Duration::from_millis(400);
    fn open(&mut self, audio: Arc<dyn Audio>, output: Output) -> Result<(), Failure> {
        self.stop();
        // Two seconds, for a computer that is busy.
        let (input, rx) = mpsc::channel(100);
        self.input = rx;
        self.last = Instant::now();
        self.began = self.last;
        self.received = false;
        let following = self.moves > 0;
        let link = Arc::new(Link {
            owner: self.owner.clone(),
            stop: AtomicBool::new(false),
            moved: AtomicBool::new(false),
            output: Mutex::new(output),
            input,
        });
        self.link = Some(link.clone());
        std::thread::Builder::new()
            .name("live-audio".into())
            .spawn(move || {
                if let Err(fault) = audio.run(&link) {
                    if following && fault != Fault::MicrophoneDenied {
                        return link.moved();
                    }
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
        if self
            .link
            .as_ref()
            .is_some_and(|l| l.moved.load(Ordering::Acquire))
        {
            return Ok(());
        }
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
    /// How loud Zephium is in the room now.
    pub fn level(&self) -> f32 {
        let output = self.link.as_ref().and_then(|l| l.output.lock().ok());
        output.map_or(0., |mut o| o.level())
    }
    /// How loud what it says is at this moment.
    pub fn said(&self) -> f32 {
        let output = self.link.as_ref().and_then(|l| l.output.lock().ok());
        output.map_or(0., |o| {
            let now = o.peaks.iter().rev();
            now.take_while(|(at, _)| at.elapsed() < Duration::from_millis(75))
                .fold(0., |m, (_, peak)| m.max(*peak))
        })
    }
    pub fn interrupt(&self) -> Cut {
        let Some(mut out) = self.link.as_ref().and_then(|l| l.output.lock().ok()) else {
            return Cut::default();
        };
        let generation = out.generation + 1;
        let peaks = std::mem::take(&mut out.peaks);
        let old = std::mem::replace(
            &mut *out,
            Output {
                generation,
                peaks,
                ..Default::default()
            },
        );
        Cut {
            rest: old.queue,
            played: old.played,
        }
    }
    /// Says what an interruption cut that was none.
    pub fn resume(&self, cut: Cut) {
        if let Some(mut out) = self.link.as_ref().and_then(|l| l.output.lock().ok()) {
            out.queue = cut.rest;
            out.played = cut.played;
            out.submitted = cut.played;
        }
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
/// than three frames of 20 ms. While Zephium's own voice comes back into the
/// microphone it must not count: it takes a voice above what is played, times
/// the share of it that was seen to come back.
pub(super) struct Speech {
    floor: f32,
    share: f32,
    active: bool,
    quiet: u8,
    loud: u8,
}
impl Default for Speech {
    fn default() -> Self {
        Self {
            floor: 0.,
            // Taken as a lot until it was heard. Half of it, unscaled.
            share: 0.7,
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
    pub fn room(&self) -> f32 {
        self.floor
    }
    /// `over` is how loud its own voice is, if that may come back.
    pub fn observe(&mut self, peak: f32, over: Option<f32>) -> Option<bool> {
        if !self.active {
            let least = match over {
                Some(level) => (self.share * level * 1.25).clamp(0.15, 0.9),
                None => (self.floor * 1.8).clamp(0.13, 0.42),
            };
            if peak < least {
                self.loud = 0;
                match over {
                    Some(level) if level > Gate::HEARD => {
                        let now = peak / level;
                        // Slowly down: a pause is no better room.
                        let rate = if now > self.share { 0.5 } else { 0.004 };
                        self.share += (now - self.share) * rate;
                    }
                    Some(_) => {}
                    None => self.floor += (peak - self.floor) * 0.04,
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

/// Keeps Zephium's own voice from the service, which would take it for the
/// person and answer itself. That is the work of the system's echo canceller, or
/// of headphones. Whether one of them does it is measured and not assumed:
/// closed until Zephium was heard to speak without coming back, then open. The
/// start of what is said into a closed gate is kept, and handed on once it is
/// known to be a person's.
#[derive(Default)]
pub(super) struct Gate {
    before: VecDeque<Vec<u8>>,
    until: Option<Instant>,
    open: bool,
    /// Frames in a row in which Zephium sounded and nothing came back.
    clean: u32,
    failed: u32,
    spoken: Option<u32>,
    /// The loudest that is left of its own voice, forgotten slowly.
    rest: f32,
    /// Frames since something was louder than that.
    faint: u32,
    hush: bool,
}
impl Gate {
    /// How long its own voice may take to come back, over the air and through
    /// what the devices keep.
    const TAIL: Duration = Duration::from_millis(400);
    /// A third of a second.
    const KEPT: usize = 16;
    /// Loud enough for a microphone nearby.
    const HEARD: f32 = 0.4;
    /// Half a second of its own voice. More after each time it was wrong.
    const PROOF: u32 = 25;
    /// Under this the service hears no speech. Square-root scaled, as peaks are.
    const FAINT: f32 = 0.1;
    /// A person who speaks into an answer goes on for longer than an echo of
    /// what was just stopped, with the pause that ends it.
    const ECHO: u32 = PAUSE as u32 + 15;

    /// Whether its own voice may be in what the microphone hears now.
    pub fn over(&mut self, playing: bool) -> bool {
        let now = Instant::now();
        if playing {
            self.until = Some(now + Self::TAIL);
        }
        self.until.is_some_and(|until| now < until) && !self.open
    }
    /// Watches what comes back. `edge` is what the speech detector said.
    pub fn learn(&mut self, peak: f32, room: f32, level: f32, edge: Option<bool>) {
        let sounding = level > Self::HEARD;
        if self.open {
            match edge {
                Some(true) => self.spoken = sounding.then_some(0),
                Some(false) if self.spoken.take().is_some_and(|n| n < Self::ECHO) => {
                    self.open = false;
                    self.clean = 0;
                    self.failed = (self.failed + 1).min(5);
                }
                _ => {}
            }
            if let Some(n) = &mut self.spoken {
                *n += 1;
            }
        }
        // What is left is too faint for the detector here, not for others.
        let above = peak > self.rest * 1.5;
        self.faint = match (sounding, above) {
            (false, _) => Self::KEPT as u32,
            (_, true) => 0,
            _ => self.faint + 1,
        };
        self.hush = sounding && self.faint >= Self::KEPT as u32;
        if above && self.open {
            self.rest *= 1.002;
        } else if sounding && peak < Self::FAINT {
            self.rest = peak.max(self.rest * 0.998);
        }
        if !self.open && sounding {
            let faint = peak < Self::FAINT.max(room * 1.25);
            self.clean = if faint { self.clean + 1 } else { 0 };
            self.open = self.clean >= Self::PROOF << (2 * self.failed);
        }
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
            return if self.hush {
                vec![0; frame.len()]
            } else {
                frame
            };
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
            assert_eq!(speech.observe(0.06, None), None)
        }
        for level in [0.6, 0.6, 0.] {
            assert_eq!(speech.observe(level, None), None, "a click")
        }
        for level in [0.4; 20].into_iter().chain([0.15; 300]) {
            assert_eq!(speech.observe(level, Some(0.6)), None, "its own voice")
        }
        for level in [0.45, 0.45] {
            assert_eq!(speech.observe(level, Some(0.6)), None)
        }
        assert_eq!(speech.observe(0.45, Some(0.6)), Some(true));
        for level in [0., 0., 0.4].into_iter().chain([0.; PAUSE as usize - 1]) {
            assert_eq!(speech.observe(level, None), None)
        }
        assert_eq!(speech.observe(0., None), Some(false));
        assert_eq!(speech.observe(0., None), None);
    }

    #[test]
    fn what_is_left_of_its_own_voice_stays_here_but_a_soft_voice_passes() {
        let mut gate = Gate::default();
        for _ in 0..Gate::PROOF + 20 {
            gate.learn(0.05, 0.02, 0.6, None);
        }
        assert!(!gate.over(true));
        assert_eq!(gate.pass(vec![5, 5], false, false), [0, 0]);
        gate.learn(0.09, 0.02, 0.6, None);
        assert_eq!(gate.pass(vec![6, 6], false, false), [6, 6]);
        gate.learn(0.05, 0.02, 0.6, None);
        assert_eq!(gate.pass(vec![7, 7], false, false), [7, 7], "between words");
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
    fn the_gate_opens_where_nothing_comes_back_and_closes_where_it_does() {
        let mut gate = Gate::default();
        let play = |gate: &mut Gate, peak, frames| {
            for _ in 0..frames {
                gate.learn(peak, 0.05, 0.6, None);
            }
            !gate.over(true)
        };
        assert!(!play(&mut gate, 0.3, 200), "speakers and no canceller");
        assert!(!play(&mut gate, 0.05, Gate::PROOF - 1));
        assert!(play(&mut gate, 0.05, 1), "headphones");
        gate.learn(0.4, 0.05, 0.6, Some(true));
        assert!(play(&mut gate, 0.4, Gate::ECHO));
        gate.learn(0., 0.05, 0., Some(false));
        assert!(!gate.over(true), "a person");
        gate.learn(0.4, 0.05, 0.6, Some(true));
        gate.learn(0., 0.05, 0., Some(false));
        assert!(gate.over(true), "it stopped as soon as Zephium did");
        assert!(!play(&mut gate, 0.05, Gate::PROOF));
        assert!(play(&mut gate, 0.05, Gate::PROOF * 3));
    }

    #[test]
    fn interruption_discards_unplayed_samples_and_stopping_revokes_capture() {
        let mut device = Device::new(Arc::default());
        let (input, _rx) = mpsc::channel(2);
        let port = Arc::new(Link {
            owner: device.owner.clone(),
            stop: AtomicBool::new(false),
            moved: AtomicBool::new(false),
            output: Mutex::default(),
            input,
        });
        device.link = Some(port.clone());
        assert_eq!(device.enqueue(&[1]), Err(Failure::Protocol));
        device.enqueue(&[1; 1920]).unwrap();
        let mut frame = [0.; 480];
        assert_eq!(port.render(&mut frame), 480);
        let cut = device.interrupt();
        assert_eq!(cut.ms(), 20);
        assert_eq!(port.render(&mut frame), 0);
        assert_eq!(frame, [0.; 480]);
        device.resume(cut);
        assert_eq!(port.render(&mut frame), 480, "a cough costs no words");
        assert_eq!(device.interrupt().ms(), 40);
        assert!(port.capture(&[1; 480]));
        device.stop();
        assert!(!port.capture(&[1; 480]));
    }
}
