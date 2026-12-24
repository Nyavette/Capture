use super::*;
pub(super) unsafe fn begin_text_recognition(hwnd: HWND, st: &mut State) {
    let r = sel_rect(st);
    let left = r.left.clamp(0, st.width);
    let top = r.top.clamp(0, st.height);
    let right = r.right.clamp(0, st.width);
    let bottom = r.bottom.clamp(0, st.height);
    let width = (right - left).max(0) as u32;
    let height = (bottom - top).max(0) as u32;
    if width == 0 || height == 0 {
        return;
    }

    let source =
        std::slice::from_raw_parts(st.orig_bits, st.width as usize * st.height as usize * 4);
    let row_bytes = width as usize * 4;
    let mut bgra = vec![0u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let source_start = ((top as usize + row) * st.width as usize + left as usize) * 4;
        let target_start = row * row_bytes;
        bgra[target_start..target_start + row_bytes]
            .copy_from_slice(&source[source_start..source_start + row_bytes]);
    }

    st.style_menu = None;
    st.tool_mode = ToolMode::Select;

    st.text_recognition.begin(RecognitionRequest {
        hwnd: hwnd as isize,
        bgra,
        width,
        height,
        origin: (left, top),
    });
    request_repaint(hwnd, st);
}

pub(super) unsafe fn handle_ocr_complete(hwnd: HWND, st: &mut State) -> LRESULT {
    if st.text_recognition.complete() {
        request_repaint(hwnd, st);
    }
    0
}

pub(super) unsafe fn handle_text_lbutton_down(
    hwnd: HWND,
    st: &mut State,
    x: i32,
    y: i32,
) -> LRESULT {
    if let Some(text) = st.text_recognition.selection_mut() {
        if text.begin_pointer_selection(x, y) {
            SetCapture(hwnd);
        }
        request_repaint(hwnd, st);
    }
    0
}

pub(super) unsafe fn handle_text_mouse_move(hwnd: HWND, st: &mut State, x: i32, y: i32) -> LRESULT {
    st.cursor_x = x;
    st.cursor_y = y;
    if let Some(text) = st.text_recognition.selection_mut() {
        if text.update_pointer_selection(x, y) {
            request_repaint(hwnd, st);
        }
    }
    0
}

pub(super) unsafe fn handle_text_lbutton_up(hwnd: HWND, st: &mut State, x: i32, y: i32) -> LRESULT {
    if let Some(text) = st.text_recognition.selection_mut() {
        if text.finish_pointer_selection(x, y) {
            ReleaseCapture();
            request_repaint(hwnd, st);
        }
    }
    0
}

pub(super) unsafe fn handle_text_keydown(
    hwnd: HWND,
    st: &mut State,
    vk: u32,
    ctrl: bool,
) -> LRESULT {
    if vk == VK_ESCAPE as u32 {
        if let Some(text) = st.text_recognition.selection_mut() {
            if text.cancel_pointer_selection() {
                ReleaseCapture();
            }
        }
        st.leave_text_mode();
        request_repaint(hwnd, st);
    } else if vk == VK_A as u32 && ctrl {
        if let Some(text) = st.text_recognition.selection_mut() {
            text.select_all();
            request_repaint(hwnd, st);
        }
    } else if vk == VK_C as u32 && ctrl {
        finish_text_copy(hwnd, st);
    } else if vk == VK_D as u32 && !ctrl && st.text_recognition.offers_download() {
        crate::ocr::model_files::start_download(crate::toast::show_ocr_download_result);
        st.text_recognition.report_download_started();
        request_repaint(hwnd, st);
    } else if vk == VK_RETURN as u32 && can_open_language_settings(st) {
        open_language_settings(hwnd);
    }
    0
}

pub(super) unsafe fn finish_text_copy(hwnd: HWND, st: &mut State) {
    let text = st.text_recognition.selected_text();
    if let Some(text) = text {
        match crate::clipboard::copy_text(&text) {
            Ok(()) => {
                st.action = Some(OverlayAction::TextCopied(text.chars().count()));
                PostQuitMessage(0);
            }
            Err(error) => {
                log::error!("Copy text failed: {error}");
                st.text_recognition.report_copy_failure();
                request_repaint(hwnd, st);
            }
        }
    }
}

pub(super) fn can_open_language_settings(st: &State) -> bool {
    st.text_recognition.can_open_language_settings()
}

pub(super) unsafe fn open_language_settings(hwnd: HWND) {
    let operation = wide("open");
    let target = wide("ms-settings:regionlanguage");
    ShellExecuteW(
        hwnd,
        operation.as_ptr(),
        target.as_ptr(),
        ptr::null(),
        ptr::null(),
        SW_SHOWNORMAL,
    );
}
