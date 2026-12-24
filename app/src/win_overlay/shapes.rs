use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

use super::aa::{aa_arrow, aa_ellipse, highlight_rect, stroke_rect, Surface};
use super::colorref_to_rgb;
use super::session::ResizeEdge;
use super::MosaicStyle;
use crate::edit::BrushStroke;
pub(crate) use crate::edit::ShapeKind;

// ── types ──────────────────────────────────────

#[derive(Clone, PartialEq)]
pub(crate) struct ShapeItem {
    pub kind: ShapeKind,
    pub rect: [i32; 4], // x, y, w, h
    pub color: u32,     // BGR
    pub thickness: i32,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ArrowStyle {
    Arrow,
    Line,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ArrowItem {
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub color: u32,
    pub thickness: i32,
    pub style: ArrowStyle,
}

#[derive(Clone, PartialEq)]
pub(crate) struct HighlightItem {
    pub rect: [i32; 4], // x, y, w, h
    pub color: u32,     // BGR
    pub alpha: u8,      // fill opacity
}

#[derive(Clone, PartialEq)]
pub(crate) enum DrawAction {
    Mosaic([i32; 4], MosaicStyle),
    Shape(ShapeItem),
    Arrow(ArrowItem),
    Highlight(HighlightItem),
    Brush(BrushStroke),
}

impl DrawAction {
    /// 拖曳標註須達最小尺寸，箭頭或直線只需一個方向達標。筆刷另行收筆。
    pub(super) fn is_large_enough(&self) -> bool {
        if let Self::Arrow(item) = self {
            return (item.end.0 - item.start.0).abs() >= MIN_OBJECT_SIZE
                || (item.end.1 - item.start.1).abs() >= MIN_OBJECT_SIZE;
        }
        self.frame()
            .is_some_and(|[l, t, r, b]| r - l >= MIN_OBJECT_SIZE && b - t >= MIN_OBJECT_SIZE)
    }

    /// 這個標註會畫到的螢幕範圍 `[left, top, right, bottom)`，寧大勿小。
    /// 預覽時只重畫這個範圍，取代重畫整個螢幕。
    pub(super) fn bounds(&self) -> [i32; 4] {
        match self {
            DrawAction::Mosaic([x, y, w, h], _)
            | DrawAction::Highlight(HighlightItem {
                rect: [x, y, w, h], ..
            }) => [*x, *y, x.saturating_add(*w), y.saturating_add(*h)],
            DrawAction::Shape(item) => {
                let [x, y, w, h] = item.rect;
                // 橢圓的線條以外框為中心，往外多出半個線寬與柔邊。
                let pad = item.thickness.max(0) + 2;
                [
                    x.saturating_sub(pad),
                    y.saturating_sub(pad),
                    x.saturating_add(w).saturating_add(pad),
                    y.saturating_add(h).saturating_add(pad),
                ]
            }
            DrawAction::Arrow(item) => {
                // 箭頭兩翼最長為 max(線寬×4, 12)，再加線寬與柔邊。
                let thickness = item.thickness.max(0);
                let pad = (thickness * 4).max(12) + thickness + 3;
                points_bounds([item.start, item.end], pad)
            }
            DrawAction::Brush(stroke) => brush_bounds(stroke),
        }
    }

    /// 整個標註平移 (dx, dy)。
    pub(super) fn translate(&mut self, dx: i32, dy: i32) {
        match self {
            DrawAction::Mosaic(rect, _)
            | DrawAction::Shape(ShapeItem { rect, .. })
            | DrawAction::Highlight(HighlightItem { rect, .. }) => {
                rect[0] += dx;
                rect[1] += dy;
            }
            DrawAction::Arrow(item) => {
                item.start = (item.start.0 + dx, item.start.1 + dy);
                item.end = (item.end.0 + dx, item.end.1 + dy);
            }
            DrawAction::Brush(stroke) => {
                for p in &mut stroke.points {
                    *p = (p.0 + dx, p.1 + dy);
                }
            }
        }
    }
}

// ── 物件：點選、控制點、縮放 ─────────────────────

/// 螢光筆與馬賽克整塊都看得見，沒有「離線條多遠」可言：排序時固定當作這個距離，
/// 讓疊在一起的線條（距離更近）排在它們前面。
const FILL_DISTANCE: f32 = 6.0;
/// 控制點的感應半徑。
const HANDLE_REACH: i32 = 6;
/// 選取外框與物件本體的間距。
const OUTLINE_PAD: i32 = 3;
/// 拉控制點時物件的最小邊長（與 `is_large_enough` 一致）。
const MIN_OBJECT_SIZE: i32 = 3;

/// 選取物件後可以拖曳的控制點。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Handle {
    /// 外框的邊或角（矩形、橢圓、螢光筆、馬賽克、筆畫）。
    Edge(ResizeEdge),
    /// 箭頭或直線的起點。
    Start,
    /// 箭頭或直線的終點。
    End,
}

fn distance_to_segment(p: (f32, f32), a: (i32, i32), b: (i32, i32)) -> f32 {
    let (ax, ay, bx, by) = (a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32);
    let (dx, dy) = (bx - ax, by - ay);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq < 1e-6 {
        0.0
    } else {
        (((p.0 - ax) * dx + (p.1 - ay) * dy) / len_sq).clamp(0.0, 1.0)
    };
    let (ex, ey) = (p.0 - (ax + t * dx), p.1 - (ay + t * dy));
    (ex * ex + ey * ey).sqrt()
}

impl DrawAction {
    /// 物件本體的幾何外框 `[left, top, right, bottom]`；箭頭與直線沒有外框。
    pub(super) fn frame(&self) -> Option<[i32; 4]> {
        match self {
            DrawAction::Mosaic([x, y, w, h], _)
            | DrawAction::Shape(ShapeItem {
                rect: [x, y, w, h], ..
            })
            | DrawAction::Highlight(HighlightItem {
                rect: [x, y, w, h], ..
            }) => Some([*x, *y, x.saturating_add(*w), y.saturating_add(*h)]),
            DrawAction::Arrow(_) => None,
            DrawAction::Brush(stroke) => {
                let b = points_bounds(stroke.points.iter().copied(), 0);
                Some([b[0], b[1], b[2] - 1, b[3] - 1])
            }
        }
    }

