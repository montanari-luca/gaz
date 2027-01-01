use std::rc::Rc;

use ardia_theme::new_tab_background::{Background, Raster};
use gpui::{Bounds, DevicePixels, DynamicTexture, Pixels, Window, point, size};

const BYTES: usize = 4;

pub(super) struct Sheet {
    texture: DynamicTexture,
    pub(super) background: &'static str,
    pub(super) pixels: (usize, usize),
}

fn device((width, height): (usize, usize)) -> Option<gpui::Size<DevicePixels>> {
    Some(size(
        DevicePixels(i32::try_from(width).ok()?),
        DevicePixels(i32::try_from(height).ok()?),
    ))
}

fn row((width, _): (usize, usize)) -> Option<u32> {
    u32::try_from(width * BYTES).ok()
}

impl Sheet {
    pub(super) fn new(
        background: &Background,
        raster: Raster,
        bytes: &[u8],
        window: &mut Window,
    ) -> Option<Rc<Sheet>> {
        let pixels = raster.size();
        let texture = window
            .create_dynamic_texture(device(pixels)?, bytes, row(pixels)?)
            .ok()?;
        Some(Rc::new(Sheet {
            texture,
            background: background.id,
            pixels,
        }))
    }

    pub(super) fn shows(&self, background: &Background, raster: Raster) -> bool {
        self.background == background.id && self.pixels == raster.size()
    }

    pub(super) fn refill(&self, bytes: &[u8], window: &mut Window) {
        if let (Some(whole), Some(row)) = (device(self.pixels), row(self.pixels)) {
            let bounds = Bounds::new(point(DevicePixels(0), DevicePixels(0)), whole);
            let _ = window.update_dynamic_texture(self.texture, bounds, bytes, row);
        }
    }

    pub(super) fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let _ = window.paint_dynamic_texture(bounds, self.texture);
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.texture.remove();
    }
}
