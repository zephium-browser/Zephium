//! Pictures made small, or kept as another kind of file, by the system's own
//! reader. One that is made small is drawn into a context of that size and let
//! go of at once: the reader's own small pictures leave memory behind.

use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    kCFAllocatorNull, CFBoolean, CFData, CFDictionary, CFMutableData, CFNumber, CFRetained,
    CFString, CFType, CGAffineTransform, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext,
    CGImage, CGImageAlphaInfo, CGInterpolationQuality,
};

use crate::Big;

type Ref = *mut std::ffi::c_void;

/// A picture of more points than this is not decoded.
const MOST_POINTS: usize = 128 << 20;
/// Text stays clean in a JPEG of this quality.
const QUALITY: f64 = 0.9;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceShouldCache: &'static CFString;
    static kCGImagePropertyOrientation: &'static CFString;
    static kCGImageDestinationLossyCompressionQuality: &'static CFString;
    fn CGImageSourceCreateWithData(data: &CFData, options: *const CFDictionary) -> Ref;
    fn CGImageSourceCreateImageAtIndex(
        source: Ref,
        at: usize,
        options: *const CFDictionary,
    ) -> *mut CGImage;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: Ref,
        at: usize,
        options: *const CFDictionary,
    ) -> *mut CFDictionary;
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

struct Read {
    image: CFRetained<CGImage>,
    /// How it has to be turned to be upright, as cameras say it: 1 to 8.
    turned: i64,
    /// How wide and high it is once upright.
    sides: [u32; 2],
}

/// Nothing of it is decoded before it is drawn or packed.
fn open(data: &CFData) -> Option<Read> {
    // SAFETY: the system's own constants; every argument lives through its
    // call, and what is made is released by the one that owns it.
    unsafe {
        let source = Own::new(CGImageSourceCreateWithData(data, ptr::null()))?;
        let no: &CFType = CFBoolean::new(false).as_ref();
        let plain = CFDictionary::from_slices(&[kCGImageSourceShouldCache], &[no]);
        let turned = NonNull::new(CGImageSourceCopyPropertiesAtIndex(source.0, 0, ptr::null()))
            .and_then(|told| {
                let told = CFRetained::from_raw(told);
                // Its keys are strings and its values objects.
                let told = told.cast_unchecked::<CFString, CFType>();
                let turned = told.get(kCGImagePropertyOrientation)?;
                turned.downcast::<CFNumber>().ok()?.as_i64()
            })
            .filter(|turned| (1..=8).contains(turned))
            .unwrap_or(1);
        let image = CGImageSourceCreateImageAtIndex(source.0, 0, plain.as_opaque());
        let image = CFRetained::from_raw(NonNull::new(image)?);
        let wide = CGImage::width(Some(&image));
        let high = CGImage::height(Some(&image));
        if wide == 0 || high == 0 || wide.saturating_mul(high) > MOST_POINTS {
            return None;
        }
        let mut sides = [wide as u32, high as u32];
        if turned > 4 {
            sides.swap(0, 1);
        }
        Some(Read {
            image,
            turned,
            sides,
        })
    }
}

/// Runs `with` over the bytes as the system's kind of data, without a copy.
fn lent<T>(bytes: &[u8], with: impl FnOnce(&CFData) -> Option<T>) -> Option<T> {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: nothing is freed by it, and `with` lets go of all it made of
        // the data before it returns, while the bytes are still borrowed.
        let data = unsafe {
            let long = isize::try_from(bytes.len()).ok()?;
            CFData::with_bytes_no_copy(None, bytes.as_ptr(), long, kCFAllocatorNull)
        }?;
        with(&data)
    })
}

fn fit(sides: [u32; 2], side: u32) -> [u32; 2] {
    let longest = sides[0].max(sides[1]);
    if longest <= side {
        return sides;
    }
    sides.map(|own| (u64::from(own) * u64::from(side) / u64::from(longest)).max(1) as u32)
}

