// Modified by Longbridge for gpui-fast.
//! Rounded scopes evaluate a geometry texture of padding edges directly in
//! the colour shader. Each child appends its geometry and restores
//! the enclosing stack afterward; no mask render targets or passes are needed.

use std::slice;

use anyhow::{Context as _, Result};
use gpui::{AtlasTextureId, LayerFrame, Scene};
use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
        D3D11_CPU_ACCESS_WRITE, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
        D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DYNAMIC,
        D3D11_USAGE_IMMUTABLE, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
        ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_SAMPLE_DESC},
};

use crate::directx_renderer::DirectXRenderPipelines;
use crate::fast::frame::{FrameState, Target, draw_scene_masked, upload};

pub(crate) fn group(scene: &Scene, texture: AtlasTextureId) -> Option<&LayerFrame> {
    if texture.index < 0xF100_0000 {
        return None;
    }
    let key = texture.index - 0xF000_0000;
    scene
        .layers
        .frames
        .iter()
        .find(|frame| frame.key.0 == key && frame.tile_size == 0)
}

#[derive(Default)]
pub(crate) struct Masks {
    device: Option<ID3D11Device>,
    flags: Option<ID3D11Buffer>,
    cache: Vec<Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>>,
    clips: Vec<Clip>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Clip {
    bounds: [f32; 4],
    horizontal: [f32; 4],
    vertical: [f32; 4],
}

impl Masks {
    fn for_device(&mut self, device: &ID3D11Device) {
        if self.device.as_ref() != Some(device) {
            *self = Self {
                device: Some(device.clone()),
                ..Default::default()
            };
        }
    }

    /// The clip stack as a texture of one row per clip. ps_4_1 does not
    /// support StructuredBuffer; three full-precision texels per edge keep the
    /// geometry. Stacks up to `CACHED_DEPTHS` deep reuse one dynamic texture
    /// per depth, rewritten each draw; deeper ones get a texture of their own.
    fn clip_view(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Result<ID3D11ShaderResourceView> {
        anyhow::ensure!(!self.clips.is_empty(), "rounded clip stack is empty");
        let depth = self.clips.len();
        if depth > CACHED_DEPTHS {
            let (_, view) = clip_texture(device, depth, Some(&self.clips))?;
            return Ok(view);
        }
        if self.cache.len() < depth {
            self.cache.resize_with(depth, || None);
        }
        let (texture, view) = match &mut self.cache[depth - 1] {
            Some(entry) => entry,
            empty => empty.insert(clip_texture(device, depth, None)?),
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            context.Map(&*texture, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let row_bytes = std::mem::size_of::<Clip>();
            let dst_base = mapped.pData.cast::<u8>();
            for (row, clip) in self.clips.iter().enumerate() {
                std::ptr::copy_nonoverlapping(
                    (clip as *const Clip).cast::<u8>(),
                    dst_base.add(row * pitch),
                    row_bytes,
                );
            }
            context.Unmap(&*texture, 0);
        }
        Ok(view.clone())
    }
}

/// Clip stacks up to this deep keep a reused texture; real interfaces nest a
/// few rounded clips, so this bounds the cache at a few kilobytes.
const CACHED_DEPTHS: usize = 32;

/// A texture of `depth` clip rows: dynamic and empty for the cache, or
/// immutable holding `clips`.
fn clip_texture(
    device: &ID3D11Device,
    depth: usize,
    clips: Option<&[Clip]>,
) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
    let (usage, cpu_access) = if clips.is_some() {
        (D3D11_USAGE_IMMUTABLE, 0)
    } else {
        (D3D11_USAGE_DYNAMIC, D3D11_CPU_ACCESS_WRITE.0 as u32)
    };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 3,
        Height: u32::try_from(depth)?,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: usage,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: cpu_access,
        ..Default::default()
    };
    let data = clips.map(|clips| D3D11_SUBRESOURCE_DATA {
        pSysMem: clips.as_ptr().cast(),
        SysMemPitch: std::mem::size_of::<Clip>() as u32,
        ..Default::default()
    });
    let mut texture = None;
    let mut view = None;
    unsafe {
        device.CreateTexture2D(
            &desc,
            data.as_ref().map(|d| d as *const _),
            Some(&mut texture),
        )?;
        let texture = texture.context("clip geometry texture")?;
        device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        Ok((texture, view.context("clip geometry view")?))
    }
}

pub(crate) fn begin_frame(masks: &mut Masks) {
    masks.clips.clear();
}

pub(crate) fn bind(
    target: &Target<'_>,
    masks: &mut Masks,
    view: Option<&ID3D11ShaderResourceView>,
) -> Result<()> {
    masks.for_device(target.device);
    if view.is_some() && masks.flags.is_none() {
        let values = [1u32, 0, 0, 0];
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: 16,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: values.as_ptr().cast(),
            ..Default::default()
        };
        unsafe {
            target
                .device
                .CreateBuffer(&desc, Some(&data), Some(&mut masks.flags))?;
        }
    }
    let flags = if view.is_some() {
        masks.flags.clone()
    } else {
        None
    };
    unsafe {
        target
            .device_context
            .PSSetConstantBuffers(2, Some(slice::from_ref(&flags)));
        target
            .device_context
            .PSSetShaderResources(15, Some(slice::from_ref(&view.cloned())));
    }
    Ok(())
}