    /// 選取或滑過時顯示的外框 `[left, top, right, bottom]`，比本體略大。
    pub(super) fn outline(&self) -> [i32; 4] {
        let (frame, pad) = match self {
            DrawAction::Arrow(item) => {
                let b = points_bounds([item.start, item.end], 0);
                (
                    [b[0], b[1], b[2] - 1, b[3] - 1],
                    item.thickness.max(0) / 2 + OUTLINE_PAD,
                )
            }
            DrawAction::Brush(stroke) => (
                self.frame().unwrap_or_default(),
                stroke.thickness.max(0) / 2 + OUTLINE_PAD,
            ),
            _ => (self.frame().unwrap_or_default(), OUTLINE_PAD),
        };
        [
            frame[0].saturating_sub(pad),
            frame[1].saturating_sub(pad),
            frame[2].saturating_add(pad),
            frame[3].saturating_add(pad),
        ]
    }

    /// 外框加上控制點會畫到的範圍，供局部重繪使用。
    pub(super) fn decoration_bounds(&self) -> [i32; 4] {
        let o = self.outline();
        let pad = HANDLE_REACH + 1;
        [
            o[0].saturating_sub(pad),
            o[1].saturating_sub(pad),
            o[2].saturating_add(pad + 1),
            o[3].saturating_add(pad + 1),
        ]
    }

