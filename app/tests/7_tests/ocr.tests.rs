#[test]
#[ignore = "live Windows OCR integration"]
fn windows_ocr_recognizes_gdi_text() {
    let output = render_full(
        [255, 255, 255],
        0x00000000,
        42,
        "Segoe UI",
        "Capture OCR 123",
    );
    assert!(output.contains("capture"), "{output}");
    assert!(output.contains("ocr"), "{output}");
}

#[test]
#[ignore = "live Windows OCR accuracy benchmark: cargo test ocr_accuracy -- --ignored --nocapture"]
fn ocr_accuracy_benchmark() {
    let texts: [(&str, &str); 5] = [
        ("Microsoft JhengHei UI", "截圖工具文字識別測試"),
        ("Microsoft JhengHei UI", "設定檔儲存於使用者資料夾"),
        ("Segoe UI", "The quick brown fox jumps 2026"),
        ("Consolas", "https://example.com/path?id=42"),
        ("Microsoft JhengHei UI", "下載 Capture v1.2 版本"),
    ];
    // (名稱, 背景 RGB, 文字 COLORREF 0x00BBGGRR)
    let schemes: [(&str, [u8; 3], u32); 5] = [
        ("light", [255, 255, 255], 0x00000000),
        ("dark", [0x1E, 0x1E, 0x1E], 0x00D4D4D4),
        ("faint", [255, 255, 255], 0x00999999),
        ("button", [0x00, 0x67, 0xC0], 0x00FFFFFF),
        ("tinted", [0xFF, 0xF4, 0xCE], 0x00404040),
    ];
    let sizes = [11, 12, 13, 14, 16, 20];
    let mut per_scheme = std::collections::BTreeMap::new();
    let mut per_size = std::collections::BTreeMap::new();
    let (mut total_ok, mut total) = (0usize, 0usize);
    for (scheme, bg, fg) in schemes {
        for size in sizes {
            for (font, text) in texts {
                let got = render_full(bg, fg, size, font, text);
                let expect: Vec<char> = text
                    .to_lowercase()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                let got: Vec<char> = got.chars().filter(|c| !c.is_whitespace()).collect();
                let ok = expect.len().saturating_sub(edit_distance(&expect, &got));
                total_ok += ok;
                total += expect.len();
                let e = per_scheme.entry(scheme).or_insert((0, 0));
                e.0 += ok;
                e.1 += expect.len();
                let e = per_size.entry(size).or_insert((0, 0));
                e.0 += ok;
                e.1 += expect.len();
            }
        }
    }
    let pct = |(a, b): (usize, usize)| a as f64 * 100.0 / b as f64;
    println!("total {:.1}", pct((total_ok, total)));
    for (k, v) in per_scheme {
        println!("scheme {k} {:.1}", pct(v));
    }
    for (k, v) in per_size {
        println!("size {k} {:.1}", pct(v));
    }
}

#[test]
#[ignore = "排程分別準備已安裝及未安裝的環境"]
fn live_download_offer_matches_install_state() {
    use std::time::Duration;
    let installed = std::env::var("P_EXPECT_INSTALLED").unwrap() == "1";
    assert_eq!(super::model_files::installed(), installed);
    let (bgra, width, height) = render_bgra(
        [255, 255, 255],
        0,
        16,
        "Consolas",
        "#[derive(Clone, PartialEq)]",
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    submit(OcrJob {
        hwnd: 0,
        bgra,
        width,
        height,
        origin: (0, 0),
        reply: sender,
        window_alive: std::sync::Arc::downgrade(&std::sync::Arc::new(())),
    })
    .unwrap();
    let output = receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    let text: Vec<_> = output.words.iter().map(|w| w.text.as_str()).collect();
    println!(
        "RESULT installed={installed} offer_download={} text={text:?}",
        output.offer_download
    );
    assert_eq!(output.offer_download, !installed);
}

fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + (ca != cb) as usize)
                .min(prev[j + 1] + 1)
                .min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

fn render_full(bg: [u8; 3], fg: u32, size: i32, font: &str, text: &str) -> String {
    use std::sync::mpsc;
    use std::time::Duration;
    let (pixels, width, height) = render_bgra(bg, fg, size, font, text);
    let (sender, receiver) = mpsc::channel();
    submit(OcrJob {
        hwnd: 0,
        bgra: pixels,
        width,
        height,
        origin: (0, 0),
        reply: sender,
        window_alive: std::sync::Arc::downgrade(&std::sync::Arc::new(())),
    })
    .unwrap();
    receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap()
        .words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn render_bgra(bg: [u8; 3], fg: u32, size: i32, font: &str, text: &str) -> (Vec<u8>, u32, u32) {
    use windows_sys::Win32::Graphics::Gdi::*;
    let width = 520usize;
    let height = (size as usize * 3).max(40);
    let fill: Vec<u8> = (0..width * height)
        .flat_map(|_| [bg[2], bg[1], bg[0], 255])
        .collect();
    let (dc, bitmap, bits) =
        unsafe { crate::platform::windows::create_dib(width as i32, height as i32, &fill) };
    let font_name = crate::platform::windows::wide(font);
    let label = crate::platform::windows::wide(text);
    let hfont = unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            font_name.as_ptr(),
        )
    };
    let old = unsafe { SelectObject(dc, hfont as _) };
    unsafe {
        SetTextColor(dc, fg);
        SetBkMode(dc, TRANSPARENT as i32);
        TextOutW(
            dc,
            10,
            (height as i32 - size) / 2,
            label.as_ptr(),
            (label.len() - 1) as i32,
        );
        GdiFlush();
    }
    let pixels = unsafe { std::slice::from_raw_parts(bits, width * height * 4).to_vec() };
    unsafe {
        SelectObject(dc, old);
        DeleteObject(hfont as _);
        DeleteDC(dc);
        DeleteObject(bitmap as _);
    }
    (pixels, width as u32, height as u32)
}
