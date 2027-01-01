// Modified by Longbridge for gpui-fast.
//! Reuse released atlas pages and stage polychrome uploads through bounded
//! CPU-writable textures. The atlas mutex serializes all uploads.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use gpui::{AtlasTextureKind, Bounds, DevicePixels, Size};
use parking_lot::{Mutex, MutexGuard};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BOX, D3D11_CPU_ACCESS_WRITE, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_WRITE,
        D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11Device,
        ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::{
        Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        DXGI_ERROR_WAS_STILL_DRAWING,
    },
};
use windows::Win32::System::Threading::{
    CloseThreadpoolTimer, CreateThreadpoolTimer, PTP_CALLBACK_INSTANCE, PTP_TIMER,
    SetThreadpoolTimer,
};

use crate::directx_atlas::{DirectXAtlasTexture, DirectXAtlasTextures};

const MAX_MONOCHROME_POOL: usize = 4;
const MAX_POLYCHROME_POOL: usize = 8;
const MAX_SUBPIXEL_POOL: usize = 2;
const MAX_POOLED_TEXTURE_BYTES: usize = 32 * 1024 * 1024;
const SMALL_SIDE: u32 = 256;
const LARGE_SIDE: u32 = 640;
const SMALL_LIMIT: usize = 48;
const LARGE_LIMIT: usize = 12;
const STAGING_BUDGET: usize = 20 * 1024 * 1024;
// Keep pages through short pauses between batches, even at low frame rates.
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);

#[cfg(test)]
thread_local! {
    static POLYCHROME_STAGING_DISABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(not(test))]
#[inline]
fn polychrome_staging_disabled() -> bool {
    false
}

