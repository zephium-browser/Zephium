use crate::{Canvas, Detail};
use gpui::{App, AppContext, Context, RenderImage, Task};
use image::Frame;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub use zephium_canvas_model::Image;

type Key = (u64, Detail);

struct Entry {
    pixels: Arc<RenderImage>,
    used: u64,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct Images {
    ready: HashMap<Key, Entry>,
    pending: HashMap<Key, Task<()>>,
    skipped: HashSet<Key>,
    wanted: HashSet<Key>,
    visible: HashSet<Key>,
    tick: u64,
    pub bytes: usize,
    pub budget: usize,
}

impl Images {
    pub fn clear(&mut self, cx: &mut App) {
        self.pending.clear();
        self.skipped.clear();
        self.wanted.clear();
        self.visible.clear();
        for entry in self.ready.drain().map(|(_, v)| v) {
            cx.drop_image(entry.pixels, None);
        }
        self.bytes = 0;
    }

    pub fn sync(
        &mut self,
        requests: Vec<(Image, Detail)>,
        visible_count: usize,
        cx: &mut Context<Canvas>,
    ) {
        let wanted: HashSet<_> = requests
            .iter()
            .map(|(image, detail)| (image.key, *detail))
            .collect();
        let visible: HashSet<_> = requests
            .iter()
            .take(visible_count)
            .map(|(image, detail)| (image.key, *detail))
            .collect();
        if self.visible != visible {
            for key in visible.difference(&self.visible) {
                self.skipped.remove(key);
            }
            self.visible = visible;
        }
        if self.wanted != wanted {
            self.wanted = wanted;
            self.skipped.retain(|key| self.wanted.contains(key));
            // Keep the previous resolution visible until its replacement arrives.
            let nearby: HashSet<_> = self.wanted.iter().map(|key| key.0).collect();
            self.ready.retain(|key, entry| {
                if nearby.contains(&key.0) {
                    return true;
                }
                self.bytes -= entry.bytes;
                cx.drop_image(entry.pixels.clone(), None);
                false
            });
        }
        for (image, detail) in requests {
            if self.pending.len() >= 2 {
                break;
            }
            let key = (image.key, detail);
            if self.ready.contains_key(&key)
                || self.pending.contains_key(&key)
                || self.skipped.contains(&key)
            {
                continue;
            }
            let budget = self.budget;
            let job = cx.background_spawn(async move { decode(image, detail, budget) });
            let task = cx.spawn(async move |canvas, cx| {
                let result = job.await;
                let _ = canvas.update(cx, |canvas, cx| {
                    canvas.images.finish(key, result, cx);
                    cx.notify();
                });
            });
            self.pending.insert(key, task);
        }
    }

    fn finish(&mut self, key: Key, result: Option<RenderImage>, cx: &mut App) {
        self.pending.remove(&key);
        if !self.wanted.contains(&key) {
            return;
        }
        let Some(pixels) = result else {
            self.skipped.insert(key);
            return;
        };
        let bytes = pixels.as_bytes(0).map_or(0, <[u8]>::len);
        if bytes == 0 || bytes > self.budget {
            self.skipped.insert(key);
            return;
        }
        // Keep the old image up to this point, including on decode failure.
        // Once its replacement is available, release both pixels and atlas slot.
        for detail in [Detail::Far, Detail::Simplified, Detail::Full] {
            let previous = (key.0, detail);
            if !self.wanted.contains(&previous)
                && let Some(old) = self.ready.remove(&previous)
            {
                self.bytes -= old.bytes;
                cx.drop_image(old.pixels, None);
            }
        }
        while self.bytes > self.budget - bytes {
            let Some((&old, _)) = self
                .ready
                .iter()
                .filter(|(candidate, _)| {
                    self.visible.contains(&key) || !self.visible.contains(candidate)
                })
                .min_by_key(|(candidate, e)| (self.visible.contains(candidate), e.used))
            else {
                self.skipped.insert(key);
                return;
            };
            if let Some(entry) = self.ready.remove(&old) {
                self.bytes -= entry.bytes;
                cx.drop_image(entry.pixels, None);
                // Don't continuously re-decode an oversized working set while idle.
                self.skipped.insert(old);
            }
        }
        self.tick += 1;
        self.bytes += bytes;
        self.ready.insert(
            key,
            Entry {
                pixels: Arc::new(pixels),
                bytes,
                used: self.tick,
            },
        );
    }

    pub fn get(&mut self, id: u64, detail: Detail) -> Option<Arc<RenderImage>> {
        let key = [detail, Detail::Full, Detail::Simplified, Detail::Far]
            .into_iter()
            .map(|level| (id, level))
            .find(|key| self.ready.contains_key(key))?;
        let entry = self.ready.get_mut(&key)?;
        self.tick += 1;
        entry.used = self.tick;
        Some(entry.pixels.clone())
    }
}

fn decode(image: Image, detail: Detail, budget: usize) -> Option<RenderImage> {
    if budget < 4 || image.bytes.len() > 32 * 1024 * 1024 {
        return None;
    }
    let side = match detail {
        Detail::Full => 2048,
        Detail::Simplified => 512,
        Detail::Far => 128,
    };
    let side = side.min(((budget / 4) as f64).sqrt() as u32);
    let mut rgba = crate::thumbnail(&image.bytes, side, 8192, 128 << 20)?;
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(RenderImage::new(vec![Frame::new(rgba)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    #[test]
    fn late_decodes_and_prefetch_cannot_displace_visible_pixels() {
        let mut cx = gpui::HeadlessAppContext::new(gpui_platform::current_text_system());
        cx.update(|cx| {
            let mut images = Images {
                budget: 8,
                ..Default::default()
            };
            let key = |id| (id, Detail::Full);
            images.wanted.extend([key(1), key(2), key(3), key(4)]);
            images.visible.extend([key(1), key(2), key(3)]);
            let pixels = || Some(RenderImage::new(vec![Frame::new(RgbaImage::new(1, 1))]));
            images.finish(key(1), pixels(), cx);
            images.finish(key(2), pixels(), cx);
            let first = images.get(1, Detail::Full).unwrap();
            images.finish(key(3), pixels(), cx);
            images.finish(key(4), pixels(), cx);
            images.finish(key(5), pixels(), cx);
            assert!(Arc::ptr_eq(&first, &images.get(1, Detail::Full).unwrap()));
            assert!(images.get(3, Detail::Full).is_some());
            assert_eq!(images.bytes, 8);
            let far = (1, Detail::Far);
            images.visible.remove(&key(1));
            images.wanted.remove(&key(1));
            images.visible.insert(far);
            images.wanted.insert(far);
            assert!(Arc::ptr_eq(&first, &images.get(1, Detail::Far).unwrap()));
            images.finish(far, pixels(), cx);
            assert_eq!(Arc::strong_count(&first), 1);
            assert!(images.get(3, Detail::Full).is_some());
            images.clear(cx);
            assert_eq!(images.bytes, 0);
        });
    }
}
