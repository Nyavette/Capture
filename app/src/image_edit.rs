use image::RgbaImage;

use crate::edit::EditPlan;
use crate::win_overlay::aa::RgbaSurface;
use crate::win_overlay::shapes::paint_action;

/// Render the selected capture with every overlay edit applied in display
/// order. The caller only supplies the selected source pixels; drawing uses
/// the same routine as the overlay preview, so both match pixel for pixel.
pub fn render<F>(plan: &EditPlan, get_region: F) -> Result<Option<RgbaImage>, String>
where
    F: FnOnce(u32, u32, u32, u32) -> Result<RgbaImage, String>,
{
    let Some((x, y, width, height)) = plan.selection else {
        return Ok(None);
    };
    let mut region = get_region(x, y, width, height)?;
    let origin = (x as i32, y as i32);
    for action in &plan.actions {
        paint_action(&mut RgbaSurface { img: &mut region }, action, origin);
    }
    Ok(Some(region))
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::render;
    use crate::edit::{BrushStroke, EditPlan};
    use crate::win_overlay::shapes::{DrawAction, HighlightItem};
    use crate::win_overlay::MosaicStyle;

    fn mosaic(x: i32, y: i32, w: i32, h: i32, blur: bool) -> DrawAction {
        let style = if blur {
            MosaicStyle::GaussianBlur
        } else {
            MosaicStyle::Pixelate
        };
        DrawAction::Mosaic([x, y, w, h], style)
    }

    include!("../tests/0_tests/image_edit.tests.rs");

    fn stroke() -> DrawAction {
        DrawAction::Brush(BrushStroke {
            points: vec![(2, 8), (14, 8)],
            color: 0x0000FF,
            thickness: 3,
        })
    }

    fn highlight() -> DrawAction {
        // COLORREF 0x00BBGGRR：純藍。
        DrawAction::Highlight(HighlightItem {
            rect: [0, 0, 16, 16],
            color: 0xFF0000,
            alpha: 128,
        })
    }

    include!("../tests/1_tests/image_edit.tests.rs");
}