#[cfg(test)]
fn polychrome_staging_disabled() -> bool {
    POLYCHROME_STAGING_DISABLED.with(std::cell::Cell::get)
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AtlasUploadStats {
    pub strip_hits: u64,
    pub strip_waits: u64,
    pub strips_busy: u64,
    pub fallback_calls: u64,
    pub fallback_bytes: u64,
}

#[cfg(test)]
thread_local! {
    static UPLOAD_STATS: std::cell::Cell<AtlasUploadStats> = const {
        std::cell::Cell::new(AtlasUploadStats {
            strip_hits: 0,
            strip_waits: 0,
            strips_busy: 0,
            fallback_calls: 0,
            fallback_bytes: 0,
        })
    };
}

#[cfg(test)]
fn reset_atlas_upload_stats() {
    UPLOAD_STATS.with(|stats| stats.set(AtlasUploadStats::default()));
}

#[cfg(test)]
fn take_atlas_upload_stats() -> AtlasUploadStats {
    UPLOAD_STATS.with(|stats| stats.replace(AtlasUploadStats::default()))
}

#[cfg(test)]
fn update_upload_stats(f: impl FnOnce(&mut AtlasUploadStats)) {
    UPLOAD_STATS.with(|cell| {
        let mut stats = cell.get();
        f(&mut stats);
        cell.set(stats);
    });
}

#[cfg(test)]
fn record_strip_hit() {
    update_upload_stats(|stats| stats.strip_hits = stats.strip_hits.saturating_add(1));
}

#[cfg(test)]
fn record_strip_wait() {
    update_upload_stats(|stats| stats.strip_waits = stats.strip_waits.saturating_add(1));
}

#[cfg(test)]
fn record_strip_busy() {
    update_upload_stats(|stats| stats.strips_busy = stats.strips_busy.saturating_add(1));
}

#[cfg(test)]
fn record_fallback(bytes: u64) {
    update_upload_stats(|stats| {
        stats.fallback_calls = stats.fallback_calls.saturating_add(1);
        stats.fallback_bytes = stats.fallback_bytes.saturating_add(bytes);
    });
}

#[cfg(not(test))]
#[inline]
fn record_strip_hit() {}

#[cfg(not(test))]
#[inline]
fn record_strip_wait() {}

#[cfg(not(test))]
#[inline]
fn record_strip_busy() {}

#[cfg(not(test))]
#[inline]
fn record_fallback(_bytes: u64) {}

#[cfg(test)]
impl crate::D3D11HeadlessRenderer {
    pub(crate) fn set_polychrome_staging_for_test(&self, enabled: bool) -> bool {
        POLYCHROME_STAGING_DISABLED.with(|flag| flag.set(!enabled));
        true
    }

    pub(crate) fn reset_atlas_upload_stats_for_test(&self) {
        reset_atlas_upload_stats();
    }

    pub(crate) fn take_atlas_upload_stats_for_test(&self) -> (u64, u64, u64, u64, u64) {
        let stats = take_atlas_upload_stats();
        (
            stats.strip_hits,
            stats.strip_waits,
            stats.strips_busy,
            stats.fallback_calls,
            stats.fallback_bytes,
        )
    }
}

type TextureView = [Option<ID3D11ShaderResourceView>; 1];

struct PooledTexture {
    size: Size<DevicePixels>,
    byte_size: usize,
    texture: ID3D11Texture2D,
    view: TextureView,
}

// Session clones share one registration per device. Neither a timer nor a
// queued submission keeps a retired device alive.
pub(crate) type IdleFlush = Arc<OnceLock<Submission>>;
pub(crate) type FlushTask = Box<dyn FnOnce() -> bool + Send>;

pub(crate) struct Submission {
    context: ID3D11DeviceContext,
    owner: std::thread::ThreadId,
    pending: AtomicBool,
    post: Box<dyn Fn(FlushTask) + Send + Sync>,
}

pub(crate) fn install(
    registration: &IdleFlush,
    context: &ID3D11DeviceContext,
    post: impl Fn(FlushTask) + Send + Sync + 'static,
) {
    registration.get_or_init(|| Submission {
        context: context.clone(),
        owner: std::thread::current().id(),
        pending: AtomicBool::new(false),
        post: Box::new(post),
    });
}

pub(crate) fn connect(session: &crate::D3D11Session, renderer: &crate::D3D11Renderer) {
    renderer.atlas.state.lock().backend.fast_pool.set_wake(&session.fast_idle_flush);
}

fn request_flush(wake: Weak<OnceLock<Submission>>) {
    let Some(registration) = wake.upgrade() else {
        return;
    };
    let Some(submission) = registration.get() else {
        return;
    };
    // Publish every release, including ones joining an already queued flush.
    if submission.pending.swap(true, Ordering::AcqRel) {
        return;
    }
    (submission.post)(Box::new(move || {
        let Some(registration) = wake.upgrade() else {
            return false;
        };
        let submission = registration.get().expect("installed idle flush hook");
        // Clear before submitting so a concurrent later release queues another turn.
        submission.pending.swap(false, Ordering::AcqRel);
        if std::thread::current().id() != submission.owner {
            return false;
        }
        unsafe { submission.context.Flush() };
        true
    }));
}

#[derive(Default)]
pub(crate) struct AtlasPool {
    cache: Arc<Mutex<Cache>>,
}

// The timer can drop only unused resources. It never touches live atlas slots
// or the immediate context, and never takes the outer atlas lock.
#[derive(Default)]
struct Cache {
    wake: Weak<OnceLock<Submission>>,
    deadline: Option<Instant>,
    monochrome: Vec<PooledTexture>,
    polychrome: Vec<PooledTexture>,
    subpixel: Vec<PooledTexture>,
    staging: Staging,
    #[cfg(test)]
    freed_bytes: usize,
}

#[derive(Default)]
struct Staging {
    small: VecDeque<ID3D11Texture2D>,
    large: VecDeque<ID3D11Texture2D>,
    #[cfg(test)]
    force_busy: bool,
}

impl Staging {
    fn bytes(&self) -> usize {
        4 * (self.small.len() * SMALL_SIDE.pow(2) as usize
            + self.large.len() * LARGE_SIDE.pow(2) as usize)
    }
}

impl Cache {
    fn take_resources(&mut self) -> Self {
        let released = std::mem::take(self);
        self.wake = released.wake.clone();
        released
    }
}

impl AtlasPool {
    pub(crate) fn set_wake(&self, registration: &IdleFlush) {
        self.cache.lock().wake = Arc::downgrade(registration);
    }

    pub(crate) fn clear(&mut self) {
        // Invalidate the old timer even if it already upgraded its weak reference.
        let mut released = std::mem::take(&mut *self.cache.lock());
        self.cache = Arc::new(Mutex::new(Cache {
            wake: std::mem::take(&mut released.wake),
            ..Cache::default()
        }));
    }

    // One outstanding wake per burst. Further uploads and releases just move
    // the deadline under the same lock that transfers ownership of a page.
    // Only color uploads use staging. Unstaged color uploads can still
    // reuse color pages, so extend an existing deadline without arming one.
    // If the timer cannot be created, bypass pooling and staging.
    fn for_upload(&self, kind: AtlasTextureKind) -> Option<MutexGuard<'_, Cache>> {
        if kind != AtlasTextureKind::Polychrome {
            return None;
        }
        let staged = !polychrome_staging_disabled();
        let mut cache = self.cache.lock();
        if !staged && cache.deadline.is_none() {
            return None;
        }
        (self.refresh(&mut cache) && staged).then_some(cache)
    }

    fn refresh(&self, cache: &mut Cache) -> bool {
        if cache.deadline.is_none() && !schedule(&self.cache, IDLE_TIMEOUT) {
            return false;
        }
        cache.deadline = Some(Instant::now() + IDLE_TIMEOUT);
        true
    }

    pub(crate) fn recycle(&mut self, texture: DirectXAtlasTexture) {
        let mut cache = self.cache.lock();
        let (pool, max_pool) = match texture.id.kind {
            AtlasTextureKind::Monochrome => (&mut cache.monochrome, MAX_MONOCHROME_POOL),
            AtlasTextureKind::Polychrome => (&mut cache.polychrome, MAX_POLYCHROME_POOL),
            AtlasTextureKind::Subpixel => (&mut cache.subpixel, MAX_SUBPIXEL_POOL),
        };
        let retained: usize = pool.iter().map(|entry| entry.byte_size).sum();
        if pool.len() < max_pool && texture.byte_size <= MAX_POOLED_TEXTURE_BYTES - retained {
            pool.push(PooledTexture {
                size: texture.texture_size,
                byte_size: texture.byte_size,
                texture: texture.texture,
                view: texture.view,
            });
            if !self.refresh(&mut cache) {
                // No wake is pending. Do not retain the new page indefinitely.
                let released = cache.take_resources();
                drop(cache);
                drop(released);
            }
            return;
        }
        #[cfg(test)]
        {
            cache.freed_bytes = cache.freed_bytes.saturating_add(texture.byte_size);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn retained_bytes(&self) -> (usize, usize) {
        let cache = self.cache.lock();
        let pages = cache
            .monochrome
            .iter()
            .chain(&cache.polychrome)
            .chain(&cache.subpixel)
            .map(|entry| entry.byte_size)
            .sum();
        (pages, cache.staging.bytes())
    }

    #[cfg(test)]
    fn take_freed_bytes(&mut self) -> usize {
        std::mem::take(&mut self.cache.lock().freed_bytes)
    }
}

// As in WindowsDispatcher, use a relative, one-shot thread pool timer.
// A minimized, lost or destroyed atlas leaves just a weak reference behind.
fn schedule(cache: &Arc<Mutex<Cache>>, delay: Duration) -> bool {
    // Check thread safety before erasing the type for the OS callback.
    fn into_context<T: Send + Sync>(weak: Weak<T>) -> *const T {
        Weak::into_raw(weak)
    }
    let raw = into_context(Arc::downgrade(cache));
    // SAFETY: only the single callback owns this weak reference on success.
    // If creation fails, no callback can run and we reclaim it here.
    unsafe {
        let Ok(timer) = CreateThreadpoolTimer(Some(on_idle), Some(raw.cast_mut().cast()), None)
        else {
            drop(Weak::from_raw(raw));
            return false;
        };
        let due = -(delay.as_nanos().div_ceil(100) as i64) as u64;
        let time = FILETIME {
            dwLowDateTime: due as u32,
            dwHighDateTime: (due >> 32) as u32,
        };
        SetThreadpoolTimer(timer, Some(&time), 0, None);
    }
    true
}

fn remaining(deadline: Instant, now: Instant) -> Option<Duration> {
    deadline.checked_duration_since(now).filter(|delay| !delay.is_zero())
}

unsafe extern "system" fn on_idle(
    _: PTP_CALLBACK_INSTANCE,
    context: *mut std::ffi::c_void,
    timer: PTP_TIMER,
) {
    // SAFETY: schedule transfers one weak reference and one one-shot timer.
    let weak = unsafe { Weak::<Mutex<Cache>>::from_raw(context.cast()) };
    unsafe { CloseThreadpoolTimer(timer) };
    if let Some(cache) = weak.upgrade() {
        let mut entries = cache.lock();
        let Some(deadline) = entries.deadline else {
            return;
        };
        if let Some(delay) = remaining(deadline, Instant::now())
            && schedule(&cache, delay)
        {
            return;
        }
        let mut released = entries.take_resources();
        drop(entries);
        let wake = std::mem::take(&mut released.wake);
        drop(released);
        // Destruction can be deferred until the next submission, even when
        // there will be no more frames. Only wake the owner after Release.
        request_flush(wake);
    }
}

// Use the backing size for the allocator and accounting even when a smaller
// request reuses a larger texture. The atlas assigns the slot in both cases.
pub(crate) fn acquire_texture(
    textures: &mut DirectXAtlasTextures,
    kind: AtlasTextureKind,
    size: Size<DevicePixels>,
    desc: &D3D11_TEXTURE2D_DESC,
) -> Option<(Size<DevicePixels>, ID3D11Texture2D, TextureView)> {
    let mut cache = textures.fast_pool.cache.lock();
    let pool = match kind {
        AtlasTextureKind::Monochrome => &mut cache.monochrome,
        AtlasTextureKind::Polychrome => &mut cache.polychrome,
        AtlasTextureKind::Subpixel => &mut cache.subpixel,
    };
    if let Some((ix, _)) = pool
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.size.width >= size.width && entry.size.height >= size.height)
        .min_by_key(|(_, entry)| entry.byte_size)
    {
        let entry = pool.swap_remove(ix);
        return Some((entry.size, entry.texture, entry.view));
    }
    drop(cache);
    let mut texture = None;
    unsafe { textures.device.CreateTexture2D(desc, None, Some(&mut texture)) }.ok()?;
    let texture = texture?;
    let mut view = None;
    unsafe {
        textures
            .device
            .CreateShaderResourceView(&texture, None, Some(&mut view))
    }
    .ok()?;
    Some((size, texture, [view]))
}

// This also runs before the atlas checks its dimension limits.
pub(crate) fn check_length(size: Size<DevicePixels>, bpp: u32, bytes: &[u8]) -> Result<(), usize> {
    let expected = (size.width.0.max(0) as usize)
        .saturating_mul(size.height.0.max(0) as usize)
        .saturating_mul(bpp as usize);
    if bytes.len() < expected {
        return Err(expected);
    }
    Ok(())
}

pub(crate) fn validate_upload(
    kind: AtlasTextureKind,
    size: Size<DevicePixels>,
    bytes: &[u8],
) -> anyhow::Result<()> {
    let bpp = match kind {
        AtlasTextureKind::Monochrome => 1,
        AtlasTextureKind::Polychrome | AtlasTextureKind::Subpixel => 4,
    };
    check_length(size, bpp, bytes).map_err(|expected| {
        anyhow::anyhow!("atlas upload requires {expected} bytes, got {}", bytes.len())
    })
}

// Each queue is in copy submission order, including after growth or
// out-of-order reuse. Its front is the oldest strip of the requested size.
fn acquire_staging_strip(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    cache: &mut MutexGuard<'_, Cache>,
    side: u32,
) -> Option<(ID3D11Texture2D, D3D11_MAPPED_SUBRESOURCE)> {
    let staging = &mut cache.staging;
    let fits = staging.bytes() + 4 * side.pow(2) as usize <= STAGING_BUDGET;
    let (queue, limit) = if side == SMALL_SIDE {
        (&mut staging.small, SMALL_LIMIT)
    } else {
        (&mut staging.large, LARGE_LIMIT)
    };
    let grow = fits && queue.len() < limit;
    let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // While growing, probe only the oldest. Scanning the entire busy queue
    // on every insert would cost a quadratic number of Map calls per burst.
    let probes = if grow {
        queue.len().min(1)
    } else {
        queue.len()
    };
    let mut try_map = |strip: &ID3D11Texture2D| {
        #[cfg(test)]
        if staging.force_busy {
            return Err(DXGI_ERROR_WAS_STILL_DRAWING);
        }
        unsafe { context.Map(strip, 0, D3D11_MAP_WRITE, flags, Some(&mut mapped)) }
            .map_err(|err| err.code())
    };
    for index in 0..probes {
        match try_map(&queue[index]) {
            Ok(()) => return Some((queue.remove(index)?, mapped)),
            Err(code) if code == DXGI_ERROR_WAS_STILL_DRAWING => record_strip_busy(),
            Err(_) => return None,
        }
    }

    if !grow {
        // Wait for the oldest strip. If the budget prevents growth and this
        // tier is empty, return None so the caller uses UpdateSubresource.
        let oldest = queue.pop_front()?;
        // The outer atlas lock serializes uploads. Let the idle timer drain
        // the other strips even if the driver stalls on this one.
        return MutexGuard::unlocked(cache, || {
            unsafe {
                context.Flush();
                context.Map(&oldest, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped))
            }
            .ok()?;
            record_strip_wait();
            Some((oldest, mapped))
        });
    }

    let desc = D3D11_TEXTURE2D_DESC {
        Width: side,
        Height: side,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.ok()?;
    let tex = tex?;
    // A newly created strip has no pending GPU work.
    if unsafe { context.Map(&tex, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped)) }.is_err() {
        MutexGuard::unlocked(cache, || drop(tex));
        return None;
    }
    Some((tex, mapped))
}