/// The picture upright and of this size, and whether nothing shines through it.
fn drawn(read: &Read, [wide, high]: [u32; 2]) -> Option<(CFRetained<CGImage>, bool)> {
    let solid = [
        CGImageAlphaInfo::None,
        CGImageAlphaInfo::NoneSkipFirst,
        CGImageAlphaInfo::NoneSkipLast,
    ]
    .contains(&CGImage::alpha_info(Some(&read.image)));
    let kind = if solid {
        CGImageAlphaInfo::NoneSkipLast
    } else {
        CGImageAlphaInfo::PremultipliedLast
    };
    let row = wide as usize * 4;
    let mut points = Big::zeros(row.checked_mul(high as usize)?);
    // SAFETY: the system's own constant.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let data = points.as_mut_ptr();
    let context = |kind: CGImageAlphaInfo| {
        // SAFETY: the bytes are exactly as many as the sizes say, and outlive
        // the context.
        unsafe {
            CGBitmapContextCreate(
                data.cast(),
                wide as usize,
                high as usize,
                8,
                row,
                Some(&space),
                kind.0,
            )
        }
    };
    let into = context(kind)?;
    let (w, h) = (f64::from(wide), f64::from(high));
    let [a, b, c, d, tx, ty] = match read.turned {
        2 => [-1., 0., 0., 1., w, 0.],
        3 => [-1., 0., 0., -1., w, h],
        4 => [1., 0., 0., -1., 0., h],
        5 => [0., -1., -1., 0., w, h],
        6 => [0., -1., 1., 0., 0., h],
        7 => [0., 1., 1., 0., 0., 0.],
        8 => [0., 1., -1., 0., w, 0.],
        _ => [1., 0., 0., 1., 0., 0.],
    };
    let turn = CGAffineTransform { a, b, c, d, tx, ty };
    CGContext::concat_ctm(Some(&into), turn);
    CGContext::set_interpolation_quality(Some(&into), CGInterpolationQuality::High);
    let size = if read.turned > 4 {
        CGSize::new(h, w)
    } else {
        CGSize::new(w, h)
    };
    let whole = CGRect::new(CGPoint::new(0., 0.), size);
    CGContext::draw_image(Some(&into), whole, Some(&read.image));
    let image = CGBitmapContextCreateImage(Some(&into))?;
    drop(into);
    if solid
        || points
            .as_chunks::<4>()
            .0
            .iter()
            .any(|point| point[3] != 255)
    {
        return Some((image, solid));
    }
    // It could shine through, but nowhere does: it is kept without that.
    let into = context(CGImageAlphaInfo::NoneSkipLast)?;
    Some((CGBitmapContextCreateImage(Some(&into))?, true))
}

fn packed(image: &CGImage, kind: &'static str, quality: Option<f64>) -> Option<Vec<u8>> {
    let out = CFMutableData::new(None, 0)?;
    let kind = CFString::from_static_str(kind);
    // SAFETY: every argument lives through its call.
    unsafe {
        let into = Own::new(CGImageDestinationCreateWithData(
            &out,
            &kind,
            1,
            ptr::null(),
        ))?;
        let how = quality.map(|quality| {
            let quality = CFNumber::new_f64(quality);
            let quality: &CFType = quality.as_ref();
            CFDictionary::from_slices(&[kCGImageDestinationLossyCompressionQuality], &[quality])
        });
        let how = how.as_ref().map_or(ptr::null(), |how| {
            ptr::from_ref::<CFDictionary>(how.as_opaque())
        });
        CGImageDestinationAddImage(into.0, image, how);
        CGImageDestinationFinalize(into.0).then(|| out.to_vec())
    }
}

/// A picture as a PNG, which every app reads, no side longer than `side`, and
/// how large it was.
pub fn convert(bytes: &[u8], side: Option<u32>) -> Option<(Vec<u8>, [u32; 2])> {
    lent(bytes, |data| {
        let read = open(data)?;
        let to = side.map_or(read.sides, |side| fit(read.sides, side));
        // At its own size it is packed as it is, with its own colours.
        let file = if to == read.sides && read.turned == 1 {
            packed(&read.image, "public.png", None)?
        } else {
            packed(&drawn(&read, to)?.0, "public.png", None)?
        };
        Some((file, read.sides))
    })
}

/// A picture made small for showing: a PNG, or a JPEG where that is much the
/// smaller of the two and nothing shines through.
pub fn shrink(bytes: &[u8], side: u32) -> Option<(Vec<u8>, [u32; 2])> {
    lent(bytes, |data| {
        let read = open(data)?;
        let (small, solid) = drawn(&read, fit(read.sides, side))?;
        let mut file = packed(&small, "public.png", None)?;
        if solid {
            let other = packed(&small, "public.jpeg", Some(QUALITY));
            // Screens of text stay exact; photographs are a fraction as large.
            if let Some(other) = other.filter(|other| other.len() * 3 < file.len() * 2) {
                file = other;
            }
        }
        Some((file, read.sides))
    })
}

#[cfg(test)]
mod tests {
    use super::{convert, shrink};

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
        let (small, sides) = shrink(&loose(600, 300), 100).unwrap();
        assert_eq!(sides, [600, 300]);
        assert_eq!(convert(&small, None).unwrap().1, [100, 50]);
        assert!(convert(b"no picture", Some(100)).is_none());
        assert!(shrink(b"no picture", 100).is_none());
    }
}
