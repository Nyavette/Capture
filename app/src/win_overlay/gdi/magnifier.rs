use super::*;
pub(super) const MAG_SIZE: i32 = 248;
pub(super) const MAG_ZOOM: i32 = 8;
pub(super) const MAG_OFFSET: i32 = 20;
pub(super) const MAG_INFO_H: i32 = 50;

pub(super) unsafe fn draw_magnifier(st: &State) {
    let hdc = st.hdc_compose;
    let cx = st.cursor_x;
    let cy = st.cursor_y;
    let sample = MAG_SIZE / MAG_ZOOM;

    let (mx, my) = mag_position(st, cx, cy);

    draw_mag_zoom(hdc, st.hdc_orig, cx, cy, mx, my, sample);
    draw_mag_border(hdc, st, mx, my);
    draw_mag_crosshair(hdc, st, mx, my, sample);
    draw_mag_info(hdc, st, cx, cy, mx, my);
}

/// Compute magnifier position, flipping when near
/// screen edges.
pub(super) fn mag_position(st: &State, cx: i32, cy: i32) -> (i32, i32) {
    let total_h = MAG_SIZE + MAG_INFO_H;
    let mut mx = cx + MAG_OFFSET;
    let mut my = cy + MAG_OFFSET;
    if mx + MAG_SIZE > st.width {
        mx = cx - MAG_SIZE - MAG_OFFSET;
    }
    if my + total_h > st.height {
        my = cy - total_h - MAG_OFFSET;
    }
    (mx, my)
}

/// StretchBlt zoomed area from original screenshot.
pub(super) unsafe fn draw_mag_zoom(
    hdc: HDC,
    hdc_orig: HDC,
    cx: i32,
    cy: i32,
    mx: i32,
    my: i32,
    sample: i32,
) {
    let src_x = cx - sample / 2;
    let src_y = cy - sample / 2;
    SetStretchBltMode(hdc, COLORONCOLOR);
    StretchBlt(
        hdc, mx, my, MAG_SIZE, MAG_SIZE, hdc_orig, src_x, src_y, sample, sample, SRCCOPY,
    );
}

/// Draw border and crosshair overlay on magnifier.
pub(super) unsafe fn draw_mag_border(hdc: HDC, st: &State, mx: i32, my: i32) {
    let null_br = GetStockObject(NULL_BRUSH);
    let old_pen = SelectObject(hdc, st.pen_border as _);
    let old_br = SelectObject(hdc, null_br);
    Rectangle(hdc, mx, my, mx + MAG_SIZE, my + MAG_SIZE);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_br);
}

pub(super) unsafe fn draw_mag_crosshair(hdc: HDC, st: &State, mx: i32, my: i32, sample: i32) {
    let old_cp = SelectObject(hdc, st.pen_cross as _);
    let center_x = mx + MAG_SIZE / 2;
    let center_y = my + MAG_SIZE / 2;
    let cell = MAG_SIZE / sample;
    // Horizontal line
    MoveToEx(hdc, mx, center_y, ptr::null_mut());
    LineTo(hdc, mx + MAG_SIZE, center_y);
    // Vertical line
    MoveToEx(hdc, center_x, my, ptr::null_mut());
    LineTo(hdc, center_x, my + MAG_SIZE);
    SelectObject(hdc, old_cp);

    // Center pixel highlight box
    let null_br = GetStockObject(NULL_BRUSH);
    let old_hp = SelectObject(hdc, st.pen_white as _);
    let old_hb = SelectObject(hdc, null_br);
    Rectangle(
        hdc,
        center_x - cell / 2,
        center_y - cell / 2,
        center_x + cell / 2 + 1,
        center_y + cell / 2 + 1,
    );
    SelectObject(hdc, old_hp);
    SelectObject(hdc, old_hb);
}

/// Draw info panel with color swatch, hex code,
/// and coordinates below the magnifier.
pub(super) unsafe fn draw_mag_info(hdc: HDC, st: &State, cx: i32, cy: i32, mx: i32, my: i32) {
    let info_r = RECT {
        left: mx,
        top: my + MAG_SIZE,
        right: mx + MAG_SIZE,
        bottom: my + MAG_SIZE + MAG_INFO_H,
    };
    FillRect(hdc, &info_r, st.brush_info_bg);

    // Border around info panel
    let null_br = GetStockObject(NULL_BRUSH);
    let old_ip = SelectObject(hdc, st.pen_info_border as _);
    let old_ib = SelectObject(hdc, null_br);
    Rectangle(hdc, info_r.left, info_r.top, info_r.right, info_r.bottom);
    SelectObject(hdc, old_ip);
    SelectObject(hdc, old_ib);

    // Read pixel color directly from DIB bits
    // (avoids slow GetPixel kernel call)
    let px = cx.clamp(0, st.width - 1) as usize;
    let py = cy.clamp(0, st.height - 1) as usize;
    let off = (py * st.width as usize + px) * 4;
    let b = *st.orig_bits.add(off);
    let g = *st.orig_bits.add(off + 1);
    let r = *st.orig_bits.add(off + 2);
    let pixel_bgr = r as u32 | ((g as u32) << 8) | ((b as u32) << 16);

    // Color swatch
    let swatch_r = RECT {
        left: info_r.left + 5,
        top: info_r.top + 5,
        right: info_r.left + 5 + 18,
        bottom: info_r.top + 5 + 18,
    };
    let swatch_br = CreateSolidBrush(pixel_bgr);
    FillRect(hdc, &swatch_r, swatch_br);
    DeleteObject(swatch_br as _);

    // Swatch border
    let old_sp = SelectObject(hdc, st.pen_white as _);
    let old_sb = SelectObject(hdc, null_br);
    Rectangle(
        hdc,
        swatch_r.left,
        swatch_r.top,
        swatch_r.right,
        swatch_r.bottom,
    );
    SelectObject(hdc, old_sp);
    SelectObject(hdc, old_sb);

    // Text: hex color + coordinates
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, COLOR_WHITE);
    let old_font = SelectObject(hdc, st.mag_font as _);

    let hex_text = format!("#{:02X}{:02X}{:02X}", r, g, b);
    let hex_w: Vec<u16> = hex_text.encode_utf16().chain(std::iter::once(0)).collect();
    TextOutW(
        hdc,
        swatch_r.right + 5,
        info_r.top + 4,
        hex_w.as_ptr(),
        (hex_w.len() - 1) as i32,
    );

    let coord_text = format!("({},{})", cx, cy);
    let coord_w: Vec<u16> = coord_text
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    SetTextColor(hdc, MAG_COORD_COLOR);
    TextOutW(
        hdc,
        swatch_r.right + 5,
        info_r.top + 24,
        coord_w.as_ptr(),
        (coord_w.len() - 1) as i32,
    );

    SelectObject(hdc, old_font);
}

// ── magnifier ────────────────────────────────────