fn upload_subrect(
    device_context: &ID3D11DeviceContext,
    dst: &ID3D11Texture2D,
    dst_origin: (u32, u32),
    rect: (u32, u32, u32, u32),
    row_bytes: usize,
    bpp: usize,
    bytes: &[u8],
) {
    let (dst_left, dst_top) = dst_origin;
    let (x, y, width, height) = rect;
    record_fallback((width as u64) * (height as u64) * (bpp as u64));
    let src_offset = (y as usize) * row_bytes + (x as usize) * bpp;
    unsafe {
        device_context.UpdateSubresource(
            dst,
            0,
            Some(&D3D11_BOX {
                left: dst_left + x,
                top: dst_top + y,
                front: 0,
                right: dst_left + x + width,
                bottom: dst_top + y + height,
                back: 1,
            }),
            bytes.as_ptr().add(src_offset) as _,
            row_bytes as u32,
            0,
        );
    }
}

pub(crate) fn upload(
    textures: &DirectXAtlasTextures,
    texture: &DirectXAtlasTexture,
    bounds: Bounds<DevicePixels>,
    bytes: &[u8],
) {
    let Some(mut cache) = textures.fast_pool.for_upload(texture.id.kind) else {
        return texture.upload(&textures.device_context, bounds, bytes);
    };
    let dst = &texture.texture;
    let bpp = texture.bytes_per_pixel;
    let tile_w = bounds.size.width.0 as u32;
    let tile_h = bounds.size.height.0 as u32;
    let row_bytes = bounds.size.width.to_bytes(bpp as u8) as usize;
    let dst_left = bounds.left().0 as u32;
    let dst_top = bounds.top().0 as u32;
    let bpp_usize = bpp as usize;
    let side = if tile_w.max(tile_h) <= SMALL_SIDE {
        SMALL_SIDE
    } else {
        LARGE_SIDE
    };
    let mut y = 0u32;
    while y < tile_h {
        let strip_h = (tile_h - y).min(side);
        let mut x = 0u32;
        while x < tile_w {
            let strip_w = (tile_w - x).min(side);
            let Some((strip, mapped)) = acquire_staging_strip(
                &textures.device,
                &textures.device_context,
                &mut cache,
                side,
            ) else {
                if x == 0 {
                    upload_subrect(
                        &textures.device_context,
                        dst,
                        (dst_left, dst_top),
                        (0, y, tile_w, tile_h - y),
                        row_bytes,
                        bpp_usize,
                        bytes,
                    );
                } else {
                    upload_subrect(
                        &textures.device_context,
                        dst,
                        (dst_left, dst_top),
                        (x, y, tile_w - x, strip_h),
                        row_bytes,
                        bpp_usize,
                        bytes,
                    );
                    let next_y = y + strip_h;
                    if next_y < tile_h {
                        upload_subrect(
                            &textures.device_context,
                            dst,
                            (dst_left, dst_top),
                            (0, next_y, tile_w, tile_h - next_y),
                            row_bytes,
                            bpp_usize,
                            bytes,
                        );
                    }
                }
                return;
            };

            let copy_bytes = (strip_w as usize) * bpp_usize;
            record_strip_hit();
            unsafe {
                let dst_pitch = mapped.RowPitch as usize;
                let dst_base = mapped.pData as *mut u8;
                // A full-width, tightly packed strip needs only one copy.
                // Otherwise keep the original row pitch across horizontal tiles.
                let source = bytes.as_ptr().add(y as usize * row_bytes + x as usize * bpp_usize);
                if copy_bytes == row_bytes && copy_bytes == dst_pitch {
                    std::ptr::copy_nonoverlapping(source, dst_base, copy_bytes * strip_h as usize);
                } else {
                    for row in 0..strip_h as usize {
                        std::ptr::copy_nonoverlapping(
                            source.add(row * row_bytes),
                            dst_base.add(row * dst_pitch),
                            copy_bytes,
                        );
                    }
                }
                textures.device_context.Unmap(&strip, 0);
                textures.device_context.CopySubresourceRegion(
                    dst,
                    0,
                    dst_left + x,
                    dst_top + y,
                    0,
                    &strip,
                    0,
                    Some(&D3D11_BOX {
                        left: 0,
                        top: 0,
                        front: 0,
                        right: strip_w,
                        bottom: strip_h,
                        back: 1,
                    }),
                );
            }
            // A long blocking Map can outlive the previous deadline.
            if cache.deadline.is_none() && !textures.fast_pool.refresh(&mut cache) {
                MutexGuard::unlocked(&mut cache, || drop(strip));
            } else if side == SMALL_SIDE {
                cache.staging.small.push_back(strip);
            } else {
                cache.staging.large.push_back(strip);
            }
            x += strip_w;
        }
        y += strip_h;
    }
}

