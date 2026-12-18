use std::{cell::RefCell, collections::HashSet, ptr, slice, sync::Arc};

use gpui::{point, px, size, Bounds, FontWeight, Pixels, Point, RenderImage, Rgba, Window};
use hashlink::LinkedHashMap;
use image::{Frame, RgbaImage};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSFontWeightMedium, NSFontWeightRegular, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration, NSImageSymbolScale,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextGetData, CGColorSpace, CGContext, CGImageAlphaInfo,
};
use objc2_foundation::{NSPoint, NSRect, NSString};

use crate::look::{size, text};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    symbol: &'static str,
    points: u16,
    medium: bool,
    scale: u32,
}

#[derive(Default)]
struct Cache {
    masks: LinkedHashMap<Key, Option<Mask>>,
    pixels: usize,
    reported: HashSet<&'static str>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}

// Up to 4.25 MiB of pixels including four BGRA tints per mask.
const MAX_PIXELS: usize = 256 * 1024;
const MAX_TINTS: usize = 4;

struct Mask {
    width: u32,
    height: u32,
    alpha: Vec<u8>,
    anchor: Point<Pixels>,
    tints: Vec<(u32, Arc<RenderImage>)>,
}

impl Mask {
    fn rasterize(key: Key) -> Option<Self> {
        if !objc2::available!(macos = 11.0) {
            return None;
        }
        let source = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(key.symbol),
            None,
        )?;
        // SAFETY: AppKit's immutable system font weights.
        let weight = unsafe {
            if key.medium {
                NSFontWeightMedium
            } else {
                NSFontWeightRegular
            }
        };
        let mut config = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
            key.points.into(),
            weight,
            NSImageSymbolScale::Medium,
        );
        if objc2::available!(macos = 13.0) {
            config = config.configurationByApplyingConfiguration(
                &NSImageSymbolConfiguration::configurationPreferringMonochrome(),
            );
        }
        let image = source.imageWithSymbolConfiguration(&config)?;
        let extent = image.size();
        let rect = image.alignmentRect();
        let scale = f64::from(f32::from_bits(key.scale));
        // Some symbols (the pencil, arrows) draw past their image size. Leave room.
        let pad = (f64::from(key.points) * 0.25).ceil();
        let width = ((extent.width + 2. * pad) * scale).ceil() as usize;
        let height = ((extent.height + 2. * pad) * scale).ceil() as usize;
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }

        // AppKit can draw blank symbols in alpha-only contexts. Extract coverage from RGBA.
        let space = CGColorSpace::new_device_rgb()?;
        // SAFETY: Core Graphics owns the storage, four bytes per pixel.
        let bitmap = unsafe {
            CGBitmapContextCreate(
                ptr::null_mut(),
                width,
                height,
                8,
                width * 4,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }?;
        CGContext::scale_ctm(Some(&bitmap), scale, scale);
        let context = NSGraphicsContext::graphicsContextWithCGContext_flipped(&bitmap, false);
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        image.drawInRect(NSRect::new(NSPoint::new(pad, pad), extent));
        NSGraphicsContext::restoreGraphicsState_class();

        let data = CGBitmapContextGetData(Some(&bitmap)).cast::<[u8; 4]>();
        if data.is_null() {
            return None;
        }
        // SAFETY: Drawing is complete and the bitmap outlives this copy.
        let alpha: Vec<_> = unsafe { slice::from_raw_parts(data, width * height) }
            .iter()
            .map(|p| p[3])
            .collect();
        if alpha.iter().all(|&a| a == 0) {
            return None;
        }
        // The centre of the alignment box, from the top: symbols centre on the cap height.
        let anchor = point(
            px((pad + rect.origin.x + rect.size.width / 2.) as f32),
            px((height as f64 / scale - (pad + rect.origin.y + rect.size.height / 2.)) as f32),
        );
        Some(Self {
            width: width as u32,
            height: height as u32,
            alpha,
            anchor,
            tints: Vec::new(),
        })
    }

    // GPUI accepts straight BGRA for images. Keep the usual row, hover and selection
    // colours together so moving across menus doesn't rebuild the same textures.
    fn tinted(&mut self, color: u32) -> Arc<RenderImage> {
        if let Some((_, image)) = self.tints.iter().find(|(key, _)| *key == color) {
            return image.clone();
        }
        let [r, g, b, a] = color.to_be_bytes();
        let mut pixels = RgbaImage::new(self.width, self.height);
        for (pixel, &alpha) in pixels.pixels_mut().zip(&self.alpha) {
            pixel.0 = [
                b,
                g,
                r,
                ((u16::from(alpha) * u16::from(a) + 127) / 255) as u8,
            ];
        }
        let image = Arc::new(RenderImage::new([Frame::new(pixels)]));
        if self.tints.len() == MAX_TINTS {
            self.tints.remove(0);
        }
        self.tints.push((color, image.clone()));
        image
    }
}

