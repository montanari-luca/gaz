use std::rc::Rc;

use gpui::{Bounds, DevicePixels, DynamicTexture, Pixels, Window, point, size};

const BYTES: usize = 4;

pub(super) struct Sheet {
    texture: DynamicTexture,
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
        pixels: (usize, usize),
        bytes: &[u8],
        window: &mut Window,
    ) -> Option<Rc<Sheet>> {
        let texture = window
            .create_dynamic_texture(device(pixels)?, bytes, row(pixels)?)
            .ok()?;
        Some(Rc::new(Sheet { texture, pixels }))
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