pub(crate) fn draw_group(
    target: &Target<'_>,
    pipelines: &mut DirectXRenderPipelines,
    frame: &mut FrameState,
    group: &LayerFrame,
    sprite: &gpui::PolychromeSprite,
    parent_mask: Option<&ID3D11ShaderResourceView>,
) -> Result<()> {
    let child = group.content.scene().context("rounded clip content")?;
    let radii = child
        .layers
        .frames
        .iter()
        .find(|frame| frame.key.0 == u32::MAX)
        .context("rounded clip geometry")?
        .background;
    frame.rounded_masks.for_device(target.device);
    let b = sprite.bounds;
    let r = sprite.corner_radii;
    frame.rounded_masks.clips.push(Clip {
        bounds: [b.origin.x.0, b.origin.y.0, b.right().0, b.bottom().0],
        horizontal: [
            r.top_left.0,
            r.top_right.0,
            r.bottom_right.0,
            r.bottom_left.0,
        ],
        vertical: [radii.r, radii.g, radii.b, radii.a],
    });
    let result = (|| {
        let view = frame
            .rounded_masks
            .clip_view(target.device, target.device_context)?;
        let context = target.device_context;
        let content_target = Target {
            device: target.device,
            device_context: context,
            atlas: target.atlas,
            globals: target.globals,
            // The content is drawn at the group's depth, no pre-pass.
            depth_scale: None,
        };
        // Under the parent's depth buffer, the content is drawn at the
        // group's depth with its quad pass drawing opaque rectangles (no
        // opaque pre-pass: it could not be masked); its globals say so.
        let depth = frame.group_depth;
        let viewport = group_globals(target, depth, true)?;
        upload(&content_target, pipelines, child)?;
        let drawn = draw_scene_masked(&content_target, pipelines, frame, child, Some(&view));
        if let Some(viewport) = viewport {
            restore_globals(target, &viewport)?;
        }
        drawn
    })();
    frame.rounded_masks.clips.pop();
    bind(target, &mut frame.rounded_masks, parent_mask)?;
    frame.state.forget();
    result
}

/// Writes the frame globals for a group's content drawn under a depth buffer
/// at `depth`: its quad pass draws opaque rectangles. Returns the parent's
/// viewport to restore; `None` (nothing written) without a depth buffer,
/// where the globals already say so (layer tiles).
fn group_globals(
    target: &Target<'_>,
    depth: Option<f32>,
    draws_opaque: bool,
) -> Result<Option<windows::Win32::Graphics::Direct3D11::D3D11_VIEWPORT>> {
    let Some(depth) = depth else {
        return Ok(None);
    };
    let context = target.device_context;
    let mut count = 1;
    let mut viewport = [windows::Win32::Graphics::Direct3D11::D3D11_VIEWPORT::default()];
    unsafe { context.RSGetViewports(&mut count, Some(viewport.as_mut_ptr())) };
    let viewport = viewport[0];
    crate::fast::globals::write_globals(
        target.globals,
        context,
        &[target
            .globals
            .scene_globals([viewport.Width, viewport.Height], 0., draws_opaque)],
    )?;
    let at_depth = windows::Win32::Graphics::Direct3D11::D3D11_VIEWPORT {
        MinDepth: depth,
        MaxDepth: depth,
        ..viewport
    };
    unsafe { context.RSSetViewports(Some(slice::from_ref(&at_depth))) };
    Ok(Some(viewport))
}

/// Restores the frame globals and viewport [`group_globals`] replaced.
fn restore_globals(
    target: &Target<'_>,
    viewport: &windows::Win32::Graphics::Direct3D11::D3D11_VIEWPORT,
) -> Result<()> {
    let params = target.globals.scene_globals(
        [viewport.Width, viewport.Height],
        target.depth_scale.unwrap_or(0.0),
        false,
    );
    crate::fast::globals::write_globals(target.globals, target.device_context, &[params])?;
    unsafe {
        target
            .device_context
            .RSSetViewports(Some(slice::from_ref(viewport)))
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::{CACHED_DEPTHS, Clip, Masks};
    use crate::fast::globals::tests::create_device;

    fn clip(x: f32) -> Clip {
        Clip {
            bounds: [x, 0.0, x + 10.0, 10.0],
            horizontal: [2.0; 4],
            vertical: [2.0; 4],
        }
    }

    #[test]
    fn clip_views_are_reused_per_depth_and_dropped_with_the_device() -> Result<()> {
        let Some((device, context)) = create_device() else {
            return Ok(());
        };
        let mut masks = Masks::default();
        masks.for_device(&device);
        masks.clips.push(clip(0.0));
        let outer = masks.clip_view(&device, &context)?;
        masks.clips[0] = clip(5.0);
        assert_eq!(masks.clip_view(&device, &context)?, outer);

        masks.clips.push(clip(1.0));
        let nested = masks.clip_view(&device, &context)?;
        assert_ne!(nested, outer);
        masks.clips.pop();
        assert_eq!(masks.clip_view(&device, &context)?, outer);

        masks.clips = (0..=CACHED_DEPTHS).map(|i| clip(i as f32)).collect();
        let deep = masks.clip_view(&device, &context)?;
        assert_ne!(masks.clip_view(&device, &context)?, deep);
        assert_eq!(masks.cache.len(), 2);

        let Some((other, other_context)) = create_device() else {
            return Ok(());
        };
        masks.for_device(&other);
        assert!(masks.cache.is_empty());
        masks.clips.push(clip(0.0));
        assert_ne!(masks.clip_view(&other, &other_context)?, outer);
        Ok(())
    }
}
