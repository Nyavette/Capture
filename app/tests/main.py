"""Windows development helper. No dependencies outside Python 3 and Cargo."""
import argparse
import ast
import ctypes
from ctypes import wintypes as win
import json
import msvcrt
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "schedule"
STATE = CACHE / "state.json"
PERIODS = (1, 3, 7)

GROUPS = {d: ROOT / "tests" / f"{d}_tests" for d in (0, *PERIODS)}


def scripts(folder):
    return sorted(p for p in folder.iterdir() if p.is_file() and p.suffix.lower() == ".py")


def run_script(path):
    command = [sys.executable, "-B", "-X", "utf8", str(path)]
    try:
        result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, timeout=60,
                                creationflags=subprocess.CREATE_NO_WINDOW)
    except (OSError, subprocess.TimeoutExpired) as error:
        print(f"{path.name} 執行失敗：{error}", flush=True)
        return False
    output = result.stdout.decode("utf-8", errors="replace")
    print(output, flush=True)
    return result.returncode == 0


def read_names(folder):
    # File names mirror the Rust module path, e.g. capture.tests.rs.
    for path in sorted(folder.glob("*.rs")):
        module = path.stem.replace(".", "::")
        source = path.read_text(encoding="utf-8-sig")
        for name in re.findall(r"(?m)^#\[test\]\s+(?:#\[ignore[^\n]*\]\s+)?fn\s+(\w+)\s*\(", source):
            yield f"{module}::{name}"


# Only real test declarations count. Loading cases from a group via include! is allowed.
SKIP_DIRS = {".git", ".hg", ".svn", "target", "build-cache", ".venv", "__pycache__", "node_modules"}
RUST_TOKEN = re.compile(
    r'//[^\n]*|/\*|(?:br|cr|r)(?P<hashes>#{0,255})".*?"(?P=hashes)'
    r'|"(?:[^"\\]|\\.)*"|\'(?:\\.|[^\\\n\'])\'', re.S)
BLOCK_MARK = re.compile(r"/\*|\*/")
RUST_TEST = re.compile(
    r'#\s*\[\s*(?:'
    r'(?:::\s*)?(?:\w+\s*::\s*)*(?:test|bench|rstest|test_case)\b'
    r'|cfg_attr\s*\([^]]*?,\s*(?:\w+\s*::\s*)*(?:test|bench|rstest|test_case)\b)')


def rust_test_lines(text):
    if "#" not in text or not ("test" in text or "bench" in text):
        return
    # Mask comments and literals without shifting source lines. Rust block comments nest.
    clean = []
    start = 0
    while token := RUST_TOKEN.search(text, start):
        clean.append(text[start:token.start()])
        start = token.end()
        if token.group() == "/*":
            depth = 1
            while depth:
                marker = BLOCK_MARK.search(text, start)
                if not marker:
                    start = len(text)
                    break
                depth += 1 if marker.group() == "/*" else -1
                start = marker.end()
        clean.append(" " + "\n" * text.count("\n", token.start(), start))
    clean.append(text[start:])
    code = "".join(clean)
    for match in RUST_TEST.finditer(code):
        yield code.count("\n", 0, match.start()) + 1


def project_sources(root):
    for base, dirs, names in os.walk(root):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
        for name in names:
            if name.lower().endswith((".rs", ".py", ".ps1")):
                yield Path(base) / name


def check_locations(root):
    groups = {root / "tests" / f"{day}_tests" for day in (0, 1, 3, 7)}
    errors = []
    for path in project_sources(root):
        if path.parent in groups and path.resolve().parent == path.parent:
            continue
        rel = path.relative_to(root).as_posix()
        text = path.read_text(encoding="utf-8-sig")
        if path.suffix.lower() == ".rs":
            lines = rust_test_lines(text)
        elif path.suffix.lower() == ".py":
            tree = ast.parse(text, filename=str(path))
            lines = [n.lineno for n in ast.walk(tree)
                     if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef))
                     and n.name.startswith("test_")]
        else:
            lines = [i for i, line in enumerate(text.splitlines(), 1)
                     if re.match(r"(?i)^\s*(Describe|It|Context)\s+['\"]", line)]
        errors.extend(f"{rel}:{line}" for line in lines)
    if errors:
        raise ValueError("測試只能放在 app/tests 下的 0_tests、1_tests、3_tests、7_tests，請移動：" +
                         "、".join(sorted(errors)))


