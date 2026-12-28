//! The words in a picture, read by the system, where it has a reader for one
//! of the person's languages. It is only called by a helper.

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// `None` if the picture can't be read; empty if nothing is written in it.
pub fn words(picture: &[u8]) -> Option<String> {
    // The reader answers on another thread, so this one must not be the only
    // one COM may call. The helper is gone soon, and COM with it.
    // SAFETY: no reserved pointer; a refusal leaves the thread as it is.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let reader = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let longest = OcrEngine::MaxImageDimension().ok()?;
    let (points, [wide, high], _) = super::picture::points(picture, longest)?;
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&points).ok()?;
    let points = writer.DetachBuffer().ok()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &points,
        BitmapPixelFormat::Bgra8,
        i32::try_from(wide).ok()?,
        i32::try_from(high).ok()?,
    )
    .ok()?;
    let found = reader.RecognizeAsync(&bitmap).ok()?.get().ok()?;
    let mut lines: Vec<(f32, String)> = found
        .Lines()
        .ok()?
        .into_iter()
        .filter_map(|line| {
            let words = line.Words().ok()?.into_iter();
            let top = words
                .filter_map(|word| word.BoundingRect().ok())
                .fold(f32::MAX, |top, at| top.min(at.Y));
            Some((top, line.Text().ok()?.to_string()))
        })
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lines: Vec<_> = lines.into_iter().map(|(_, line)| line).collect();
    Some(lines.join("\n"))
}
