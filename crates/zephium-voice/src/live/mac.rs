use super::*;
use crate::Trouble;
use block2::RcBlock;
use objc2::AnyThread;
use objc2_avf_audio::{
    AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioPlayerNode,
    AVAudioPlayerNodeCompletionCallbackType as Completion, AVAudioTime,
    AVAudioVoiceProcessingOtherAudioDuckingConfiguration,
    AVAudioVoiceProcessingOtherAudioDuckingLevel,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSError, NSNotification, NSNotificationCenter, NSString,
};
use std::ptr::NonNull;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::NSObjectProtocol;

type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;
/// Keep listening through permission prompts, mute and reconnect gaps.
pub(in crate::live) struct Observers {
    sleep: Token,
    leave: Token,
    lock: Token,
}
impl Observers {
    pub(in crate::live) fn new(owner: Arc<Control>) -> Self {
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let distributed = NSDistributedNotificationCenter::defaultCenter();
        let stop = RcBlock::new(move |_: NonNull<NSNotification>| owner.signal(Stop::Interrupt));
        // SAFETY: the block captures only the thread-safe cancellation signal.
        unsafe {
            let observe = |center: &NSNotificationCenter, name: &NSString| {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &stop)
            };
            Self {
                sleep: observe(&workspace, NSWorkspaceWillSleepNotification),
                leave: observe(&workspace, NSWorkspaceSessionDidResignActiveNotification),
                lock: observe(
                    &distributed,
                    &NSString::from_str("com.apple.screenIsLocked"),
                ),
            }
        }
    }
}
impl Drop for Observers {
    fn drop(&mut self) {
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: remove each retained observer from its registering center.
        unsafe {
            workspace.removeObserver((*self.sleep).as_ref());
            workspace.removeObserver((*self.leave).as_ref());
            NSDistributedNotificationCenter::defaultCenter().removeObserver((*self.lock).as_ref());
        }
    }
}
pub(super) fn run(link: &Arc<Link>) -> Result<(), Fault> {
    crate::apple::ask_microphone()?;
    // The pool lets go of the first engine's devices before the second.
    let clean = autoreleasepool(|_| open(link, true));
    if !matches!(clean, Err(Fault::NoMicrophone | Fault::NotStarted)) || !link.active() {
        return clean;
    }
    // Some devices cannot take our own voice out. The gate does without.
    // What the first try made of the devices takes a moment to be gone.
    std::thread::sleep(Duration::from_millis(400));
    autoreleasepool(|_| open(link, false))
}

fn failed(trouble: Trouble, error: &NSError) -> Fault {
    crate::report(trouble, error.code() as i64);
    Fault::NotStarted
}

fn open(link: &Arc<Link>, cancel: bool) -> Result<(), Fault> {
    if !link.active() {
        return Ok(());
    }
    // SAFETY: input and playback share a single voice-processing graph. The
    // engine owns its attached nodes and copies the blocks. No Objective-C
    // objects are transferred between the network and device threads.
    unsafe {
        let engine = AVAudioEngine::new();
        let input = engine.inputNode();
        if cancel {
            input
                .setVoiceProcessingEnabled_error(true)
                .map_err(|error| failed(Trouble::Processing, &error))?;
            // Music goes on, only a little lower.
            if objc2::available!(macos = 14.0) {
                input.setVoiceProcessingOtherAudioDuckingConfiguration(
                    AVAudioVoiceProcessingOtherAudioDuckingConfiguration {
                        enableAdvancedDucking: true.into(),
                        duckingLevel: AVAudioVoiceProcessingOtherAudioDuckingLevel::Min,
                    },
                );
            }
        }
        let format = input.outputFormatForBus(0);
        let rate = format.sampleRate();
        if !(8000.0..=192000.0).contains(&rate) || format.channelCount() == 0 {
            crate::report(Trouble::Input, format.channelCount().into());
            return Err(Fault::NoMicrophone);
        }
        // Voice processing puts its result into the first channel. The others
        // are not for listening.
        let channels = if cancel { 1 } else { usize::MAX };
        let encoder = Mutex::new((Encoder::new(rate), Vec::new()));
        let capture = link.clone();
        let tap = RcBlock::new(
            move |buf: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
                if capture.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(mut state) = encoder.try_lock() {
                    let (encode, samples) = &mut *state;
                    crate::apple::mono(buf.as_ref(), channels, samples);
                    encode.push(samples, &capture.input);
                }
            },
        );
        let player = AVAudioPlayerNode::new();
        let mono = AVAudioFormat::initStandardFormatWithSampleRate_channels(
            AVAudioFormat::alloc(),
            24000.,
            1,
        )
        .ok_or(Fault::Playback)?;
        engine.attachNode(&player);
        engine.connect_to_format(&player, &engine.mainMixerNode(), Some(&mono));
        if cancel {
            // Voice processing starts only when what is played has the rate of
            // what is heard. The mixer would take the speakers' rate.
            let speakers = engine.outputNode().outputFormatForBus(0).channelCount();
            let played = AVAudioFormat::initStandardFormatWithSampleRate_channels(
                AVAudioFormat::alloc(),
                rate,
                speakers.clamp(1, 2),
            )
            .ok_or(Fault::Playback)?;
            engine.connect_to_format(&engine.mainMixerNode(), &engine.outputNode(), Some(&played));
        }
        input.installTapOnBus_bufferSize_format_block(0, 480, Some(&format), RcBlock::as_ptr(&tap));
        // Teardown runs on this worker, not in the notification.
        let center = NSNotificationCenter::defaultCenter();
        let changed = link.clone();
        let lost = RcBlock::new(move |_: NonNull<NSNotification>| changed.moved());
        let token = center.addObserverForName_object_queue_usingBlock(
            Some(objc2_avf_audio::AVAudioEngineConfigurationChangeNotification),
            Some(&engine),
            None,
            &lost,
        );
        let result = (|| {
            if !link.active() {
                return Ok(());
            }
            engine.prepare();
            engine
                .startAndReturnError()
                .map_err(|error| failed(Trouble::Engine, &error))?;
            let mut generation = 0;
            while link.active() {
                if !engine.isRunning() {
                    link.moved();
                    break;
                }
                let mut out = link.output.lock().map_err(|_| Fault::Playback)?;
                if generation != out.generation {
                    generation = out.generation;
                    drop(out);
                    player.stop();
                    continue;
                }
                if out.queue.is_empty() || out.submitted - out.played >= 2400 {
                    drop(out);
                    std::thread::sleep(Duration::from_millis(6));
                    continue;
                }
                let count = out.queue.len().min(480);
                let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
                    AVAudioPCMBuffer::alloc(),
                    &mono,
                    count as u32,
                )
                .ok_or(Fault::Playback)?;
                buffer.setFrameLength(count as u32);
                let data = buffer.floatChannelData();
                if data.is_null() {
                    return Err(Fault::Playback);
                }
                out.take(std::slice::from_raw_parts_mut((*data).as_ptr(), count));
                drop(out);
                let completed = link.clone();
                let done = RcBlock::new(move |_: Completion| {
                    if let Ok(mut output) = completed.output.lock()
                        && output.generation == generation
                    {
                        output.played += count;
                    }
                });
                player.scheduleBuffer_completionCallbackType_completionHandler(
                    &buffer,
                    Completion::DataPlayedBack,
                    RcBlock::as_ptr(&done),
                );
                if !player.isPlaying() {
                    player.play()
                }
            }
            Ok(())
        })();
        center.removeObserver((*token).as_ref());
        input.removeTapOnBus(0);
        engine.stop();
        player.stop();
        result
    }
}
