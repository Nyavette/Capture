use super::*;
impl OverlaySession {
    // ── 復原與重做 ──

    pub(super) fn add_action(&mut self, action: DrawAction) {
        self.draw_actions.push(action);
        self.record(Change::Remove(self.draw_actions.len() - 1));
    }

    pub(super) fn record(&mut self, undo: Change) {
        self.undo_stack.push(undo);
        self.redo_stack.clear();
    }

    /// 套用一次修改並回傳反向的修改。紀錄與標註只會經由 `record`、`apply`、
    /// `clear_actions` 一起變動，所以紀錄裡的位置必定有效。
    pub(super) fn apply(&mut self, change: Change) -> Change {
        let (inverse, touched) = match change {
            Change::Insert(index, action) => {
                self.draw_actions.insert(index, action);
                (Change::Remove(index), Some(index))
            }
            Change::Remove(index) => (Change::Insert(index, self.draw_actions.remove(index)), None),
            Change::Replace(index, action) => {
                let old = std::mem::replace(&mut self.draw_actions[index], action);
                (Change::Replace(index, old), Some(index))
            }
            Change::Reorder { from, to } => {
                let action = self.draw_actions.remove(from);
                self.draw_actions.insert(to, action);
                (Change::Reorder { from: to, to: from }, Some(to))
            }
        };
        // 選擇模式下，復原或重做後選取被改動的那個物件。
        self.picked_index = touched.filter(|_| self.tool_mode == ToolMode::Pick);
        self.hover_index = None;
        if self.tool_mode == ToolMode::Pick {
            // 選取的物件可能換了種類，樣式選單不再對應。
            self.style_menu = None;
        }
        inverse
    }

    /// 拖曳樣式滑桿期間不接受其他修改：放開時才把整段拖曳記成一步。
    pub(super) fn style_drag_active(&self) -> bool {
        self.style_before.is_some()
    }

    pub(in crate::win_overlay) fn can_undo(&self) -> bool {
        !self.style_drag_active()
            && (self.brush_stroke.is_some()
                || self.object_drag.is_some()
                || !self.undo_stack.is_empty())
    }

    pub(in crate::win_overlay) fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
            && self.brush_stroke.is_none()
            && self.object_drag.is_none()
            && !self.style_drag_active()
    }

    /// 復原一步：進行中的筆畫或拖曳直接取消；否則退回上一次修改。
    pub(in crate::win_overlay) fn undo(&mut self) {
        if !self.can_undo() || self.brush_stroke.take().is_some() || self.cancel_object_drag() {
            return;
        }
        if let Some(change) = self.undo_stack.pop() {
            let inverse = self.apply(change);
            self.redo_stack.push(inverse);
        }
    }

    pub(in crate::win_overlay) fn redo(&mut self) {
        if !self.can_redo() {
            return;
        }
        if let Some(change) = self.redo_stack.pop() {
            let inverse = self.apply(change);
            self.undo_stack.push(inverse);
        }
    }

    /// 清除所有標註與修改紀錄（重新框選時）。
    pub(in crate::win_overlay) fn clear_actions(&mut self) {
        self.draw_actions.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.picked_index = None;
        self.hover_index = None;
        self.object_drag = None;
        self.lift = None;
        self.style_before = None;
    }
}