def check_layout(folder):
    folders = {"0_tests", "1_tests", "3_tests", "7_tests"}
    files = {"RunTests.bat", "main.py"}
    actual = {p.name: p for p in folder.iterdir()}
    required = folders | files
    errors = []
    for label, names in (("多出", actual.keys() - required), ("缺少", required - actual.keys())):
        if names:
            errors.append(label + " " + "、".join(sorted(names)))
    for name in sorted(required & actual.keys()):
        path = actual[name]
        correct = path.is_dir() if name in folders else path.is_file()
        if not correct or path.resolve() != path:
            errors.append(name + (" 必須是資料夾" if name in folders else " 必須是檔案"))
    if errors:
        raise ValueError("app/tests 頂層不符合規定，" + "，".join(errors))


def group_plan(groups=None):
    if groups is None:
        check_layout(ROOT / "tests")
        check_locations(ROOT)
        groups = ((day, read_names(path)) for day, path in GROUPS.items())
    plan = {}
    for day, names in groups:
        if day not in (0, *PERIODS):
            raise ValueError(f"Invalid test period: {day}")
        for name in names:
            if not name or name in plan:
                raise ValueError(f"Empty or duplicate test: {name}")
            plan[name] = day
    if not plan:
        raise ValueError("Empty test plan")
    return plan


def snapshot():
    files = list(project_sources(ROOT))
    files += [ROOT / n for n in ("Cargo.toml", "Cargo.lock", "build/build.bat", "build/capture.rc",
                                  "build/capture.manifest", "assets/capture.ico", "assets/capture-tray-32.rgba")]
    files.extend((ROOT / "tests").iterdir())
    result = {}
    for path in files:
        try:
            stat = path.stat()
        except FileNotFoundError:
            continue
        result[path.relative_to(ROOT).as_posix()] = [stat.st_mtime_ns, stat.st_size]
    return result


def due(day, passed, now):
    last = passed.get(str(day))
    return day == 0 or last is None or now - last >= day * 86400


def binary_and_names():
    result = subprocess.run(["cargo", "test", "--locked", "--bin", "capture", "--no-run",
                             "--message-format=json-render-diagnostics"], cwd=ROOT,
                            stdout=subprocess.PIPE, check=True)
    exe = next(m["executable"] for m in map(json.loads, result.stdout.splitlines())
               if m.get("executable") and m["profile"]["test"])

    def names(*args):
        lines = subprocess.check_output([exe, "--list", *args], cwd=ROOT).decode().splitlines()
        return {s.removesuffix(": test") for s in lines if s.endswith(": test")}
    return exe, names(), names("--ignored")


@contextmanager
def lock(name):
    with (CACHE / name).open("a+b") as f:
        f.seek(0)
        msvcrt.locking(f.fileno(), msvcrt.LK_LOCK if name == "run.lock" else msvcrt.LK_NBLCK, 1)
        yield  # Closing the file releases the Windows lock, even after a crash.


def validate_binary(plan):
    exe, active, isolated = binary_and_names()
    if active != set(plan):
        raise ValueError(f"Check app/tests/*_tests/*.rs and Rust include! paths: missing={sorted(active - plan.keys())}, "
                         f"stale={sorted(plan.keys() - active)}")
    return exe, isolated


