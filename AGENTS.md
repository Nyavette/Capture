# Capture

Windows 截圖與剪貼簿管理工具。所有指令都在專案根目錄執行。

## 開發原則

- 效能優先。使用 Rust，介面用 Win32 與 GDI 自繪，不引入網頁前端或介面框架。
- 開機啟動沿用工作排程器的 Capture 任務，保留最高可用權限，不改用登錄檔 Run 項目。
- 測量截圖延遲時，從實際快捷鍵觸發，量到截圖畫面凍結為止。
- 用白話說明功能變化和驗證結果。

## 測試

- 修改程式前執行 `python app/tests/main.py start`。已有監看時不會重複啟動。
- 存檔後查看 `app/target/schedule/watch.log`，確認是本次修改的結果。
- 手動測試可雙擊 `app/tests/RunTests.bat`，或執行 `python app/tests/main.py once`。
- 測試直接放在 `app/tests/` 下的四個分組。頂層檔案只保留 `main.py` 和 `RunTests.bat`。
- `0_tests` 每次執行。`1_tests`、`3_tests`、`7_tests` 首次執行後，從整組通過起算，分別滿 1、3、7 天才再跑。
- 增刪或移動 Rust 測試檔時，同步更新 `app/src/` 的引用，用 `python app/tests/main.py check` 核對，`list` 查看分組。
- 排程會執行 Rust 測試和 Python 腳本，不會自動執行 PowerShell 腳本。
- 兩項文字辨識模型測試需要本機 `ocr-v1-release/` 內的 6 個 DLL 和 ONNX 檔案。

## 修改程式後

1. 先從系統匣結束 Capture。必要時用系統管理員權限關閉，避免覆蓋執行中的程式。
2. 執行 `cargo check --manifest-path app/Cargo.toml`，修正錯誤後重跑，通過再繼續。
3. 正式編譯只用 `app/build/build.bat`。雙擊或執行 `.\app\build\build.bat`，成功後根目錄會產生 `Capture.exe`。
4. 用 PowerShell 執行 `Start-Process .\Capture.exe -Verb RunAs`，確認程式已啟動。
5. 若改動介面或全螢幕截圖，列出需要使用者手動確認的操作與預期結果。

## 排查問題

- 測試失敗時先看失敗項目，修正後重跑。若該組未到期，另行驗證受影響的測試。
- 程式意外關閉時，查看 `%LOCALAPPDATA%\Nyavette\Capture\logs\crash.log`。
