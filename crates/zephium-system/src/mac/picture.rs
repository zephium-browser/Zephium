//! Pictures made small, or kept as another kind of file, by the system's own
//! reader. It never holds the whole of one it only makes small.

use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_graphics::CGImage;

type Ref = *mut std::ffi::c_void;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static CFString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static CFString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static CFString;
    static kCGImageSourceShouldCache: &'static CFString;
    fn CGImageSourceCreateWithData(data: &CFData, options: *const CFDictionary) -> Ref;
    fn CGImageSourceCreateImageAtIndex(
        source: Ref,
        at: usize,
        options: *const CFDictionary,
    ) -> *mut CGImage;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: Ref,
        at: usize,
        options: *const CFDictionary,
    ) -> *mut CGImage;
    fn CGImageDestinationCreateWithData(
        data: &CFMutableData,
        kind: &CFString,
        many: usize,
        options: *const CFDictionary,
    ) -> Ref;
    fn CGImageDestinationAddImage(into: Ref, image: &CGImage, options: *const CFDictionary);
    fn CGImageDestinationFinalize(into: Ref) -> bool;
    fn CFRelease(what: Ref);
}

/// Something the system made for us, given back once.
struct Own(Ref);

impl Own {
    fn new(made: Ref) -> Option<Self> {
        (!made.is_null()).then_some(Self(made))
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        // SAFETY: made by a call that hands it over, and released once.
        unsafe { CFRelease(self.0) }
    }
}

/// A picture as a file every app reads, no side longer than `side`, and how
/// large it was.
pub fn convert(bytes: &[u8], side: Option<u32>) -> Option<(Vec<u8>, [u32; 2])> {
    objc2::rc::autoreleasepool(|_| {
        let data = CFData::from_bytes(bytes);
        let yes: &CFType = CFBoolean::new(true).as_ref();
        let no: &CFType = CFBoolean::new(false).as_ref();
        // SAFETY: the system's own constants; every argument lives through its
        // call, and what is made is released by the one that owns it.
        unsafe {
            let source = Own::new(CGImageSourceCreateWithData(&data, ptr::null()))?;
            let plain = CFDictionary::from_slices(&[kCGImageSourceShouldCache], &[no]);
            let whole = CGImageSourceCreateImageAtIndex(source.0, 0, plain.as_opaque());
            // Nothing of it is read before it is drawn.
            let whole = CFRetained::from_raw(NonNull::new(whole)?);
            let sides = [
                CGImage::width(Some(&whole)) as u32,
                CGImage::height(Some(&whole)) as u32,
            ];
            let image = match side.filter(|side| sides.iter().any(|own| own > side)) {
                None => whole,
                Some(side) => {
                    drop(whole);
                    let side = CFNumber::new_i64(i64::from(side));
                    let how = CFDictionary::from_slices(
                        &[
                            kCGImageSourceCreateThumbnailFromImageAlways,
                            kCGImageSourceCreateThumbnailWithTransform,
                            kCGImageSourceThumbnailMaxPixelSize,
                            kCGImageSourceShouldCache,
                        ],
                        &[yes, yes, side.as_ref(), no],
                    );
                    let small = CGImageSourceCreateThumbnailAtIndex(source.0, 0, how.as_opaque());
                    CFRetained::from_raw(NonNull::new(small)?)
                }
            };
            let out = CFMutableData::new(None, 0)?;
            let kind = CFString::from_static_str("public.png");
            let into = CGImageDestinationCreateWithData(&out, &kind, 1, ptr::null());
            let into = Own::new(into)?;
            CGImageDestinationAddImage(into.0, &image, ptr::null());
            CGImageDestinationFinalize(into.0).then(|| (out.to_vec(), sides))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::convert;

    /// A picture as apps put it on the pasteboard, every point written out.
    fn loose(wide: u32, high: u32) -> Vec<u8> {
        let row = (wide * 3).next_multiple_of(4);
        let size = row * high;
        let mut file = b"BM".to_vec();
        for number in [
            54 + size,
            0,
            54,
            40,
            wide,
            high,
            1 | (24 << 16),
            0,
            size,
            0,
            0,
            0,
            0,
        ] {
            file.extend_from_slice(&number.to_le_bytes());
        }
        file.resize((54 + size) as usize, 120);
        file
    }

    #[test]
    fn a_picture_is_made_small_and_packed() {
        let (small, sides) = convert(&loose(600, 300), Some(100)).unwrap();
        assert_eq!(sides, [600, 300]);
        let (_, own) = convert(&small, None).unwrap();
        assert_eq!(own, [100, 50]);
        assert!(convert(b"no picture", Some(100)).is_none());
    }
}