def run(files=None):
    with lock("run.lock"):
        state = json.loads(STATE.read_text()) if STATE.exists() else {}
        state.pop("retry", None)  # Older versions kept individual retries.
        plan = group_plan()
        exe, isolated = validate_binary(plan)
        passed = state.setdefault("passed", {})
        success = True
        now = time.time()
        for day in GROUPS:
            if not due(day, passed, now):
                print(f"{day}_tests  跳過，上次通過未滿 {day * 24} 小時", flush=True)
                continue
            tests = [name for name, period in plan.items() if period == day]
            extra = scripts(GROUPS[day])
            print(time.strftime("%Y-%m-%d %H:%M:%S"),
                  f"{day}_tests  執行 {len(tests)} 項 Rust 測試及 {len(extra)} 個檢查檔", flush=True)
            normal = [name for name in tests if name not in isolated]
            background = [name for name in tests if name in isolated]
            ok = run_group(exe, normal) if normal else True
            if background:
                ok = run_selected(exe, background) and ok
            for path in extra:
                print(f"執行 {path.name}", flush=True)
                ok = run_script(path) and ok
            success &= ok
            if ok and day:
                passed[str(day)] = time.time()
                save_state(state)
        if files is not None:
            state["files"] = files
            save_state(state)
        print("本次到期測試全部通過" if success else "有測試失敗，該組通過時間未更新", flush=True)
        return success


def save_state(state):
    temp = STATE.with_suffix(".tmp")
    temp.write_text(json.dumps(state), encoding="ascii")
    temp.replace(STATE)


MODELS = ROOT.parent / "ocr-v1-release"


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        _, mode, name = self.path.split("/")
        if name not in self.server.files or mode not in ("ok", "bad"):
            return self.send_error(404)
        payload = self.server.files[name].read_bytes()
        if mode == "bad":
            payload = bytes([payload[0] ^ 1]) + payload[1:]
        self.send_response(200)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


OFFER = "ocr::tests::live_download_offer_matches_install_state"
DOWNLOAD = "ocr::model_files::tests::download_installs_verified_files_and_rejects_tampered_ones"


def run_isolated(binary, tests, *, port=0, installed_files=None):
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as temp:
        if installed_files:
            dest = Path(temp) / "ocr-v1"
            dest.mkdir()
            for path in installed_files.values():
                shutil.copyfile(path, dest / path.name)
        base = f"http://127.0.0.1:{port}"
        env = dict(os.environ, TEMP=temp, TMP=temp, APPDATA=temp, LOCALAPPDATA=temp,
                   P_SERVER=base + "/ok", P_BAD_SERVER=base + "/bad",
                   CAPTURE_TEST_ROOT=temp, P_EXPECT_INSTALLED=str(int(bool(installed_files))))
        result = subprocess.run(
            [binary, "--ignored", "--exact", "--nocapture", "--test-threads=1", *tests],
            env=env, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=240)
        print(result.stdout.decode("utf-8", errors="replace"), flush=True)
        return result.returncode == 0 and f"test result: ok. {len(tests)} passed;".encode() in result.stdout


def run_selected(binary, tests):
    # Only the two model tests need the optional local files.
    ordinary = [name for name in tests if name not in (OFFER, DOWNLOAD)]
    model_tests = [name for name in tests if name in (OFFER, DOWNLOAD)]
    try:
        ok = run_isolated(binary, ordinary) if ordinary else True
        if not model_tests:
            return ok
        files = {p.name: p for p in MODELS.glob("*") if p.suffix in (".dll", ".onnx")}
        if len(files) != 6:
            print(f"缺少文字辨識測試檔案，請確認 {MODELS} 內有 6 個 .dll 和 .onnx 檔案。")
            return False
        with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
            server.files = files
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                ok = run_isolated(binary, model_tests, port=server.server_port) and ok
            finally:
                server.shutdown()
        if OFFER in model_tests:
            ok = run_isolated(binary, [OFFER], installed_files=files) and ok
        return ok
    except (OSError, subprocess.TimeoutExpired) as error:
        print(error, flush=True)
        return False


