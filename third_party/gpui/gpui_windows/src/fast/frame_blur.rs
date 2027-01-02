use std::ops::Range;

use anyhow::{Context as _, Result};
use gpui::{AtlasTextureId, PrimitiveBatch, Quad, Scene};
use smallvec::SmallVec;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX,
        D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};
use windows_core::Interface;

use crate::fast::frame::Target;

const FRAMES_KEPT_UNUSED: u32 = 8;
const PANEL_COPY_STEP: u32 = 64;
const PANEL_COPY_MIPS: u32 = 5;

#[derive(Default)]
pub(crate) struct FrameBlur {
    copy: Option<StripCopy>,
    unused_frames: u32,
    panel: Option<StripCopy>,
    panel_unused_frames: u32,
}

struct StripCopy {
    texture: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    desc: D3D11_TEXTURE2D_DESC,
}

fn strip(quad: &Quad, frame_height: u32) -> Option<Range<u32>> {
    let limit = frame_height as f32;
    let top = quad.bounds.top().0.floor().clamp(0., limit) as u32;
    let bottom = quad.bounds.bottom().0.ceil().clamp(0., limit) as u32;
    (bottom > top).then_some(top..bottom)
}

fn panel_area(quad: &Quad, width: u32, height: u32) -> Option<[u32; 4]> {
    let across = |value: f32| value.clamp(0., width as f32) as u32;
    let down = |value: f32| value.clamp(0., height as f32) as u32;
    let [left, right] = [
        across(quad.bounds.left().0.floor()),
        across(quad.bounds.right().0.ceil()),
    ];
    let [top, bottom] = [
        down(quad.bounds.top().0.floor()),
        down(quad.bounds.bottom().0.ceil()),
    ];
    (right > left && bottom > top).then_some([left, top, right, bottom])
}

fn bound_frame(target: &Target<'_>) -> Result<(ID3D11Texture2D, D3D11_TEXTURE2D_DESC)> {
    let mut bound = [None];
    unsafe {
        target
            .device_context
            .OMGetRenderTargets(Some(&mut bound), None)
    };
    let [bound] = bound;
    let bound = bound.context("a frame blur needs a render target")?;
    let frame: ID3D11Texture2D = unsafe { bound.GetResource() }?.cast()?;
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { frame.GetDesc(&mut desc) };
    Ok((frame, desc))
}

impl FrameBlur {
    pub(crate) fn begin_frame(&mut self) {
        self.unused_frames = self.unused_frames.saturating_add(1);
        if self.unused_frames > FRAMES_KEPT_UNUSED {
            self.copy = None;
        }
        self.panel_unused_frames = self.panel_unused_frames.saturating_add(1);
        if self.panel_unused_frames > FRAMES_KEPT_UNUSED {
            self.panel = None;
        }
    }

    pub(crate) fn copy_panel(
        &mut self,
        target: &Target<'_>,
        quad: &Quad,
    ) -> Result<Option<&Option<ID3D11ShaderResourceView>>> {
        let (frame, desc) = bound_frame(target)?;
        let Some([left, top, right, bottom]) = panel_area(quad, desc.Width, desc.Height) else {
            return Ok(None);
        };
        self.panel_unused_frames = 0;
        let (width, height) = (
            (right - left).next_multiple_of(PANEL_COPY_STEP),
            (bottom - top).next_multiple_of(PANEL_COPY_STEP),
        );
        let kept = self.panel.take().filter(|kept| {
            kept.desc.Width == width
                && kept.desc.Height == height
                && kept.desc.Format == desc.Format
        });
        let copy = match kept {
            Some(kept) => kept,
            None => StripCopy::with_mips(target, &desc, [width, height], PANEL_COPY_MIPS)?,
        };
        let source = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        unsafe {
            target.device_context.CopySubresourceRegion(
                &copy.texture,
                0,
                0,
                0,
                0,
                &frame,
                0,
                Some(&source),
            );
            if let Some(view) = copy.view.as_ref() {
                target.device_context.GenerateMips(view);
            }
        }
        Ok(Some(&self.panel.insert(copy).view))
    }

