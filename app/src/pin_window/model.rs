const SCALE_MIN: f64 = 0.1;
const SCALE_MAX: f64 = 8.0;
const SCALE_STEP: f64 = 0.1;

#[derive(Debug, PartialEq)]
pub(super) struct ZoomUpdate {
    pub(super) window_x: i32,
    pub(super) window_y: i32,
    pub(super) window_width: i32,
    pub(super) window_height: i32,
}

pub(super) struct PinModel {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) dragging: bool,
    pub(super) drag_offset: (i32, i32),
    pub(super) scale: f64,
    pub(super) show_pct: bool,
}

impl PinModel {
    pub(super) fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            dragging: false,
            drag_offset: (0, 0),
            scale: 1.0,
            show_pct: false,
        }
    }

    pub(super) fn zoom(
        &mut self,
        wheel_delta: i16,
        cursor: (i32, i32),
        window_origin: (i32, i32),
        border_width: i32,
    ) -> Option<ZoomUpdate> {
        let old_scale = self.scale;
        let new_scale = if wheel_delta > 0 {
            (old_scale + SCALE_STEP).min(SCALE_MAX)
        } else {
            (old_scale - SCALE_STEP).max(SCALE_MIN)
        };
        if (new_scale - old_scale).abs() < f64::EPSILON {
            return None;
        }

        let image_x = (cursor.0 - window_origin.0 - border_width) as f64 / old_scale;
        let image_y = (cursor.1 - window_origin.1 - border_width) as f64 / old_scale;
        self.scale = new_scale;
        self.show_pct = true;

        Some(ZoomUpdate {
            window_x: cursor.0 - (image_x * new_scale) as i32 - border_width,
            window_y: cursor.1 - (image_y * new_scale) as i32 - border_width,
            window_width: (self.width as f64 * new_scale) as i32 + border_width * 2,
            window_height: (self.height as f64 * new_scale) as i32 + border_width * 2,
        })
    }

    pub(super) fn begin_drag(&mut self, offset: (i32, i32)) {
        self.dragging = true;
        self.drag_offset = offset;
    }

    pub(super) fn drag_window_origin(&self, cursor: (i32, i32)) -> Option<(i32, i32)> {
        self.dragging
            .then(|| (cursor.0 - self.drag_offset.0, cursor.1 - self.drag_offset.1))
    }

    pub(super) fn end_drag(&mut self) -> bool {
        std::mem::replace(&mut self.dragging, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/0_tests/pin_window.model.tests.rs");

    include!("../../tests/1_tests/pin_window.model.tests.rs");
}