/// Headless tests have no window loop. Keep the registration alive and run
/// exactly the submission posted by the real timer on the creating thread.
#[cfg(test)]
pub(crate) struct IdlePump {
    registration: IdleFlush,
    tasks: std::sync::mpsc::Receiver<FlushTask>,
}

#[cfg(test)]
impl IdlePump {
    pub(crate) fn new(atlas: &crate::directx_atlas::DirectXAtlas) -> Self {
        let registration = IdleFlush::default();
        let (sender, tasks) = std::sync::mpsc::channel();
        let state = atlas.state.lock();
        install(&registration, &state.backend.device_context, move |task| {
            let _ = sender.send(task);
        });
        state.backend.fast_pool.set_wake(&registration);
        Self { registration, tasks }
    }

    pub(crate) fn flush_one(&self, timeout: Duration) {
        let task = self.tasks.recv_timeout(timeout).expect("missing idle submission");
        assert!(task(), "idle flush did not run on the context owner");
        assert!(self.tasks.try_recv().is_err(), "duplicate idle submission");
        assert!(!self.registration.get().unwrap().pending.load(Ordering::Acquire));
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::time::{Duration, Instant};

    use anyhow::Result;
    use gpui::{
        AtlasBackend as _, AtlasKey, AtlasTextureKind, AtlasTile, DevicePixels, ImageId,
        PlatformAtlas as _, RenderImageParams, Size,
    };
    use windows::Win32::Graphics::{
        Direct3D::D3D_DRIVER_TYPE_WARP,
        Direct3D11::{
            D3D11_ASYNC_GETDATA_DONOTFLUSH, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
            ID3D11Asynchronous, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        },
    };
    use windows::core::Interface;

    use super::{
        MAX_MONOCHROME_POOL, MAX_POLYCHROME_POOL, MAX_POOLED_TEXTURE_BYTES, MAX_SUBPIXEL_POOL,
        LARGE_LIMIT, LARGE_SIDE, SMALL_LIMIT, STAGING_BUDGET, reset_atlas_upload_stats,
        take_atlas_upload_stats,
    };
    use crate::directx_atlas::DirectXAtlas;
    use crate::fast::layers::tests::{create_device, read_back_bgra};

    fn warp() -> (ID3D11Device, ID3D11DeviceContext) {
        create_device(D3D_DRIVER_TYPE_WARP).expect("atlas tests require a D3D11 WARP device")
    }

    fn device_size(width: i32, height: i32) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(width),
            height: DevicePixels(height),
        }
    }

    fn image_key(id: usize) -> AtlasKey {
        AtlasKey::Image(RenderImageParams {
            image_id: ImageId(id),
            frame_index: 0,
        })
    }

    fn insert_polychrome(atlas: &DirectXAtlas, id: usize, width: i32, height: i32) -> AtlasTile {
        let size = device_size(width, height);
        let bytes = vec![0u8; (width as usize) * (height as usize) * 4];
        atlas
            .get_or_insert_with(image_key(id), &mut || {
                Ok(Some((size, Cow::Borrowed(&bytes))))
            })
            .expect("allocation should succeed")
            .expect("callback returns Some")
    }

    fn d3d_texture(atlas: &DirectXAtlas, tile: &AtlasTile) -> ID3D11Texture2D {
        let lock = atlas.state.lock();
        lock.backend
            .texture(tile.texture_id)
            .expect("tile texture exists")
            .texture
            .clone()
    }

    #[test]
    fn pool_selects_smallest_fit_and_reuses_d3d_texture() {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);

        let tile_1200x600 = insert_polychrome(&atlas, 1, 1200, 600);
        let tile_700x700 = insert_polychrome(&atlas, 2, 700, 700);
        let tile_900x900 = insert_polychrome(&atlas, 3, 900, 900);

        let tex_1200x600 = d3d_texture(&atlas, &tile_1200x600);
        let tex_700x700 = d3d_texture(&atlas, &tile_700x700);
        let tex_900x900 = d3d_texture(&atlas, &tile_900x900);
        assert_ne!(tex_1200x600, tex_700x700);
        assert_ne!(tex_700x700, tex_900x900);
        assert_ne!(tex_1200x600, tex_900x900);

        atlas.remove(&image_key(1));
        atlas.remove(&image_key(2));
        atlas.remove(&image_key(3));
        {
            let lock = atlas.state.lock();
            assert_eq!(lock.backend.fast_pool.cache.lock().polychrome.len(), 3);
            assert_eq!(lock.backend.fast_pool.cache.lock().freed_bytes, 0);
        }

        // Smallest fit by byte_size for 600x600 is 700x700 (before 1200x600 and 900x900).
        let reused_small = insert_polychrome(&atlas, 4, 600, 600);
        assert_eq!(d3d_texture(&atlas, &reused_small), tex_700x700);

        // 1200x600 is too short for 800x800, so 900x900 must be selected.
        let reused_square = insert_polychrome(&atlas, 5, 800, 800);
        assert_eq!(d3d_texture(&atlas, &reused_square), tex_900x900);

        // Only 1200x600 remains pooled and cannot fit 800x800, so a new texture is created.
        let fresh_square = insert_polychrome(&atlas, 6, 800, 800);
        let tex_fresh = d3d_texture(&atlas, &fresh_square);
        assert_ne!(tex_fresh, tex_1200x600);
        assert_ne!(tex_fresh, tex_700x700);
        assert_ne!(tex_fresh, tex_900x900);
        assert_eq!(atlas.state.lock().backend.fast_pool.cache.lock().polychrome.len(), 1);
    }

    #[test]
    fn recycled_packed_pages_fit_the_backing_rows_and_grow_without_losing_pixels() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        let small = insert_polychrome(&atlas, 1, 32, 32);
        let page = d3d_texture(&atlas, &small);
        atlas.remove(&image_key(1));

        // The allocator has 1024 rows but only 256 are backed. A dedicated
        // image taller than that must not receive the recycled page.
        let tall = insert_polychrome(&atlas, 2, 800, 400);
        assert_ne!(d3d_texture(&atlas, &tall), page);
        let bytes = make_pattern_bytes(512, 256, 1);
        let first = atlas
            .get_or_insert_with(image_key(3), &mut || {
                Ok(Some((device_size(512, 256), Cow::Borrowed(&bytes))))
            })?
            .expect("packed tile");
        assert_eq!(d3d_texture(&atlas, &first), page);
        assert_eq!(atlas.texture_bytes(first.texture_id), 1024 * 256 * 4);
        insert_polychrome(&atlas, 4, 512, 256);
        let third = insert_polychrome(&atlas, 5, 512, 256);
        assert_eq!(first.texture_id, third.texture_id);
        assert_eq!(atlas.texture_bytes(first.texture_id), 1024 * 512 * 4);
        assert_tile_pixels_match(&device, &context, &atlas, &first, 512, 256, &bytes)
    }

    #[test]
    fn pool_enforces_per_kind_caps_and_tracks_overflow_bytes() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        let size = device_size(600, 600);

        let mut lock = atlas.state.lock();
        let backend = &mut lock.backend;

        assert_eq!(MAX_MONOCHROME_POOL, 4);
        assert_eq!(MAX_POLYCHROME_POOL, 8);
        assert_eq!(MAX_SUBPIXEL_POOL, 2);
        for (kind, cap, bpp) in [
            (AtlasTextureKind::Monochrome, MAX_MONOCHROME_POOL, 1usize),
            (AtlasTextureKind::Polychrome, MAX_POLYCHROME_POOL, 4usize),
            (AtlasTextureKind::Subpixel, MAX_SUBPIXEL_POOL, 4usize),
        ] {
            let overflow = 2usize;
            let count = cap + overflow;
            let bytes = vec![0u8; 600 * 600 * bpp];
            let mut tiles = Vec::with_capacity(count);
            for _ in 0..count {
                tiles.push(backend.insert(kind, false, size, &bytes)?);
            }
            for tile in tiles {
                backend.remove(tile);
            }
            let expected_overflow_bytes = overflow * 600 * 600 * bpp;
            assert_eq!(backend.fast_pool.take_freed_bytes(), expected_overflow_bytes);
            assert_eq!(backend.fast_pool.take_freed_bytes(), 0);
        }

        assert_eq!(backend.fast_pool.cache.lock().monochrome.len(), MAX_MONOCHROME_POOL);
        assert_eq!(backend.fast_pool.cache.lock().polychrome.len(), MAX_POLYCHROME_POOL);
        assert_eq!(backend.fast_pool.cache.lock().subpixel.len(), MAX_SUBPIXEL_POOL);
        Ok(())
    }

    #[test]
    fn pool_skips_textures_over_size_limit() {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);

        assert_eq!(4096 * 2048 * 4, MAX_POOLED_TEXTURE_BYTES);
        let _over_limit = insert_polychrome(&atlas, 2, 4096, 2049);
        // Isolate recycling from the timer created by the staged upload.
        atlas.state.lock().backend.fast_pool.clear();
        atlas.remove(&image_key(2));
        {
            let mut lock = atlas.state.lock();
            assert!(lock.backend.fast_pool.cache.lock().polychrome.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().deadline.is_none());
            assert_eq!(lock.backend.fast_pool.take_freed_bytes(), 4096 * 2049 * 4);
        }

        let _within_limit = insert_polychrome(&atlas, 1, 4096, 2048);
        atlas.remove(&image_key(1));
        {
            let mut lock = atlas.state.lock();
            assert_eq!(lock.backend.fast_pool.cache.lock().polychrome.len(), 1);
            assert_eq!(lock.backend.fast_pool.take_freed_bytes(), 0);
        }
    }

    #[test]
    fn pool_bounds_total_bytes_across_large_pages() {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        for id in 0..3 {
            insert_polychrome(&atlas, id, 2048, 2048);
        }
        for id in 0..3 {
            atlas.remove(&image_key(id));
        }
        let mut lock = atlas.state.lock();
        let pool = &mut lock.backend.fast_pool;
        assert_eq!(pool.cache.lock().polychrome.len(), 2);
        assert_eq!(pool.take_freed_bytes(), 16 * 1024 * 1024);
    }

    #[test]
    fn short_upload_leaves_key_and_page_available() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        let size = device_size(600, 600);
        let bytes = make_pattern_bytes(600, 600, 23);
        let short = &bytes[..bytes.len() - 1];
        let reject = || {
            assert!(atlas
                .get_or_insert_with(image_key(2), &mut || Ok(Some((size, Cow::Borrowed(short)))))
                .is_err());
        };
        reject();
        {
            let lock = atlas.state.lock();
            assert!(lock.backend.polychrome_textures.textures.is_empty());
        }
        let first = insert_polychrome(&atlas, 1, 600, 600);
        let page = d3d_texture(&atlas, &first);
        atlas.remove(&image_key(1));
        reject();
        {
            let lock = atlas.state.lock();
            let pages = &lock.backend.polychrome_textures;
            assert_eq!(pages.free_list, [first.texture_id.index as usize]);
            assert_eq!(pages.textures.len(), 1);
            assert!(pages.textures[0].is_none());
            assert_eq!(lock.backend.fast_pool.cache.lock().polychrome.len(), 1);
        }
        let tile = atlas
            .get_or_insert_with(image_key(2), &mut || Ok(Some((size, Cow::Borrowed(&bytes)))))?
            .expect("retry inserts the image");
        assert_eq!(d3d_texture(&atlas, &tile), page);
        assert_tile_pixels_match(&device, &context, &atlas, &tile, 600, 600, &bytes)
    }

    #[test]
    fn pool_and_staging_are_cleared_on_device_loss() {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);

        let count = MAX_POLYCHROME_POOL + 1;
        let first_tile = insert_polychrome(&atlas, 0, 600, 600);
        let first_tex = d3d_texture(&atlas, &first_tile);
        for id in 1..count {
            let _ = insert_polychrome(&atlas, id, 600, 600);
        }
        for id in 0..count {
            atlas.remove(&image_key(id));
        }
        {
            let lock = atlas.state.lock();
            assert_eq!(lock.backend.fast_pool.cache.lock().polychrome.len(), MAX_POLYCHROME_POOL);
            assert!(!lock.backend.fast_pool.cache.lock().staging.large.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().staging.large.len() <= LARGE_LIMIT);
            assert_eq!(lock.backend.fast_pool.cache.lock().freed_bytes, 600 * 600 * 4);
        }
        let _small = insert_polychrome(&atlas, count, 256, 256);
        assert!(!atlas.state.lock().backend.fast_pool.cache.lock().staging.small.is_empty());

        let (new_device, new_context) = warp();
        atlas.handle_device_lost(&new_device, &new_context);
        assert_eq!(atlas.state.lock().backend.device_context, new_context);
        {
            let lock = atlas.state.lock();
            assert!(lock.backend.fast_pool.cache.lock().monochrome.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().polychrome.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().subpixel.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().staging.large.is_empty());
            assert!(lock.backend.fast_pool.cache.lock().staging.small.is_empty());
            assert_eq!(lock.backend.fast_pool.cache.lock().staging.bytes(), 0);
            assert_eq!(lock.backend.fast_pool.cache.lock().freed_bytes, 0);
        }

        let after_loss = insert_polychrome(&atlas, 100, 600, 600);
        assert_ne!(d3d_texture(&atlas, &after_loss), first_tex);
        assert!(!atlas.state.lock().backend.fast_pool.cache.lock().staging.large.is_empty());
    }

    // Smoke check only. WARP may submit before Flush, and this event cannot
    // prove that the driver has reclaimed memory. Poll without submitting.
    fn mark_uploads(context: &ID3D11DeviceContext) -> Result<ID3D11Asynchronous> {
        let desc = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut query = None;
        unsafe { context.GetDevice()?.CreateQuery(&desc, Some(&mut query))? };
        let query = query.expect("event query");
        unsafe { context.End(&query) };
        Ok(query.cast()?)
    }

    fn assert_submitted(context: &ID3D11DeviceContext, marker: &ID3D11Asynchronous) -> Result<()> {
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            // As in headless.rs, preserve S_FALSE. Null data asks only for status.
            let status = unsafe {
                (Interface::vtable(context).GetData)(
                    context.as_raw(),
                    marker.as_raw(),
                    std::ptr::null_mut(),
                    0,
                    D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
                )
            };
            status.ok()?;
            if status == windows::Win32::Foundation::S_OK {
                return Ok(());
            }
            assert!(Instant::now() < limit, "atlas uploads were not submitted");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn fill_cache(atlas: &DirectXAtlas) -> Result<()> {
        let mut lock = atlas.state.lock();
        let backend = &mut lock.backend;
        for (kind, bpp) in [
            (AtlasTextureKind::Monochrome, 1),
            (AtlasTextureKind::Polychrome, 4),
            (AtlasTextureKind::Subpixel, 4),
        ] {
            let bytes = vec![0; 600 * 600 * bpp];
            let tile = backend.insert(kind, false, device_size(600, 600), &bytes)?;
            backend.remove(tile);
        }
        let small = backend.insert(AtlasTextureKind::Polychrome, true, device_size(1, 1), &[0; 4])?;
        backend.remove(small);
        assert_eq!(
            backend.fast_pool.retained_bytes(),
            (600 * 600 * 9 + 1024 * 256 * 4, (256 * 256 + 640 * 640) * 4)
        );
        Ok(())
    }

    fn wait_for_idle(atlas: &DirectXAtlas) {
        let limit = Instant::now() + super::IDLE_TIMEOUT + Duration::from_secs(5);
        while atlas.state.lock().backend.fast_pool.retained_bytes() != (0, 0)
            && Instant::now() < limit
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_released(atlas);
    }

    fn assert_released(atlas: &DirectXAtlas) {
        let lock = atlas.state.lock();
        let pool = &lock.backend.fast_pool;
        assert_eq!(pool.retained_bytes(), (0, 0));
        let cache = pool.cache.lock();
        assert!(cache.monochrome.is_empty());
        assert!(cache.polychrome.is_empty());
        assert!(cache.subpixel.is_empty());
        assert!(cache.staging.small.is_empty());
        assert!(cache.staging.large.is_empty());
        assert!(cache.deadline.is_none());
    }

    #[test]
    fn only_future_deadlines_rearm_the_timer() {
        let now = Instant::now();
        let later = now + Duration::from_millis(1);
        assert_eq!(super::remaining(later, now), Some(Duration::from_millis(1)));
        assert_eq!(super::remaining(now, now), None);
        assert_eq!(super::remaining(now, later), None);
    }

    #[test]
    fn idle_without_frames_releases_cache_and_next_upload_is_exact() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        fill_cache(&atlas)?;
        let old = atlas.state.lock().backend.fast_pool.cache.lock().polychrome[0].texture.clone();
        let pump = super::IdlePump::new(&atlas);
        let marker = mark_uploads(&context)?;
        wait_for_idle(&atlas);
        pump.flush_one(Duration::from_secs(5));
        assert_submitted(&context, &marker)?;

        let bytes = make_pattern_bytes(600, 600, 17);
        let tile = atlas.state.lock().backend.insert(
            AtlasTextureKind::Polychrome,
            true,
            device_size(600, 600),
            &bytes,
        )?;
        assert_ne!(d3d_texture(&atlas, &tile), old);
        assert_tile_pixels_match(&device, &context, &atlas, &tile, 600, 600, &bytes)
    }

    #[test]
    fn idle_release_without_a_hook_needs_no_context() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        fill_cache(&atlas)?;
        assert!(atlas.state.lock().backend.fast_pool.cache.lock().wake.upgrade().is_none());
        wait_for_idle(&atlas);
        Ok(())
    }

    #[test]
    fn idle_submissions_coalesce_per_device_and_expire_with_it() {
        use std::sync::Arc;

        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        let pump = super::IdlePump::new(&atlas);
        let wake = Arc::downgrade(&pump.registration);
        super::request_flush(wake.clone());
        super::request_flush(wake.clone());
        pump.flush_one(Duration::ZERO);

        super::request_flush(wake.clone());
        let task = pump.tasks.try_recv().expect("later release must rearm");
        assert!(!std::thread::spawn(task).join().unwrap());

        super::request_flush(wake.clone());
        let stale = pump.tasks.try_recv().expect("queued before device loss");
        drop(pump.registration);
        assert!(!stale());
        super::request_flush(wake);
        assert!(pump.tasks.try_recv().is_err());
    }

    #[test]
    fn glyph_uploads_do_not_extend_the_color_cache_deadline() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        fill_cache(&atlas)?;
        let mut lock = atlas.state.lock();
        let backend = &mut lock.backend;
        let deadline = Instant::now() + super::IDLE_TIMEOUT / 2;
        backend.fast_pool.cache.lock().deadline = Some(deadline);
        for (kind, bpp) in [
            (AtlasTextureKind::Monochrome, 1),
            (AtlasTextureKind::Subpixel, 4),
        ] {
            backend.insert(kind, false, device_size(1, 1), &[0; 4][..bpp])?;
            assert_eq!(backend.fast_pool.cache.lock().deadline, Some(deadline));
        }
        backend.insert(AtlasTextureKind::Polychrome, true, device_size(1, 1), &[0; 4])?;
        assert!(backend.fast_pool.cache.lock().deadline.unwrap() > deadline);
        Ok(())
    }

    #[test]
    fn uploads_keep_the_cache_alive_past_the_first_wake() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        fill_cache(&atlas)?;
        let start = Instant::now();
        // Packed uploads use the 1024 page and leave the 600 page in the pool.
        for id in 0..6 {
            std::thread::sleep(Duration::from_secs(1));
            insert_polychrome(&atlas, id, 32, 32);
            let lock = atlas.state.lock();
            let cache = lock.backend.fast_pool.cache.lock();
            assert_eq!(cache.polychrome.len(), 1);
            assert_eq!(cache.staging.large.len(), 1);
        }
        assert!(start.elapsed() > super::IDLE_TIMEOUT);
        Ok(())
    }

    #[test]
    fn minimize_releases_cache_but_preserves_live_tiles() -> Result<()> {
        use windows::Win32::Graphics::Dxgi::IDXGIDevice;

        let (device, device_context) = warp();
        let adapter = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()? };
        let devices = crate::directx_devices::DirectXDevices {
            dxgi_factory: unsafe { adapter.GetParent()? },
            adapter: adapter.cast()?,
            device,
            device_context,
        };
        let mut renderer =
            crate::D3D11Renderer::new_offscreen(&devices, crate::FontRenderingParams::default())?;
        fill_cache(&renderer.atlas)?;
        let tile = insert_polychrome(&renderer.atlas, 0, 1100, 600);
        let live = d3d_texture(&renderer.atlas, &tile);
        let marker = mark_uploads(&devices.device_context)?;
        crate::fast::release_tiles(&mut renderer);
        assert_released(&renderer.atlas);
        assert_submitted(&devices.device_context, &marker)?;
        assert_eq!(d3d_texture(&renderer.atlas, &tile), live);
        Ok(())
    }

    fn make_pattern_bytes(width: i32, height: i32, seed: i32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for y in 0..height {
            for x in 0..width {
                bytes.push(((x + seed) & 0xff) as u8);
                bytes.push(((y + seed * 3) & 0xff) as u8);
                bytes.push(((x >> 8) ^ (y >> 8) ^ seed) as u8);
                bytes.push(((x + y + seed) | 1) as u8);
            }
        }
        bytes
    }

    fn assert_tile_pixels_match(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        atlas: &DirectXAtlas,
        tile: &AtlasTile,
        width: i32,
        height: i32,
        bytes: &[u8],
    ) -> Result<()> {
        let texture = d3d_texture(atlas, tile);

        let (tex_w, readback) = read_back_bgra(device, context, &texture)?;

        let ox = tile.bounds.origin.x.0 as usize;
        let oy = tile.bounds.origin.y.0 as usize;
        for y in 0..(height as usize) {
            let src_start = y * (width as usize) * 4;
            let dst_start = ((oy + y) * tex_w + ox) * 4;
            assert_eq!(
                &readback[dst_start..dst_start + (width as usize) * 4],
                &bytes[src_start..src_start + (width as usize) * 4],
                "mismatch at row {y}"
            );
        }
        Ok(())
    }

    #[test]
    fn staging_upload_writes_exact_pixels_across_multiple_strips() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        let width = (LARGE_SIDE as i32) + 76;
        let height = (LARGE_SIDE as i32) + 44;
        let bytes = make_pattern_bytes(width, height, 0);

        let tile = {
            let mut lock = atlas.state.lock();
            lock.backend
                .insert(AtlasTextureKind::Polychrome, true, device_size(width, height), &bytes)?
        };
        {
            let lock = atlas.state.lock();
            let ring_len = lock.backend.fast_pool.cache.lock().staging.large.len();
            assert!((1..=LARGE_LIMIT).contains(&ring_len));
        }
        assert_tile_pixels_match(&device, &context, &atlas, &tile, width, height, &bytes)
    }

    #[test]
    fn staging_ring_overflow_waits_in_submission_order_with_exact_pixels() -> Result<()> {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        // Submit A, B, reuse A after readback, then grow. B must be
        // waited on first, followed by A, not the first newly added strip.
        let first = insert_polychrome(&atlas, 1, 600, 600);
        let a = {
            let lock = atlas.state.lock();
            let staging = &mut lock.backend.fast_pool.cache.lock().staging;
            staging.force_busy = true;
            staging.large[0].clone()
        };
        insert_polychrome(&atlas, 2, 600, 600);
        read_back_bgra(&device, &context, &d3d_texture(&atlas, &first))?;
        let b = {
            let lock = atlas.state.lock();
            let staging = &mut lock.backend.fast_pool.cache.lock().staging;
            staging.force_busy = false;
            staging.large[1].clone()
        };
        insert_polychrome(&atlas, 3, 600, 600);
        {
            let lock = atlas.state.lock();
            let staging = &mut lock.backend.fast_pool.cache.lock().staging;
            assert_eq!(staging.large.len(), 2);
            assert_eq!(staging.large[0], b);
            assert_eq!(staging.large[1], a);
            staging.force_busy = true;
        }
        reset_atlas_upload_stats();

        let large_w = (LARGE_SIDE as i32) * 2 + 52;
        let large_h = (LARGE_SIDE as i32) * 2 + 88;
        let large_bytes = make_pattern_bytes(large_w, large_h, 7);
        let tile_large = {
            let mut lock = atlas.state.lock();
            lock.backend.insert(
                AtlasTextureKind::Polychrome,
                true,
                device_size(large_w, large_h),
                &large_bytes,
            )?
        };

        // Nine tiles above plus one full image fill all twelve strips.
        insert_polychrome(&atlas, 4, 600, 600);
        let waited_bytes = make_pattern_bytes(600, 600, 11);
        let waited = atlas.state.lock().backend.insert(
            AtlasTextureKind::Polychrome,
            true,
            device_size(600, 600),
            &waited_bytes,
        )?;
        {
            let lock = atlas.state.lock();
            let staging = &lock.backend.fast_pool.cache.lock().staging;
            assert_eq!(staging.large.len(), 12);
            assert_eq!(staging.large.back(), Some(&b));
            assert_eq!(staging.large.front(), Some(&a));
        }
        let small_w = 600;
        let small_h = 600;
        let small_bytes = make_pattern_bytes(small_w, small_h, 19);
        let tile_small = {
            let mut lock = atlas.state.lock();
            lock.backend.insert(
                AtlasTextureKind::Polychrome,
                true,
                device_size(small_w, small_h),
                &small_bytes,
            )?
        };

        {
            let lock = atlas.state.lock();
            let ring_len = lock.backend.fast_pool.cache.lock().staging.large.len();
            assert!((1..=LARGE_LIMIT).contains(&ring_len));
        }
        {
            let lock = atlas.state.lock();
            let staging = &lock.backend.fast_pool.cache.lock().staging;
            assert_eq!(staging.large.back(), Some(&a));
            assert_eq!(staging.bytes(), 12 * 640 * 640 * 4);
        }
        let stats = take_atlas_upload_stats();
        assert_eq!(stats.strip_waits, 2);
        assert_eq!(stats.strips_busy, 10 + 2 * 12);
        assert_eq!(stats.strip_hits, 12);
        assert_eq!(stats.fallback_calls, 0);
        assert_eq!(stats.fallback_bytes, 0);
        assert!(stats.strips_busy >= stats.strip_waits * (LARGE_LIMIT as u64));

        assert_tile_pixels_match(&device, &context, &atlas, &waited, 600, 600, &waited_bytes)?;
        assert_tile_pixels_match(
            &device,
            &context,
            &atlas,
            &tile_large,
            large_w,
            large_h,
            &large_bytes,
        )?;
        assert_tile_pixels_match(
            &device,
            &context,
            &atlas,
            &tile_small,
            small_w,
            small_h,
            &small_bytes,
        )
    }

    #[test]
    fn staging_tiers_share_one_byte_budget() {
        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        atlas.state.lock().backend.fast_pool.cache.lock().staging.force_busy = true;
        reset_atlas_upload_stats();
        for id in 0..48 {
            insert_polychrome(&atlas, id, 256, 256);
        }
        let stats = take_atlas_upload_stats();
        assert_eq!((stats.strip_hits, stats.strip_waits, stats.fallback_calls), (48, 0, 0));
        for id in 48..54 {
            insert_polychrome(&atlas, id, 600, 600);
        }
        let lock = atlas.state.lock();
        let staging = &lock.backend.fast_pool.cache.lock().staging;
        assert_eq!(staging.small.len(), SMALL_LIMIT);
        assert_eq!(staging.large.len(), 5);
        assert!(staging.bytes() <= STAGING_BUDGET);
        let stats = take_atlas_upload_stats();
        assert_eq!((stats.strip_hits, stats.strip_waits, stats.fallback_calls), (6, 1, 0));
    }

    #[test]
    fn test_staging_switch_bypasses_staging_ring() {
        let renderer = crate::D3D11HeadlessRenderer::new().expect("headless renderer");
        struct StagingReset<'a>(&'a crate::D3D11HeadlessRenderer);
        impl Drop for StagingReset<'_> {
            fn drop(&mut self) {
                let _ = self.0.set_polychrome_staging_for_test(true);
            }
        }
        let _reset = StagingReset(&renderer);

        let (device, context) = warp();
        let atlas = DirectXAtlas::new(&device, &context);
        assert!(renderer.set_polychrome_staging_for_test(false));
        renderer.reset_atlas_upload_stats_for_test();
        let _tile_unstaged = insert_polychrome(&atlas, 1, 600, 600);
        {
            let lock = atlas.state.lock();
            assert!(lock.backend.fast_pool.cache.lock().staging.large.is_empty());
            assert_eq!(lock.backend.fast_pool.cache.lock().staging.bytes(), 0);
        }
        assert_eq!(renderer.take_atlas_upload_stats_for_test(), (0, 0, 0, 0, 0));

        atlas.remove(&image_key(1));
        assert_eq!(atlas.state.lock().backend.fast_pool.retained_bytes(), (600 * 600 * 4, 0));
        let pump = super::IdlePump::new(&atlas);
        let marker = mark_uploads(&context).expect("mark unstaged upload");
        wait_for_idle(&atlas);
        pump.flush_one(Duration::from_secs(5));
        assert_submitted(&context, &marker).expect("submit unstaged upload");

        assert!(renderer.set_polychrome_staging_for_test(true));
        renderer.reset_atlas_upload_stats_for_test();
        let _tile_staged = insert_polychrome(&atlas, 2, 600, 600);
        assert_eq!(super::UPLOAD_STATS.with(|stats| stats.get().strip_hits), 1);
        insert_polychrome(&atlas, 3, 600, 600);
        insert_polychrome(&atlas, 4, 600, 600);
        assert!(!atlas.state.lock().backend.fast_pool.cache.lock().staging.large.is_empty());
        let (hits, waits, _busy, fallbacks, fallback_bytes) =
            renderer.take_atlas_upload_stats_for_test();
        assert_eq!((hits, waits, fallbacks, fallback_bytes), (3, 0, 0, 0));
    }
}
