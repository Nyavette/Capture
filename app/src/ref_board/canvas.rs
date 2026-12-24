/// Canvas viewport state: offset + zoom.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Canvas {
    /// Viewport offset in screen pixels.
    /// (0,0) means canvas origin is at window
    /// top-left.
    pub offset_x: f64,
    pub offset_y: f64,
    /// Zoom factor (1.0 = 100%).
    pub zoom: f64,
}

const ZOOM_MIN: f64 = 0.05;
const ZOOM_MAX: f64 = 20.0;
const ZOOM_STEP: f64 = 1.15;

impl Canvas {
    pub fn new() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            zoom: 1.0,
        }
    }

    /// Screen pixel → canvas coordinate.
    pub fn screen_to_canvas(&self, sx: f64, sy: f64) -> (f64, f64) {
        let cx = (sx - self.offset_x) / self.zoom;
        let cy = (sy - self.offset_y) / self.zoom;
        (cx, cy)
    }

    /// Canvas coordinate → screen pixel.
    pub fn canvas_to_screen(&self, cx: f64, cy: f64) -> (f64, f64) {
        let sx = cx * self.zoom + self.offset_x;
        let sy = cy * self.zoom + self.offset_y;
        (sx, sy)
    }

    /// Zoom centered on a screen point.
    pub fn zoom_at(&mut self, sx: f64, sy: f64, zoom_in: bool) {
        let (cx, cy) = self.screen_to_canvas(sx, sy);
        if zoom_in {
            self.zoom *= ZOOM_STEP;
        } else {
            self.zoom /= ZOOM_STEP;
        }
        self.zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        // Adjust offset so (cx,cy) stays at (sx,sy)
        self.offset_x = sx - cx * self.zoom;
        self.offset_y = sy - cy * self.zoom;
    }

    /// Pan by screen delta.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.offset_x += dx;
        self.offset_y += dy;
    }

    /// Fit the viewport to show a bounding box.
    #[expect(
        clippy::too_many_arguments,
        reason = "Keep scalar raster coordinates explicit in the drawing path"
    )]
    pub fn fit_bounds(
        &mut self,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
        win_w: f64,
        win_h: f64,
        padding: f64,
    ) {
        let cw = max_x - min_x;
        let ch = max_y - min_y;
        if cw <= 0.0 || ch <= 0.0 {
            return;
        }
        let aw = (win_w - padding * 2.0).max(1.0);
        let ah = (win_h - padding * 2.0).max(1.0);
        self.zoom = (aw / cw).min(ah / ch).clamp(ZOOM_MIN, ZOOM_MAX);
        self.offset_x = (win_w - cw * self.zoom) / 2.0 - min_x * self.zoom;
        self.offset_y = (win_h - ch * self.zoom) / 2.0 - min_y * self.zoom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("../../tests/0_tests/ref_board.canvas.tests.rs");

    include!("../../tests/1_tests/ref_board.canvas.tests.rs");
}
