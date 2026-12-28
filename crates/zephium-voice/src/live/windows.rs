use super::*;
use crate::wasapi::{drain, fault, Com};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

fn client(device: &IMMDevice) -> Result<IAudioClient2, Fault> {
    let format = WAVEFORMATEX {
        wFormatTag: 3,
        nChannels: 1,
        nSamplesPerSec: 24000,
        nAvgBytesPerSec: 96000,
        nBlockAlign: 4,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    let props = AudioClientProperties {
        cbSize: std::mem::size_of::<AudioClientProperties>() as u32,
        eCategory: AudioCategory_Communications,
        ..Default::default()
    };
    // SAFETY: the formats and properties live through the synchronous calls.
    unsafe {
        let client: IAudioClient2 = device.Activate(CLSCTX_ALL, None).map_err(fault)?;
        client.SetClientProperties(&props).map_err(fault)?;
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                600000,
                0,
                &format,
                None,
            )
            .map_err(fault)?;
        Ok(client)
    }
}

fn endpoint_id(device: &IMMDevice) -> Result<String, Fault> {
    // SAFETY: GetId allocates a terminated string. Copy it before freeing it.
    unsafe {
        let id = device.GetId().map_err(fault)?;
        let name = id.to_string();
        CoTaskMemFree(Some(id.0.cast()));
        name.map_err(|_| Fault::DeviceLost)
    }
}

pub(super) fn run(link: &Arc<Link>) -> Result<(), Fault> {
    let _com = Com::enter()?;
    // SAFETY: all interfaces are created and released on this COM worker.
    // Require an echo-cancelled communications endpoint and explicitly pair
    // its reference with this render device.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(fault)?;
        let mic = devices
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .map_err(fault)?;
        let speaker = devices
            .GetDefaultAudioEndpoint(eRender, eCommunications)
            .map_err(|_| Fault::Playback)?;
        let chosen = (endpoint_id(&mic)?, endpoint_id(&speaker)?);
        let mut checked = Instant::now();
        let input = client(&mic)?;
        let output = client(&speaker)?;
        let capture: IAudioCaptureClient = input.GetService().map_err(fault)?;
        let render: IAudioRenderClient = output.GetService().map_err(fault)?;
        let aec: IAcousticEchoCancellationControl =
            input.GetService().map_err(|_| Fault::Unsupported)?;
        let id = speaker.GetId().map_err(fault)?;
        let set = aec.SetEchoCancellationRenderEndpoint(id);
        CoTaskMemFree(Some(id.0.cast()));
        set.map_err(fault)?;
        if !link.active() {
            return Ok(());
        }
        let capacity = output.GetBufferSize().map_err(fault)?;
        let mut generation = 0;
        let mut encoder = Encoder::new(24000.);
        let mut scratch = Vec::new();
        output.Start().map_err(fault)?;
        input.Start().map_err(fault)?;
        while link.active() {
            if checked.elapsed() >= Duration::from_millis(250) {
                checked = Instant::now();
                let now = |flow| {
                    devices
                        .GetDefaultAudioEndpoint(flow, eCommunications)
                        .map_err(fault)
                        .and_then(|d| endpoint_id(&d))
                };
                if (now(eCapture)?, now(eRender)?) != chosen {
                    return Err(Fault::DeviceLost);
                }
            }
            if !drain(
                &capture,
                |samples| encoder.push(samples, &link.input),
                &mut scratch,
            ) {
                return Err(Fault::DeviceLost);
            }
            let mut out = link.output.lock().map_err(|_| Fault::Playback)?;
            if generation != out.generation {
                output.Stop().map_err(fault)?;
                output.Reset().map_err(fault)?;
                output.Start().map_err(fault)?;
                generation = out.generation;
            }
            let padding = output.GetCurrentPadding().map_err(fault)?;
            out.played = out.submitted.saturating_sub(padding as usize);
            let count = out
                .queue
                .len()
                .min(capacity.min(720).saturating_sub(padding) as usize);
            if count > 0 {
                let ptr = render.GetBuffer(count as u32).map_err(fault)?;
                // The initialized stream is mono f32. Release exactly the frames obtained.
                out.take(std::slice::from_raw_parts_mut(ptr.cast::<f32>(), count));
                render.ReleaseBuffer(count as u32, 0).map_err(fault)?;
            }
            drop(out);
            std::thread::sleep(Duration::from_millis(6));
        }
        let _ = input.Stop();
        let _ = output.Stop();
    }
    Ok(())
}