impl Cache {
    fn get(&mut self, key: Key) -> Option<&mut Mask> {
        if !self.masks.contains_key(&key) {
            let mask = autoreleasepool(|_| Mask::rasterize(key));
            if let Some(mask) = &mask {
                self.pixels += mask.alpha.len();
            } else if self.reported.insert(key.symbol) {
                eprintln!(
                    "System symbol {} unavailable, using embedded icon",
                    key.symbol
                );
            }
            while self.masks.len() >= 256 || self.pixels > MAX_PIXELS {
                let (_, old) = self.masks.pop_front()?;
                if let Some(old) = old {
                    self.pixels -= old.alpha.len();
                }
            }
            self.masks.insert(key, mask);
        }
        self.masks.to_back(&key)?.as_mut()
    }
}

pub(super) fn paint(
    symbol: &'static str,
    bounds: Bounds<Pixels>,
    style: &gpui::TextStyle,
    window: &mut Window,
) -> bool {
    let scale = window.scale_factor();
    // A standard icon sits alongside body text. Snap zoomed canvas sizes to whole points.
    let points = (bounds.size.height / size::ICON * f32::from(text::BODY.size)).round();
    let key = Key {
        symbol,
        points: points.clamp(1., 96.) as u16,
        medium: style.font_weight >= FontWeight::MEDIUM,
        scale: scale.to_bits(),
    };
    let Some((image, anchor, extent)) = CACHE.with_borrow_mut(|cache| {
        let mask = cache.get(key)?;
        let extent = size(
            px(mask.width as f32 / scale),
            px(mask.height as f32 / scale),
        );
        Some((
            mask.tinted(Rgba::from(style.color).into()),
            mask.anchor,
            extent,
        ))
    }) else {
        return false;
    };

    // GPUI centres a text line's cap height in its line box, so the symbol's
    // cap-height box goes at the centre of its own box beside that line.
    let origin = bounds.center() - anchor;
    let target = Bounds::new(window.pixel_snap_point(origin), extent);
    window
        .paint_image(target, target, Default::default(), image, 0, false)
        .is_ok()
}

#[test]
fn template_keeps_coverage_across_tints_and_scale_changes() {
    if !objc2::available!(macos = 11.0) {
        return;
    }
    let mut cache = Cache::default();
    for scale in [1.0_f32, 2.] {
        let key = Key {
            symbol: "ellipsis",
            points: 13,
            medium: false,
            scale: scale.to_bits(),
        };
        let mask = cache.get(key).unwrap();
        // The anchor is inside the padded image.
        assert!(mask.anchor.y > px(0.) && mask.anchor.y < px(mask.height as f32 / scale));
        let dark = mask.tinted(0x102030ff);
        let light = mask.tinted(0xffffffff);
        assert!(Arc::ptr_eq(&dark, &mask.tinted(0x102030ff)));
        for (image, [b, g, r]) in [(dark, [0x30, 0x20, 0x10]), (light, [255; 3])] {
            let (pixels, _) = image.as_bytes(0).unwrap().as_chunks::<4>();
            assert!(pixels.iter().any(|p| p[3] > 0));
            for (&pixel, &alpha) in pixels.iter().zip(&mask.alpha) {
                assert_eq!(pixel, [b, g, r, alpha]);
            }
        }
        let missing = Key {
            symbol: "zephium-absent-symbol",
            ..key
        };
        assert!(cache.get(missing).is_none());
    }
}
