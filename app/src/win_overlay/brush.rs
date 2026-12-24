use super::aa::{aa_line, Surface};
use super::colorref_to_rgb;
use crate::edit::BrushStroke;

pub(crate) fn draw(surface: &mut impl Surface, stroke: &BrushStroke, origin: (i32, i32)) {
    let Some(&first) = stroke.points.first() else {
        return;
    };
    let (r, g, b) = colorref_to_rgb(stroke.color);
    let segment = |surface: &mut _, start: (i32, i32), end: (i32, i32)| {
        aa_line(
            surface,
            (start.0 - origin.0) as f32,
            (start.1 - origin.1) as f32,
            (end.0 - origin.0) as f32,
            (end.1 - origin.1) as f32,
            r,
            g,
            b,
            stroke.thickness as f32,
        );
    };
    if stroke.points.len() == 1 {
        segment(surface, first, first);
    } else {
        for pair in stroke.points.windows(2) {
            segment(surface, pair[0], pair[1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use windows_sys::Win32::Foundation::RECT;

    use super::draw;
    use crate::edit::BrushStroke;
    use crate::win_overlay::aa::{BgraSurface, RgbaSurface};

    fn draw_on_image(image: &mut RgbaImage, stroke: &BrushStroke) {
        draw(&mut RgbaSurface { img: image }, stroke, (0, 0));
    }

    include!("../../tests/1_tests/win_overlay.brush.tests.rs");

    include!("../../tests/0_tests/win_overlay.brush.tests.rs");
}
