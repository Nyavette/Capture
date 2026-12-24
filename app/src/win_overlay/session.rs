mod history;
use windows_sys::Win32::Foundation::RECT;

use super::shapes::{
    constrained_rect, pick_candidates, ArrowItem, ArrowStyle, DrawAction, Handle, HighlightItem,
    ShapeItem, ShapeKind,
};
use super::text_recognition::TextRecognition;
use crate::edit::{BrushStroke, EditPlan};

pub(super) const MIN_SELECTION_PX: i32 = 4;

pub(super) struct WindowTarget {
    bounds: [i32; 4],
    selectable: bool,
}

impl WindowTarget {
    /// 覆蓋全螢幕時，這個視窗和它後面的視窗都不必再查。
    pub(super) fn from_clipped(
        bounds: [i32; 4],
        (width, height): (i32, i32),
        is_maximized: impl FnOnce() -> bool,
    ) -> Option<Self> {
        if bounds == [0, 0, width, height] {
            return None;
        }
        Some(Self {
            bounds,
            selectable: !is_maximized(),
        })
    }
}

pub enum OverlayAction {
    Cancel,
    /// 編輯釘選圖時按 ✗：關閉該釘選圖。
    ClosePin,
    Copy,
    Save,
    ClaudeSave,
    Pin,
    Board,
    TextCopied(usize),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ToolMode {
    Select,
    /// 選擇物件：點選已畫好的標註，移動、調整大小、改樣式、刪除。
    Pick,
    Mosaic,
    Rect,
    Ellipse,
    Arrow,
    Highlighter,
    Brush,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum MosaicStyle {
    Pixelate,
    GaussianBlur,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum StyleMenu {
    Mosaic,
    Arrow,
    Shape,
}

/// 一次可以復原的修改；套用後會得到反向的修改，供重做使用。
#[derive(Clone, PartialEq)]
enum Change {
    /// 在這個位置放回一個物件。
    Insert(usize, DrawAction),
    /// 拿掉這個位置的物件。
    Remove(usize),
    /// 把這個位置的物件換成另一個樣子。
    Replace(usize, DrawAction),
    /// 把物件從 `from` 搬到 `to`（調整前後順序）。
    Reorder { from: usize, to: usize },
}

/// 正在拖曳的物件。
pub(super) struct ObjectDrag {
    index: usize,
    /// 拖的是控制點（調整大小）；None 表示整個移動。
    handle: Option<Handle>,
    from: (i32, i32),
    original: DrawAction,
    moved: bool,
    /// 按下時這個物件已經選取：原地放開就換選下面一個。
    cycle: bool,
}

/// 選擇模式下游標所在的東西，決定游標形狀。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PickTarget {
    Handle(Handle),
    Object,
    Nothing,
}

pub(super) struct OverlaySession {
    pub selecting: bool,
    pub sel_start: (i32, i32),
    pub sel_end: (i32, i32),
    pub has_selection: bool,
    pub dragging: bool,
    pub drag_offset: (i32, i32),
    pub resize_edge: Option<ResizeEdge>,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub tool_mode: ToolMode,
    pub mosaic_style: MosaicStyle,
    pub draw_actions: Vec<DrawAction>,
    /// 選擇模式下選取中的物件（`draw_actions` 的位置）；一律透過 `picked()` 讀取。
    picked_index: Option<usize>,
    /// 選擇模式下游標滑過、按下去會選到的物件。
    hover_index: Option<usize>,
    pub object_drag: Option<ObjectDrag>,
    /// 正在連續修改的物件位置：這個位置以下的標註維持快取，以上（含）每幀重畫。
    pub lift: Option<usize>,
    /// 拖曳樣式選單的滑桿前，物件原本的樣子。
    style_before: Option<DrawAction>,
    undo_stack: Vec<Change>,
    redo_stack: Vec<Change>,
    pub brush_stroke: Option<BrushStroke>,
    pub mosaic_drawing: bool,
    pub mosaic_start: (i32, i32),
    pub mosaic_end: (i32, i32),
    pub shape_drawing: bool,
    pub shape_draw_tool: ToolMode,
    pub shape_start: (i32, i32),
    pub shape_end: (i32, i32),
    pub shape_color: u32,
    pub shape_thickness: i32,
    pub arrow_style: ArrowStyle,
    pub style_menu: Option<StyleMenu>,
    pub highlight_alpha: u8,
    pub alpha_dragging: bool,
    pub toolbar_pos: Option<(i32, i32)>,
    /// 編輯釘選圖時固定選取區：不能重新框選、拖移或調整大小。
    pub lock_selection: bool,
    /// 編輯釘選圖時，釘選圖相對開啟時累計移動的距離。
    pub pin_offset: (i32, i32),
    /// 編輯釘選圖時視窗形狀（只留釘選圖、工具列、選單）；相同就不重設。
    pub window_shape: std::cell::RefCell<Vec<(i32, i32, i32, i32)>>,
    pub toolbar_dragging: bool,
    pub toolbar_drag_offset: (i32, i32),
    pub text_recognition: TextRecognition,
    /// 凍結畫面內的視窗，最上層排在最前面。
    pub windows: Vec<WindowTarget>,
    /// 點一下會選取的區域，優先沿用上次範圍，其次才是游標下的視窗。
    pub selection_preview: Option<[i32; 4]>,
    /// 上次截圖的選取區（left, top, right, bottom）；尚未框選時以提示框顯示。編輯釘選圖時不帶入。
    pub last_selection: Option<[i32; 4]>,
    pub action: Option<OverlayAction>,
}

impl OverlaySession {
    pub(super) fn new(
        mosaic_style: MosaicStyle,
        arrow_style: ArrowStyle,
        highlight_alpha: u8,
    ) -> Self {
        Self {
            selecting: false,
            sel_start: (0, 0),
            sel_end: (0, 0),
            has_selection: false,
            dragging: false,
            drag_offset: (0, 0),
            resize_edge: None,
            cursor_x: 0,
            cursor_y: 0,
            tool_mode: ToolMode::Select,
            mosaic_style,
            draw_actions: Vec::new(),
            picked_index: None,
            hover_index: None,
            object_drag: None,
            lift: None,
            style_before: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            brush_stroke: None,
            mosaic_drawing: false,
            mosaic_start: (0, 0),
            mosaic_end: (0, 0),
            shape_drawing: false,
            shape_draw_tool: ToolMode::Select,
            shape_start: (0, 0),
            shape_end: (0, 0),
            shape_color: 0x3130D6,
            shape_thickness: 3,
            arrow_style,
            style_menu: None,
            highlight_alpha,
            alpha_dragging: false,
            toolbar_pos: None,
            lock_selection: false,
            pin_offset: (0, 0),
            window_shape: Default::default(),
            toolbar_dragging: false,
            toolbar_drag_offset: (0, 0),
            text_recognition: TextRecognition::new(),
            windows: Vec::new(),
            selection_preview: None,
            last_selection: None,
            action: None,
        }
    }

    pub(super) fn text_mode_active(&self) -> bool {
        self.text_recognition.active()
    }

    pub(super) fn toggle_style_menu(&mut self, tool: ToolMode) {
        let menu = match tool {
            ToolMode::Mosaic => Some(StyleMenu::Mosaic),
            ToolMode::Arrow => Some(StyleMenu::Arrow),
            ToolMode::Rect | ToolMode::Ellipse | ToolMode::Highlighter | ToolMode::Brush => {
                Some(StyleMenu::Shape)
            }
            ToolMode::Select | ToolMode::Pick => None,
        };
        self.style_menu = if self.style_menu == menu && self.tool_mode == tool {
            None
        } else {
            menu
        };
        self.tool_mode = tool;
    }

    pub(super) fn begin_brush(&mut self, x: i32, y: i32) -> bool {
        let rect = sel_rect(self);
        if !self.has_selection
            || x < rect.left
            || x >= rect.right
            || y < rect.top
            || y >= rect.bottom
        {
            return false;
        }
        self.brush_stroke = Some(BrushStroke {
            points: vec![(x, y)],
            color: self.shape_color,
            thickness: self.shape_thickness,
        });
        true
    }

    pub(super) fn extend_brush(&mut self, x: i32, y: i32) {
        if let Some(stroke) = &mut self.brush_stroke {
            if stroke.points.last() != Some(&(x, y)) {
                stroke.points.push((x, y));
            }
        }
    }

    pub(super) fn finish_brush(&mut self, x: i32, y: i32) {
        self.extend_brush(x, y);
        if let Some(stroke) = self.brush_stroke.take() {
            self.add_action(DrawAction::Brush(stroke));
        }
    }

    // ── 選擇物件 ──

    /// 選取中的物件；只在選擇模式下有效。
    pub(super) fn picked(&self) -> Option<usize> {
        self.picked_index
            .filter(|&index| self.tool_mode == ToolMode::Pick && index < self.draw_actions.len())
    }

    /// 游標滑過、尚未選取的物件。
    pub(super) fn hovered(&self) -> Option<usize> {
        self.hover_index
            .filter(|&index| self.tool_mode == ToolMode::Pick && index < self.draw_actions.len())
    }

    pub(super) fn pick(&mut self, index: Option<usize>) {
        self.picked_index = index;
        self.hover_index = None;
    }

    /// 每幀需要重畫的標註起點：這個位置以下的標註沿用快取。
    pub(super) fn base_len(&self) -> usize {
        let len = self.draw_actions.len();
        self.lift.map_or(len, |index| index.min(len))
    }

    /// 按下去會作用在哪個物件：已選取的物件在游標下就維持它，否則是最該選的那個。
    fn press_target(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        let candidates = pick_candidates(&self.draw_actions, x, y);
        match self.picked() {
            Some(index) if candidates.contains(&index) => Some((index, true)),
            _ => candidates.first().map(|&index| (index, false)),
        }
    }

    /// 按右鍵時會作用的物件。
    pub(super) fn pick_target_index(&self, x: i32, y: i32) -> Option<usize> {
        self.press_target(x, y).map(|(index, _)| index)
    }

    /// 選取中的箭頭或直線的走向 (dx, dy)，決定兩端控制點的游標方向。
    pub(super) fn picked_line_direction(&self) -> Option<(i32, i32)> {
        match &self.draw_actions[self.picked()?] {
            DrawAction::Arrow(item) => Some((item.end.0 - item.start.0, item.end.1 - item.start.1)),
            _ => None,
        }
    }

    /// 選擇模式下游標所在的東西。
    pub(super) fn pick_target(&self, x: i32, y: i32) -> PickTarget {
        if let Some(drag) = &self.object_drag {
            return drag.handle.map_or(PickTarget::Object, PickTarget::Handle);
        }
        if let Some(handle) = self
            .picked()
            .and_then(|i| self.draw_actions[i].handle_at(x, y))
        {
            return PickTarget::Handle(handle);
        }
        if self.press_target(x, y).is_some() {
            PickTarget::Object
        } else {
            PickTarget::Nothing
        }
    }

    /// 選擇模式下按下滑鼠：點控制點開始調整大小，點物件則選取並準備移動，點空白取消選取。
    /// 回傳是否開始了拖曳（呼叫端要鎖定滑鼠）。
    pub(super) fn pick_press(&mut self, x: i32, y: i32) -> bool {
        self.hover_index = None;
        if let Some(index) = self.picked() {
            if let Some(handle) = self.draw_actions[index].handle_at(x, y) {
                // 控制點貼著線條：沒拖動就放開時，一樣當作再點一次物件。
                let cycle = pick_candidates(&self.draw_actions, x, y).contains(&index);
                self.begin_object_drag(index, Some(handle), x, y, cycle);
                return true;
            }
        }
        match self.press_target(x, y) {
            Some((index, cycle)) => {
                self.picked_index = Some(index);
                self.begin_object_drag(index, None, x, y, cycle);
                true
            }
            None => {
                self.picked_index = None;
                false
            }
        }
    }

    fn begin_object_drag(
        &mut self,
        index: usize,
        handle: Option<Handle>,
        x: i32,
        y: i32,
        cycle: bool,
    ) {
        self.object_drag = Some(ObjectDrag {
            index,
            handle,
            from: (x, y),
            original: self.draw_actions[index].clone(),
            moved: false,
            cycle,
        });
    }

    /// 拖曳中移動滑鼠；回傳畫面是否有變。
    pub(super) fn pick_drag(&mut self, x: i32, y: i32) -> bool {
        let Some(drag) = &mut self.object_drag else {
            return false;
        };
        let (dx, dy) = (x - drag.from.0, y - drag.from.1);
        if !drag.moved && dx == 0 && dy == 0 {
            return false;
        }
        drag.moved = true;
        let updated = match drag.handle {
            Some(handle) => drag.original.resized(handle, dx, dy),
            None => {
                let mut moved = drag.original.clone();
                moved.translate(dx, dy);
                moved
            }
        };
        let index = drag.index;
        self.lift = Some(index);
        if self.draw_actions[index] == updated {
            return false;
        }
        self.draw_actions[index] = updated;
        true
    }

    /// 放開滑鼠：有拖動就記下這次修改；沒拖動且物件原本就已選取，改選同一點下面的那個。
    pub(super) fn pick_release(&mut self, x: i32, y: i32) {
        let Some(drag) = self.object_drag.take() else {
            return;
        };
        self.lift = None;
        if drag.moved {
            if self.draw_actions[drag.index] != drag.original {
                self.record(Change::Replace(drag.index, drag.original));
            }
        } else if drag.cycle {
            let candidates = pick_candidates(&self.draw_actions, x, y);
            if let Some(position) = candidates.iter().position(|&i| i == drag.index) {
                self.picked_index = Some(candidates[(position + 1) % candidates.len()]);
            }
        }
    }

    /// 取消進行中的物件拖曳，物件回到拖曳前的樣子；回傳是否真的有拖曳被取消。
    pub(super) fn cancel_object_drag(&mut self) -> bool {
        let Some(drag) = self.object_drag.take() else {
            return false;
        };
        self.lift = None;
        self.draw_actions[drag.index] = drag.original;
        true
    }

    /// 游標移動時更新「滑過」的物件；回傳是否有變（需要重畫）。
    pub(super) fn update_hover(&mut self, x: i32, y: i32) -> bool {
        let before = self.hovered();
        let on_handle = self
            .picked()
            .is_some_and(|i| self.draw_actions[i].handle_at(x, y).is_some());
        self.hover_index = if on_handle {
            None
        } else {
            // 已選取的物件不必再提示。
            self.press_target(x, y)
                .filter(|&(_, already)| !already)
                .map(|(index, _)| index)
        };
        self.hovered() != before
    }

    pub(super) fn delete_picked(&mut self) -> bool {
        let Some(index) = self.picked().filter(|_| !self.style_drag_active()) else {
            return false;
        };
        let removed = self.draw_actions.remove(index);
        self.record(Change::Insert(index, removed));
        self.pick(None);
        true
    }

    /// 把選取的物件往上（蓋住別人）或往下移一層。
    pub(super) fn reorder_picked(&mut self, up: bool) -> bool {
        let Some(index) = self.picked().filter(|_| !self.style_drag_active()) else {
            return false;
        };
        let target = if up { index + 1 } else { index.wrapping_sub(1) };
        if target >= self.draw_actions.len() {
            return false;
        }
        self.draw_actions.swap(index, target);
        self.record(Change::Reorder {
            from: target,
            to: index,
        });
        self.pick(Some(target));
        true
    }

    /// 用方向鍵微調選取物件的位置。
    pub(super) fn nudge_picked(&mut self, dx: i32, dy: i32) -> bool {
        let Some(index) = self.picked().filter(|_| !self.style_drag_active()) else {
            return false;
        };
        let original = self.draw_actions[index].clone();
        self.draw_actions[index].translate(dx, dy);
        self.record(Change::Replace(index, original));
        true
    }

    // ── 選取物件的樣式 ──

    /// 樣式選單對應的工具：選擇模式下是選取物件的種類。
    pub(super) fn menu_tool(&self) -> ToolMode {
        let Some(index) = self.picked() else {
            return self.tool_mode;
        };
        match &self.draw_actions[index] {
            DrawAction::Mosaic(..) => ToolMode::Mosaic,
            DrawAction::Shape(item) if item.kind == ShapeKind::Rectangle => ToolMode::Rect,
            DrawAction::Shape(_) => ToolMode::Ellipse,
            DrawAction::Arrow(_) => ToolMode::Arrow,
            DrawAction::Highlight(_) => ToolMode::Highlighter,
            DrawAction::Brush(_) => ToolMode::Brush,
        }
    }

    /// 物件選單要貼著的物件外框；沒有開著物件選單時為 None。
    pub(super) fn menu_anchor(&self) -> Option<[i32; 4]> {
        let index = self.picked().filter(|_| self.style_menu.is_some())?;
        // 含控制點的範圍，選單才不會蓋住控制點。
        Some(self.draw_actions[index].outline())
    }

    /// 開啟（或關閉）選取物件的樣式選單，選單先顯示物件目前的樣式。
    pub(super) fn toggle_picked_menu(&mut self) {
        let Some(index) = self.picked() else {
            return;
        };
        if self.style_menu.take().is_some() {
            return;
        }
        self.style_menu = Some(match &self.draw_actions[index] {
            DrawAction::Mosaic(_, style) => {
                self.mosaic_style = *style;
                StyleMenu::Mosaic
            }
            DrawAction::Shape(item) => {
                self.shape_color = item.color;
                self.shape_thickness = item.thickness;
                StyleMenu::Shape
            }
            DrawAction::Arrow(item) => {
                self.shape_color = item.color;
                self.arrow_style = item.style;
                StyleMenu::Arrow
            }
            DrawAction::Highlight(item) => {
                self.shape_color = item.color;
                self.highlight_alpha = item.alpha;
                StyleMenu::Shape
            }
            DrawAction::Brush(stroke) => {
                self.shape_color = stroke.color;
                self.shape_thickness = stroke.thickness;
                StyleMenu::Shape
            }
        });
    }

    /// 把樣式選單目前的設定套到選取的物件上。`record` 為 false 時不留紀錄
    /// （拖曳滑桿期間用，放開時由 `finish_style_drag` 一次記下）。
    pub(super) fn apply_style_to_picked(&mut self, record: bool) {
        let Some(index) = self.picked() else {
            return;
        };
        let mut styled = self.draw_actions[index].clone();
        match &mut styled {
            DrawAction::Mosaic(_, style) => *style = self.mosaic_style,
            DrawAction::Shape(item) => {
                item.color = self.shape_color;
                item.thickness = self.shape_thickness;
            }
            DrawAction::Arrow(item) => {
                item.color = self.shape_color;
                item.style = self.arrow_style;
            }
            DrawAction::Highlight(item) => {
                item.color = self.shape_color;
                item.alpha = self.highlight_alpha;
            }
            DrawAction::Brush(stroke) => {
                stroke.color = self.shape_color;
                stroke.thickness = self.shape_thickness;
            }
        }
        if styled == self.draw_actions[index] {
            return;
        }
        let original = std::mem::replace(&mut self.draw_actions[index], styled);
        if record {
            self.record(Change::Replace(index, original));
        }
    }

    /// 開始拖曳樣式選單的滑桿：記住物件原本的樣子，拖曳期間只重畫這個物件以上的部分。
    pub(super) fn begin_style_drag(&mut self) {
        self.alpha_dragging = true;
        if let Some(index) = self.picked() {
            self.style_before = Some(self.draw_actions[index].clone());
            self.lift = Some(index);
            self.apply_style_to_picked(false);
        }
    }

    /// 結束滑桿拖曳，把整段拖曳記成一次修改。
    pub(super) fn finish_style_drag(&mut self) {
        self.alpha_dragging = false;
        let Some(original) = self.style_before.take() else {
            return;
        };
        self.lift = None;
        if let Some(index) = self.picked() {
            if self.draw_actions[index] != original {
                self.record(Change::Replace(index, original));
            }
        }
    }

    pub(super) fn leave_text_mode(&mut self) {
        self.text_recognition.leave();
    }

    pub(super) fn begin_selection(&mut self, x: i32, y: i32) {
        self.toolbar_pos = None;
        self.selection_preview = if self.has_selection {
            None
        } else {
            self.preview_at(x, y)
        };
        self.selecting = true;
        self.has_selection = false;
        self.sel_start = (x, y);
        self.sel_end = self.sel_start;
        self.cursor_x = x;
        self.cursor_y = y;
    }

    fn preview_at(&self, x: i32, y: i32) -> Option<[i32; 4]> {
        let inside = |[l, t, r, b]: [i32; 4]| x >= l && x < r && y >= t && y < b;
        if let Some(previous) = self.last_selection.filter(|&area| inside(area)) {
            return Some(previous);
        }
        // 先找最上層視窗，再判斷能否選取，避免選到被遮住的視窗。
        let window = self.windows.iter().find(|w| inside(w.bounds))?;
        window.selectable.then_some(window.bounds)
    }

    pub(super) fn track_pointer(&mut self, x: i32, y: i32) {
        self.cursor_x = x;
        self.cursor_y = y;
        if self.selecting {
            self.sel_end = (x, y);
            if self.sel_start.0.abs_diff(x) >= MIN_SELECTION_PX as u32
                || self.sel_start.1.abs_diff(y) >= MIN_SELECTION_PX as u32
            {
                self.selection_preview = None;
            }
        } else if !self.has_selection {
            self.selection_preview = self.preview_at(x, y);
        }
    }

    pub(super) fn finish_selection(&mut self, x: i32, y: i32) {
        self.track_pointer(x, y);
        self.selecting = false;
        if let Some([l, t, r, b]) = self.selection_preview.take() {
            self.sel_start = (l, t);
            self.sel_end = (r, b);
        }
        let rect = sel_rect(self);
        self.has_selection = rect.right - rect.left >= MIN_SELECTION_PX
            && rect.bottom - rect.top >= MIN_SELECTION_PX;
    }

    /// 目前要顯示的「上次的框」：尚未框選、也不在框選中才顯示。
    pub(super) fn ghost(&self) -> Option<[i32; 4]> {
        if self.has_selection || self.selecting || self.selection_preview == self.last_selection {
            return None;
        }
        self.last_selection
    }

    pub(super) fn begin_resize(&mut self, edge: ResizeEdge) {
        let rect = sel_rect(self);
        self.resize_edge = Some(edge);
        self.sel_start = (rect.left, rect.top);
        self.sel_end = (rect.right, rect.bottom);
    }

    pub(super) fn resize_to(&mut self, x: i32, y: i32, minimum_size: i32) {
        let Some(edge) = self.resize_edge else {
            return;
        };
        use ResizeEdge::*;
        if matches!(edge, Left | TopLeft | BottomLeft) {
            self.sel_start.0 = x.min(self.sel_end.0 - minimum_size);
        }
        if matches!(edge, Right | TopRight | BottomRight) {
            self.sel_end.0 = x.max(self.sel_start.0 + minimum_size);
        }
        if matches!(edge, Top | TopLeft | TopRight) {
            self.sel_start.1 = y.min(self.sel_end.1 - minimum_size);
        }
        if matches!(edge, Bottom | BottomLeft | BottomRight) {
            self.sel_end.1 = y.max(self.sel_start.1 + minimum_size);
        }
    }

    pub(super) fn finish_resize(&mut self) {
        self.resize_edge = None;
    }

    pub(super) fn begin_drag(&mut self, x: i32, y: i32) {
        let rect = sel_rect(self);
        self.dragging = true;
        self.drag_offset = (x - rect.left, y - rect.top);
    }

    pub(super) fn drag_to(&mut self, x: i32, y: i32) {
        let rect = sel_rect(self);
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let left = x - self.drag_offset.0;
        let top = y - self.drag_offset.1;
        self.sel_start = (left, top);
        self.sel_end = (left + width, top + height);
    }

    /// 編輯釘選圖時拖曳：選取區、標註、工具列一起移動，限制在畫面內。
    /// 回傳 (移動前左上角, dx, dy)，供呼叫端搬移底圖像素；沒移動則回傳 None。
    pub(super) fn move_pin_to(
        &mut self,
        x: i32,
        y: i32,
        screen_width: i32,
        screen_height: i32,
    ) -> Option<((i32, i32), i32, i32)> {
        let rect = sel_rect(self);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let left = (x - self.drag_offset.0).clamp(0, (screen_width - w).max(0));
        let top = (y - self.drag_offset.1).clamp(0, (screen_height - h).max(0));
        let (dx, dy) = (left - rect.left, top - rect.top);
        if dx == 0 && dy == 0 {
            return None;
        }
        self.translate_pin(dx, dy);
        Some(((rect.left, rect.top), dx, dy))
    }

    pub(super) fn translate_pin(&mut self, dx: i32, dy: i32) {
        self.sel_start = (self.sel_start.0 + dx, self.sel_start.1 + dy);
        self.sel_end = (self.sel_end.0 + dx, self.sel_end.1 + dy);
        if let Some((tx, ty)) = self.toolbar_pos {
            self.toolbar_pos = Some((tx + dx, ty + dy));
        }
        for action in &mut self.draw_actions {
            action.translate(dx, dy);
        }
        self.pin_offset = (self.pin_offset.0 + dx, self.pin_offset.1 + dy);
    }

    pub(super) fn finish_drag(&mut self) {
        self.dragging = false;
    }

    pub(super) fn edit_plan(&self, screen_width: i32, screen_height: i32) -> EditPlan {
        let rect = sel_rect(self);
        let left = rect.left.clamp(0, screen_width);
        let top = rect.top.clamp(0, screen_height);
        let right = rect.right.clamp(0, screen_width);
        let bottom = rect.bottom.clamp(0, screen_height);
        let selection = (right > left && bottom > top).then_some((
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ));

        let Some(selection) = selection else {
            return EditPlan::default();
        };
        // 標註保留螢幕座標；輸出時以選取區左上角為原點換算，與預覽相同。
        // 進行中的筆畫已顯示在畫面上，一併輸出。
        let actions = self
            .draw_actions
            .iter()
            .cloned()
            .chain(self.brush_stroke.clone().map(DrawAction::Brush))
            .collect();
        EditPlan {
            selection: Some(selection),
            actions,
        }
    }

    /// 拖曳中的馬賽克、形狀、箭頭或螢光筆；預覽與放開滑鼠後保留的是同一個標註。
    pub(super) fn pending_action(&self) -> Option<DrawAction> {
        if self.mosaic_drawing {
            let (x1, y1) = self.mosaic_start;
            let (x2, y2) = self.mosaic_end;
            return Some(DrawAction::Mosaic(
                [x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()],
                self.mosaic_style,
            ));
        }
        if !self.shape_drawing {
            return None;
        }
        Some(match self.shape_draw_tool {
            ToolMode::Arrow => DrawAction::Arrow(ArrowItem {
                start: self.shape_start,
                end: self.shape_end,
                color: self.shape_color,
                thickness: self.shape_thickness,
                style: self.arrow_style,
            }),
            ToolMode::Highlighter => DrawAction::Highlight(HighlightItem {
                rect: constrained_rect(self.shape_start, self.shape_end),
                color: self.shape_color,
                alpha: self.highlight_alpha,
            }),
            tool => DrawAction::Shape(ShapeItem {
                kind: if tool == ToolMode::Rect {
                    ShapeKind::Rectangle
                } else {
                    ShapeKind::Ellipse
                },
                rect: constrained_rect(self.shape_start, self.shape_end),
                color: self.shape_color,
                thickness: self.shape_thickness,
            }),
        })
    }

    /// 放開滑鼠：保留夠大的拖曳標註並結束拖曳。
    pub(super) fn finish_pending_action(&mut self) {
        if let Some(action) = self.pending_action().filter(DrawAction::is_large_enough) {
            self.add_action(action);
        }
        self.shape_drawing = false;
        self.mosaic_drawing = false;
    }
}

pub(super) fn sel_rect(session: &OverlaySession) -> RECT {
    RECT {
        left: session.sel_start.0.min(session.sel_end.0),
        top: session.sel_start.1.min(session.sel_end.1),
        right: session.sel_start.0.max(session.sel_end.0),
        bottom: session.sel_start.1.max(session.sel_end.1),
    }
}

#[cfg(test)]
mod tests {
    use super::{sel_rect, MosaicStyle, OverlaySession, StyleMenu, ToolMode, WindowTarget};
    use crate::win_overlay::shapes::ArrowStyle;
    use crate::win_overlay::shapes::DrawAction;

    fn shape(x: i32, y: i32, w: i32, h: i32) -> DrawAction {
        DrawAction::Shape(super::ShapeItem {
            kind: super::ShapeKind::Rectangle,
            rect: [x, y, w, h],
            color: 0x3130D6,
            thickness: 3,
        })
    }

    /// 選擇模式、已有三個物件：兩個疊在一起的框與一個獨立的框。
    fn picking_session() -> OverlaySession {
        let mut s = OverlaySession::new(MosaicStyle::Pixelate, ArrowStyle::Arrow, 115);
        s.begin_selection(0, 0);
        s.finish_selection(600, 400);
        // 直接加入物件：拖曳畫形狀會讀取實際的 Shift、Alt 按鍵狀態，測試不該受鍵盤影響。
        for (x, y) in [(100, 100), (100, 100), (300, 100)] {
            s.add_action(shape(x, y, 100, 80));
        }
        s.tool_mode = ToolMode::Pick;
        s
    }

    fn click(s: &mut OverlaySession, x: i32, y: i32) {
        s.pick_press(x, y);
        s.pick_release(x, y);
    }

    include!("../../tests/0_tests/win_overlay.session.tests.rs");

    include!("../../tests/1_tests/win_overlay.session.tests.rs");
}
