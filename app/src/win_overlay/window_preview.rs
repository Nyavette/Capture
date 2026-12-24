// 與凍結畫面一起記下前後順序，移動滑鼠時只查矩形。
use super::session::WindowTarget;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
    UI::WindowsAndMessaging::*,
};

pub(super) unsafe fn snapshot(width: i32, height: i32) -> Vec<WindowTarget> {
    struct Snapshot {
        width: i32,
        height: i32,
        windows: Vec<WindowTarget>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || hwnd == GetShellWindow() {
            return 1;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let name = &class[..n as usize];
        if ["WorkerW", "Progman", "tooltips_class32", "CaptureOverlay"]
            .iter()
            .any(|s| name.iter().copied().eq(s.encode_utf16()))
        {
            return 1;
        }
        let mut hidden = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut hidden).cast(), 4);
        if hidden != 0 {
            return 1;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        ) < 0
            && GetWindowRect(hwnd, &mut r) == 0
        {
            return 1;
        }
        let s = &mut *(data as *mut Snapshot);
        if let Some((l, t, r, b)) = super::clamp_preselect(
            (r.left, r.top, r.right - r.left, r.bottom - r.top),
            s.width,
            s.height,
        ) {
            let Some(window) =
                WindowTarget::from_clipped([l, t, r, b], (s.width, s.height), || {
                    IsZoomed(hwnd) != 0
                })
            else {
                return 0;
            };
            s.windows.push(window);
        }
        1
    }
    let mut s = Snapshot {
        width,
        height,
        windows: Vec::new(),
    };
    EnumWindows(Some(collect), (&raw mut s) as LPARAM);
    s.windows
}
