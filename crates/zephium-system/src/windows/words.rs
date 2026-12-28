//! The words in a picture, read by the system, where it has a reader for one
//! of the person's languages. It is only called by a helper.

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::lines::{in_order, Line};

/// `None` if the picture can't be read; empty if nothing is written in it.
pub fn words(picture: &[u8], _: [u32; 2]) -> Option<String> {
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
    let mut lines = Vec::new();
    for line in found.Lines().ok()? {
        // It makes one line of what stands on one height, also across columns.
        let mut open: Option<Line> = None;
        for word in line.Words().ok()? {
            let (Ok(at), Ok(words)) = (word.BoundingRect(), word.Text()) else {
                continue;
            };
            let (right, bottom) = (at.X + at.Width, at.Y + at.Height);
            match &mut open {
                Some(line) if at.X - line.right < (line.bottom - line.top) * 1.5 => {
                    line.words.push(' ');
                    line.words.push_str(&words.to_string());
                    line.right = line.right.max(right);
                    line.top = line.top.min(at.Y);
                    line.bottom = line.bottom.max(bottom);
                }
                _ => lines.extend(open.replace(Line {
                    left: at.X,
                    top: at.Y,
                    right,
                    bottom,
                    words: words.to_string(),
                })),
            }
        }
        lines.extend(open);
    }
    Some(in_order(lines))
}