    /// 控制點與它在畫面上的位置。
    pub(super) fn handle_points(&self) -> Vec<(Handle, (i32, i32))> {
        if let DrawAction::Arrow(item) = self {
            return vec![(Handle::Start, item.start), (Handle::End, item.end)];
        }
        let Some(frame) = self.frame() else {
            return Vec::new();
        };
        // 沒有寬度（或高度）的筆畫無法在該方向縮放。
        let wide = frame[2] > frame[0];
        let tall = frame[3] > frame[1];
        let [l, t, r, b] = self.outline();
        let (cx, cy) = (l + (r - l) / 2, t + (b - t) / 2);
        use ResizeEdge::*;
        let mut points = Vec::with_capacity(8);
        if wide && tall {
            points.extend([
                (Handle::Edge(TopLeft), (l, t)),
                (Handle::Edge(TopRight), (r, t)),
                (Handle::Edge(BottomLeft), (l, b)),
                (Handle::Edge(BottomRight), (r, b)),
            ]);
        }
        if tall {
            points.extend([
                (Handle::Edge(Top), (cx, t)),
                (Handle::Edge(Bottom), (cx, b)),
            ]);
        }
        if wide {
            points.extend([
                (Handle::Edge(Left), (l, cy)),
                (Handle::Edge(Right), (r, cy)),
            ]);
        }
        points
    }

    /// 游標所在的控制點。
    pub(super) fn handle_at(&self, x: i32, y: i32) -> Option<Handle> {
        self.handle_points()
            .into_iter()
            .filter(|(_, p)| (p.0 - x).abs() <= HANDLE_REACH && (p.1 - y).abs() <= HANDLE_REACH)
            .min_by_key(|(_, p)| (p.0 - x).abs() + (p.1 - y).abs())
            .map(|(handle, _)| handle)
    }

    /// 游標到這個物件「看得見的部分」的距離（像素）；0 表示正好在線條上。
    /// 只用來排序重疊的物件（越近越優先），能不能點到由外框決定。
    pub(super) fn distance(&self, x: i32, y: i32) -> f32 {
        let p = (x as f32 + 0.5, y as f32 + 0.5);
        match self {
            DrawAction::Mosaic([rx, ry, w, h], _)
            | DrawAction::Highlight(HighlightItem {
                rect: [rx, ry, w, h],
                ..
            }) => {
                if x >= *rx && x < rx.saturating_add(*w) && y >= *ry && y < ry.saturating_add(*h) {
                    FILL_DISTANCE
                } else {
                    f32::INFINITY
                }
            }
            DrawAction::Shape(item) => {
                let [rx, ry, w, h] = item.rect;
                let thickness = item.thickness.max(1) as f32;
                match item.kind {
                    ShapeKind::Rectangle => {
                        let (l, t) = (rx as f32, ry as f32);
                        let (r, b) = (l + w as f32, t + h as f32);
                        let outside_x = (l - p.0).max(p.0 - r).max(0.0);
                        let outside_y = (t - p.1).max(p.1 - b).max(0.0);
                        if outside_x > 0.0 || outside_y > 0.0 {
                            return (outside_x * outside_x + outside_y * outside_y).sqrt();
                        }
                        // 線條畫在框的內側。
                        let inset = (p.0 - l).min(r - p.0).min(p.1 - t).min(b - p.1);
                        (inset - thickness).max(0.0)
                    }
                    ShapeKind::Ellipse => {
                        let (a, b) = (w as f32 * 0.5, h as f32 * 0.5);
                        if a < 0.5 || b < 0.5 {
                            return f32::INFINITY;
                        }
                        let (dx, dy) = (p.0 - (rx as f32 + a), p.1 - (ry as f32 + b));
                        let oval = (dx / a) * (dx / a) + (dy / b) * (dy / b);
                        let (gx, gy) = (2.0 * dx / (a * a), 2.0 * dy / (b * b));
                        let grad = (gx * gx + gy * gy).sqrt();
                        if grad < 1e-6 {
                            return a.min(b);
                        }
                        ((1.0 - oval).abs() / grad - thickness * 0.5).max(0.0)
                    }
                }
            }
            DrawAction::Arrow(item) => (distance_to_segment(p, item.start, item.end)
                - item.thickness.max(1) as f32 * 0.5)
                .max(0.0),
            DrawAction::Brush(stroke) => {
                let half = stroke.thickness.max(1) as f32 * 0.5;
                let nearest = match stroke.points.as_slice() {
                    [] => f32::INFINITY,
                    [only] => distance_to_segment(p, *only, *only),
                    points => points
                        .windows(2)
                        .map(|pair| distance_to_segment(p, pair[0], pair[1]))
                        .fold(f32::INFINITY, f32::min),
                };
                (nearest - half).max(0.0)
            }
        }
    }

