//! What a downloaded file looks like, as the system shows it everywhere else.
//! The system opens the file, in a process of its own; nothing here reads it.
use super::Library;
use std::path::Path;
use std::sync::Arc;
use zephium_core::downloads::{DownloadCall, DownloadCompletion, DownloadError, DownloadResponse};
use zephium_core::ports::engine::Engine;

/// More at once would only wait for the same disk.
static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Clone)]
pub enum Face {
    /// What is in the file: a photo, the first page, a frame.
    Picture(Arc<image::RgbaImage>),
    /// The icon of its kind.
    Icon(Arc<image::RgbaImage>),
    Unknown,
    /// It was moved, deleted or changed since.
    Gone,
}

impl Library {
    /// Asks where the file is and has the system draw it.
    /// Where a finished download lies, or what is to be said of it instead.
    pub(crate) fn place(
        &self,
        id: String,
    ) -> impl Future<Output = Result<std::path::PathBuf, Face>> + Send + 'static + use<> {
        let (native, partition) = (self.native.clone(), self.partition);
        async move {
            let (send, read) = tokio::sync::oneshot::channel();
            let asked = native
                .get()
                .and_then(|(engine, _)| engine.upgrade())
                .is_some_and(|engine| {
                    engine.download_call(
                        partition,
                        DownloadCall::Locate { id },
                        DownloadCompletion::new(move |answer| {
                            let _ = send.send(answer);
                        }),
                    )
                });
            if !asked {
                return Err(Face::Unknown);
            }
            match read.await {
                Ok(DownloadResponse::Located(path)) => Ok(path),
                Ok(DownloadResponse::Error {
                    error: DownloadError::MissingFile | DownloadError::ChangedFile,
                }) => Err(Face::Gone),
                _ => Err(Face::Unknown),
            }
        }
    }

    /// `side` is the longer side of its picture.
    pub(crate) fn face(
        &self,
        id: String,
        side: u32,
    ) -> impl Future<Output = Face> + Send + 'static + use<> {
        let place = self.place(id);
        async move {
            let Ok(_turn) = TURNS.acquire().await else {
                return Face::Unknown;
            };
            let path = match place.await {
                Ok(path) => path,
                Err(face) => return face,
            };
            tokio::task::spawn_blocking(move || draw(&path, side).unwrap_or(Face::Unknown))
                .await
                .unwrap_or(Face::Unknown)
        }
    }
}

fn fits(image: image::RgbaImage) -> Option<Arc<image::RgbaImage>> {
    let (w, h) = image.dimensions();
    (w > 0 && h > 0 && image.pixels().any(|p| p[3] > 0)).then(|| Arc::new(image))
}

#[cfg(target_os = "macos")]
pub(crate) fn draw(path: &Path, side: u32) -> Option<Face> {
    use block2::RcBlock;
    use objc2::rc::{autoreleasepool, Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, AnyThread};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError, NSSize, NSString, NSURL};
    use std::time::Duration;

    #[link(name = "QuickLookThumbnailing", kind = "framework")]
    unsafe extern "C" {}

    const ICON: usize = 1;
    const PICTURE: usize = 1 << 2;

    fn pixels(image: &NSImage) -> Option<image::RgbaImage> {
        // SAFETY: a null rectangle and no hints are allowed.
        let drawn = unsafe {
            image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)
        }?;
        let drawn = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &drawn);
        // SAFETY: no properties are given, so none can have the wrong type.
        let png = unsafe {
            drawn.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        let image = image::load_from_memory_with_format(&png.to_vec(), image::ImageFormat::Png);
        image.ok().map(|image| image.into_rgba8())
    }

    // The request takes a CGSize, which NSSize is.
    let path = path.to_str()?.to_owned();
    let (send, read) = std::sync::mpsc::sync_channel::<Option<Face>>(1);
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
        let side = NSSize::new(f64::from(side), f64::from(side));
        let done = RcBlock::new(move |found: *mut AnyObject, _: *mut NSError| {
            // SAFETY: the system gives a representation that is valid during
            // this call, or null.
            let face = unsafe { found.as_ref() }.and_then(|found| {
                let kind: isize = unsafe { msg_send![found, type] };
                let image: Option<Retained<NSImage>> = unsafe { msg_send![found, NSImage] };
                let image = fits(pixels(&*image?)?)?;
                Some(if kind == 0 {
                    Face::Icon(image)
                } else {
                    Face::Picture(image)
                })
            });
            let _ = send.try_send(face);
        });
        // SAFETY: both classes are in the framework linked above, and the
        // arguments have the types their methods declare.
        unsafe {
            let request: Allocated<AnyObject> =
                msg_send![class!(QLThumbnailGenerationRequest), alloc];
            let request: Retained<AnyObject> = msg_send![
                request,
                initWithFileAtURL: &*url,
                size: side,
                scale: 1f64,
                representationTypes: ICON | PICTURE
            ];
            let maker: Retained<AnyObject> =
                msg_send![class!(QLThumbnailGenerator), sharedGenerator];
            let _: () = msg_send![
                &*maker,
                generateBestRepresentationForRequest: &*request,
                completionHandler: &*done
            ];
        }
    });
    read.recv_timeout(Duration::from_secs(5)).ok().flatten()
}

#[cfg(target_os = "windows")]
pub(crate) fn draw(path: &Path, side: u32) -> Option<Face> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
    };

    /// The pixels of a bitmap the shell made, which is given back.
    fn pixels(bitmap: HBITMAP) -> Option<image::RgbaImage> {
        let mut about = BITMAP::default();
        // SAFETY: the bitmap is valid until it is deleted below, and the
        // buffers have the sizes given with them.
        let (read, about, mut pixels) = unsafe {
            GetObjectW(
                bitmap.into(),
                std::mem::size_of::<BITMAP>() as i32,
                Some((&raw mut about).cast()),
            );
            let (w, h) = (about.bmWidth, about.bmHeight.abs());
            if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
                let _ = DeleteObject(bitmap.into());
                return None;
            }
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let mut form = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // Negative: the first line is the top one.
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(None);
            let read = GetDIBits(
                screen,
                bitmap,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut form,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            let _ = DeleteObject(bitmap.into());
            (read == h, (w as u32, h as u32), pixels)
        };
        if !read {
            return None;
        }
        // A photo can come without any alpha: it is all there then.
        let whole = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            if whole {
                pixel[3] = 255;
            } else if pixel[3] > 0 {
                let alpha = u32::from(pixel[3]);
                for c in &mut pixel[..3] {
                    *c = (u32::from(*c) * 255 / alpha).min(255) as u8;
                }
            }
        }
        image::RgbaImage::from_raw(about.0, about.1, pixels)
    }

    let name = path.to_str()?;
    let name = HSTRING::from(name.strip_prefix(r"\\?\").unwrap_or(name));
    let side = SIZE {
        cx: side as i32,
        cy: side as i32,
    };
    // SAFETY: every interface made here is dropped before the apartment that
    // was entered is left, and a bitmap handed out is given back once.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let made: windows::core::Result<IShellItemImageFactory> =
            SHCreateItemFromParsingName(&name, None);
        let face = made.ok().and_then(|made| {
            let picture = made.GetImage(side, SIIGBF_THUMBNAILONLY).ok();
            if let Some(image) = picture.and_then(pixels).and_then(fits) {
                return Some(Face::Picture(image));
            }
            let icon = made.GetImage(side, SIIGBF_ICONONLY).ok()?;
            Some(Face::Icon(fits(pixels(icon)?)?))
        });
        if entered {
            CoUninitialize();
        }
        face
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn draw(_: &Path) -> Option<Face> {
    None
}
