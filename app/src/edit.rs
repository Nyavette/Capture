use crate::win_overlay::shapes::DrawAction;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ShapeKind {
    Rectangle,
    Ellipse,
}

#[derive(Clone, PartialEq)]
pub(crate) struct BrushStroke {
    pub points: Vec<(i32, i32)>,
    pub color: u32,
    pub thickness: i32,
}

/// 輸出用的編輯結果：選取區（螢幕座標，已裁切至畫面內）與依顯示順序排列的標註。
/// 標註保留螢幕座標，由 `image_edit::render` 以選取區左上角為原點換算。
#[derive(Default)]
pub(crate) struct EditPlan {
    pub selection: Option<(u32, u32, u32, u32)>,
    pub actions: Vec<DrawAction>,
}