    pub(crate) fn copy(
        &mut self,
        target: &Target<'_>,
        quad: &Quad,
    ) -> Result<Option<&Option<ID3D11ShaderResourceView>>> {
        let (frame, desc) = bound_frame(target)?;
        let Some(strip) = strip(quad, desc.Height) else {
            return Ok(None);
        };
        self.unused_frames = 0;
        let kept = self.copy.take().filter(|kept| {
            kept.desc.Width == desc.Width
                && kept.desc.Height >= strip.len() as u32
                && kept.desc.Format == desc.Format
        });
        let copy = match kept {
            Some(kept) => kept,
            None => StripCopy::new(target, &desc, strip.len() as u32)?,
        };
        let source = D3D11_BOX {
            left: 0,
            top: strip.start,
            front: 0,
            right: desc.Width,
            bottom: strip.end,
            back: 1,
        };
        unsafe {
            target.device_context.CopySubresourceRegion(
                &copy.texture,
                0,
                0,
                0,
                0,
                &frame,
                0,
                Some(&source),
            )
        };
        Ok(Some(&self.copy.insert(copy).view))
    }
}

impl StripCopy {
    fn new(target: &Target<'_>, frame: &D3D11_TEXTURE2D_DESC, height: u32) -> Result<Self> {
        Self::with_mips(target, frame, [frame.Width, height], 1)
    }

    fn with_mips(
        target: &Target<'_>,
        frame: &D3D11_TEXTURE2D_DESC,
        [width, height]: [u32; 2],
        mips: u32,
    ) -> Result<Self> {
        let (binds, misc) = if mips > 1 {
            (
                D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0,
                D3D11_RESOURCE_MISC_GENERATE_MIPS.0,
            )
        } else {
            (D3D11_BIND_SHADER_RESOURCE.0, 0)
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: mips,
            ArraySize: 1,
            Format: frame.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: binds as u32,
            MiscFlags: misc as u32,
            ..Default::default()
        };
        let (mut texture, mut view) = (None, None);
        unsafe {
            target
                .device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("frame blur copy")?;
            target
                .device
                .CreateShaderResourceView(&texture, None, Some(&mut view))?;
            Ok(Self {
                texture,
                view,
                desc,
            })
        }
    }
}

pub(crate) fn is_blur(quad: &Quad) -> bool {
    quad.background.frame_blur_radius().is_some()
}

pub(crate) fn contains(scene: &Scene) -> bool {
    scene.quads.iter().any(is_blur)
        || scene
            .layers
            .frames
            .iter()
            .filter(|frame| frame.tile_size == 0)
            .filter_map(|frame| frame.content.scene())
            .any(contains)
}

pub(crate) fn group_contains(scene: &Scene, texture: AtlasTextureId) -> bool {
    crate::fast::rounded_clip::group(scene, texture)
        .and_then(|group| group.content.scene())
        .is_some_and(contains)
}

pub(crate) fn first_order(scene: &Scene) -> Option<u32> {
    let quads = scene.quads.iter().filter(|quad| is_blur(quad));
    let groups = scene
        .polychrome_sprites
        .iter()
        .filter(|sprite| group_contains(scene, sprite.tile.texture_id));
    quads
        .map(|quad| quad.order)
        .chain(groups.map(|sprite| sprite.order))
        .min()
}

pub(crate) fn opaque_runs(scene: &Scene, blurs: bool) -> SmallVec<[Range<u32>; 3]> {
    let mut runs = SmallVec::new();
    if !blurs {
        runs.push(0..scene.quads.len() as u32);
        return runs;
    }
    let (mut start, mut cursor) = (0, 0);
    let mut cut = |at: u32| runs.push(std::mem::replace(&mut start, at)..at);
    for batch in scene.batches() {
        match batch {
            PrimitiveBatch::Quads(range) => {
                for index in range.clone().filter(|index| is_blur(&scene.quads[*index])) {
                    cut(index as u32);
                }
                cursor = range.end as u32;
            }
            PrimitiveBatch::PolychromeSprites { texture_id, .. }
                if group_contains(scene, texture_id) =>
            {
                cut(cursor)
            }
            _ => {}
        }
    }
    cut(scene.quads.len() as u32);
    runs
}