    /// 拖曳控制點 (dx, dy) 之後的物件；`self` 是拖曳開始時的樣子。
    pub(super) fn resized(&self, handle: Handle, dx: i32, dy: i32) -> DrawAction {
        let mut result = self.clone();
        let edge = match (handle, &mut result) {
            (Handle::Start, DrawAction::Arrow(item)) => {
                item.start = (item.start.0 + dx, item.start.1 + dy);
                return result;
            }
            (Handle::End, DrawAction::Arrow(item)) => {
                item.end = (item.end.0 + dx, item.end.1 + dy);
                return result;
            }
            (Handle::Edge(edge), _) => edge,
            _ => return result,
        };
        let Some([l, t, r, b]) = self.frame() else {
            return result;
        };
        use ResizeEdge::*;
        // 筆畫可以縮到只剩一條線；其他物件保留最小邊長。
        let min = if matches!(self, DrawAction::Brush(_)) {
            1
        } else {
            MIN_OBJECT_SIZE
        };
        let (mut nl, mut nt, mut nr, mut nb) = (l, t, r, b);
        if matches!(edge, Left | TopLeft | BottomLeft) {
            nl = (l + dx).min(r - min);
        }
        if matches!(edge, Right | TopRight | BottomRight) {
            nr = (r + dx).max(l + min);
        }
        if matches!(edge, Top | TopLeft | TopRight) {
            nt = (t + dy).min(b - min);
        }
        if matches!(edge, Bottom | BottomLeft | BottomRight) {
            nb = (b + dy).max(t + min);
        }
        match &mut result {
            DrawAction::Mosaic(rect, _)
            | DrawAction::Shape(ShapeItem { rect, .. })
            | DrawAction::Highlight(HighlightItem { rect, .. }) => {
                *rect = [nl, nt, nr - nl, nb - nt];
            }
            DrawAction::Brush(stroke) => {
                let scale = |v: i32, from: (i32, i32), to: (i32, i32)| {
                    if from.1 == from.0 {
                        return v - from.0 + to.0;
                    }
                    let ratio = (v - from.0) as f64 / (from.1 - from.0) as f64;
                    to.0 + (ratio * (to.1 - to.0) as f64).round() as i32
                };
                for point in &mut stroke.points {
                    *point = (
                        scale(point.0, (l, r), (nl, nr)),
                        scale(point.1, (t, b), (nt, nb)),
                    );
                }
            }
            DrawAction::Arrow(_) => {}
        }
        result
    }
}

/// 游標位置點得到的物件，最該選的排最前面：離線條最近的優先，一樣近時上面（後畫）的優先。
/// 可點選的範圍與選取後顯示的外框相同（框內任何位置都算，箭頭與直線也是）。
pub(super) fn pick_candidates(actions: &[DrawAction], x: i32, y: i32) -> Vec<usize> {
    let mut hits: Vec<(i32, usize)> = actions
        .iter()
        .enumerate()
        .filter(|(_, action)| {
            let [l, t, r, b] = action.outline();
            x >= l && x <= r && y >= t && y <= b
        })
        .map(|(index, action)| (action.distance(x, y).min(1e6).round() as i32, index))
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    hits.into_iter().map(|(_, index)| index).collect()
}

/// 筆畫會畫到的螢幕範圍 `[left, top, right, bottom)`；筆畫至少有一個點。
pub(super) fn brush_bounds(stroke: &BrushStroke) -> [i32; 4] {
    points_bounds(stroke.points.iter().copied(), stroke.thickness.max(0) + 2)
}

/// 包住所有點並向外擴張 `pad` 的範圍；至少要有一個點。
fn points_bounds(points: impl IntoIterator<Item = (i32, i32)>, pad: i32) -> [i32; 4] {
    let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for (x, y) in points {
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    [
        b[0].saturating_sub(pad),
        b[1].saturating_sub(pad),
        b[2].saturating_add(pad + 1),
        b[3].saturating_add(pad + 1),
    ]
}

/// 將一個標註畫到表面上。`origin` 是表面左上角的螢幕座標：
/// 預覽用選取區表面，輸出用裁切後的圖片，兩者共用這一份換算與繪製。
pub(crate) fn paint_action<S: Surface>(s: &mut S, action: &DrawAction, origin: (i32, i32)) {
    let (ox, oy) = origin;
    match action {
        DrawAction::Mosaic([x, y, w, h], style) => {
            let (sw, sh) = (s.width(), s.height());
            let x0 = (x - ox).clamp(0, sw);
            let y0 = (y - oy).clamp(0, sh);
            let x1 = (x - ox).saturating_add(*w).clamp(0, sw);
            let y1 = (y - oy).saturating_add(*h).clamp(0, sh);
            if x1 > x0 && y1 > y0 {
                s.mosaic(
                    (x0 as usize, y0 as usize, x1 as usize, y1 as usize),
                    *style == MosaicStyle::GaussianBlur,
                );
            }
        }
        DrawAction::Shape(item) => {
            let [x, y, w, h] = item.rect;
            let (r, g, b) = colorref_to_rgb(item.color);
            match item.kind {
                ShapeKind::Ellipse => {
                    aa_ellipse(s, x - ox, y - oy, w, h, r, g, b, item.thickness as f32)
                }
                ShapeKind::Rectangle => {
                    stroke_rect(s, x - ox, y - oy, w, h, r, g, b, item.thickness)
                }
            }
        }
        DrawAction::Arrow(item) => {
            let (r, g, b) = colorref_to_rgb(item.color);
            aa_arrow(
                s,
                (item.start.0 - ox) as f32,
                (item.start.1 - oy) as f32,
                (item.end.0 - ox) as f32,
                (item.end.1 - oy) as f32,
                r,
                g,
                b,
                item.thickness as f32,
                item.style == ArrowStyle::Arrow,
            );
        }
        DrawAction::Highlight(item) => {
            let [x, y, w, h] = item.rect;
            let (r, g, b) = colorref_to_rgb(item.color);
            highlight_rect(s, x - ox, y - oy, w, h, r, g, b, item.alpha);
        }
        DrawAction::Brush(stroke) => super::brush::draw(s, stroke, origin),
    }
}

// ── constrained rect (Shift → square/circle, Alt → from center) ──

pub(super) fn constrained_rect(start: (i32, i32), end: (i32, i32)) -> [i32; 4] {
    let (shift, alt) = (super::modifier_down(VK_SHIFT), super::modifier_down(VK_MENU));
    constrained_rect_with(start, end, shift, alt)
}

pub(super) fn constrained_rect_with(
    start: (i32, i32),
    end: (i32, i32),
    shift: bool,
    alt: bool,
) -> [i32; 4] {
    let (mut dx, mut dy) = (end.0 - start.0, end.1 - start.1);
    if shift {
        let side = dx.abs().max(dy.abs());
        dx = side * dx.signum();
        dy = side * dy.signum();
    }
    if alt {
        // start is the center; drag distance is the half-size
        let (hw, hh) = (dx.abs(), dy.abs());
        return [start.0 - hw, start.1 - hh, hw * 2, hh * 2];
    }
    let x = start.0.min(start.0 + dx);
    let y = start.1.min(start.1 + dy);
    [x, y, dx.abs(), dy.abs()]
}

#[cfg(test)]
mod constrained_rect_tests {
    use super::constrained_rect_with as c;

    include!("../../tests/1_tests/win_overlay.shapes.constrained_rect_tests.rs");
}

#[cfg(test)]
mod object_tests {
    use super::*;
    use crate::win_overlay::session::ResizeEdge;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> DrawAction {
        DrawAction::Shape(ShapeItem {
            kind: ShapeKind::Rectangle,
            rect: [x, y, w, h],
            color: 0,
            thickness: 3,
        })
    }

    fn line(start: (i32, i32), end: (i32, i32)) -> DrawAction {
        DrawAction::Arrow(ArrowItem {
            start,
            end,
            color: 0,
            thickness: 4,
            style: ArrowStyle::Line,
        })
    }

    include!("../../tests/1_tests/win_overlay.shapes.object_tests.rs");
}