def run_group(exe, tests):
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        env = dict(os.environ, TEMP=tmp, TMP=tmp, LOCALAPPDATA=tmp, APPDATA=tmp,
                   CAPTURE_TEST_ROOT=tmp)
        try:
            result = subprocess.run([exe, "--exact", "--quiet", *tests], cwd=ROOT, env=env,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
        except subprocess.TimeoutExpired:
            print("測試超時", flush=True)
            return False
    ok = result.returncode == 0 and f"test result: ok. {len(tests)} passed;".encode() in result.stdout
    if not ok:
        print(result.stdout.decode(errors="replace"), flush=True)
    else:
        print(f"通過 {len(tests)} 項", flush=True)
    return ok


@contextmanager
def notifications():
    # Wait for filesystem events rather than reading all source files while idle.
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    first = kernel.FindFirstChangeNotificationW
    first.argtypes = [win.LPCWSTR, win.BOOL, win.DWORD]
    first.restype = win.HANDLE
    again = kernel.FindNextChangeNotification
    close = kernel.FindCloseChangeNotification
    again.argtypes = close.argtypes = [win.HANDLE]
    wait = kernel.WaitForMultipleObjects
    wait.argtypes = [win.DWORD, ctypes.POINTER(win.HANDLE), win.BOOL, win.DWORD]
    wait.restype = win.DWORD
    handles = []
    try:
        for folder in (ROOT, ROOT / "src", ROOT / "tests", ROOT / "assets", ROOT / "build", CACHE):
            handle = first(str(folder), folder.name in ("src", "tests"), 1 | 2 | 8 | 16)
            if handle == win.HANDLE(-1).value:
                raise ctypes.WinError(ctypes.get_last_error())
            handles.append(handle)
        events = (win.HANDLE * len(handles))(*handles)

        def wait_for_save():
            index = wait(len(events), events, False, 0xFFFFFFFF)
            if index >= len(events) or not again(events[index]):
                raise ctypes.WinError(ctypes.get_last_error())
        yield wait_for_save
    finally:
        for handle in handles:
            close(handle)


def watch():
    with lock("watch.lock"), notifications() as wait_for_save:
        marker = CACHE / "watch.pid"
        marker.write_text(str(os.getpid()))
        try:
            last = json.loads(STATE.read_text()).get("files") if STATE.exists() else None
            while marker.exists():
                current = snapshot()
                if current != last:
                    time.sleep(0.25)
                    if snapshot() != current:
                        continue
                    try:
                        run(current)
                    except Exception:
                        traceback.print_exc()
                    last = current
                if marker.exists():
                    wait_for_save()
        finally:
            marker.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["check", "watch", "start", "stop", "once", "list"])
    action = parser.parse_args().action
    CACHE.mkdir(parents=True, exist_ok=True)
    os.environ["PATH"] = str(Path.home() / ".cargo/bin") + os.pathsep + os.environ["PATH"]
    if action in ("watch", "start"):
        check_layout(ROOT / "tests")
        check_locations(ROOT)
    if action == "check":
        validate_binary(group_plan())
        print("app/tests 頂層和測試位置檢查通過。")
        return 0
    if action == "list":
        plan = group_plan()
        for day, folder in GROUPS.items():
            for name, period in plan.items():
                if period == day:
                    print(day, name)
            for path in scripts(folder):
                print(day, path.name)
    elif action == "stop":
        (CACHE / "watch.pid").unlink(missing_ok=True)
    elif action == "start":
        try:
            with lock("watch.lock"):
                pass
        except OSError:
            print("Already watching")
            return 0
        with (CACHE / "watch.log").open("a", encoding="utf-8") as log:
            child = subprocess.Popen([sys.executable, "-u", "-X", "utf8", __file__, "watch"], cwd=ROOT,
                                     stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                     creationflags=subprocess.CREATE_NO_WINDOW)
        for _ in range(60):
            marker = CACHE / "watch.pid"
            if marker.exists() and marker.read_text() == str(child.pid):
                print(f"Watching (PID {child.pid}), log: {CACHE / 'watch.log'}")
                return 0
            if child.poll() is not None:
                break
            time.sleep(0.05)
        raise RuntimeError(f"Watcher did not start. See {CACHE / 'watch.log'}")
    elif action == "watch":
        watch()
    else:
        return int(not run())
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except ValueError as error:
        sys.exit(str(error))
