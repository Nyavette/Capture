"""Run with python -B app/tests/0_tests/test_schedule.py. No changes to the real schedule."""
import unittest
from unittest.mock import patch
from tempfile import TemporaryDirectory
from pathlib import Path
import json
import subprocess

import sys
from contextlib import redirect_stdout
from io import StringIO

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import main as s


class ScheduleTests(unittest.TestCase):
    def setUp(self):
        # 模擬排程時不能再次啟動這個檔案或執行真正的圖示檢查。
        runner = patch.object(s, "run_script", return_value=True)
        self.launch_script = runner.start()
        self.addCleanup(runner.stop)
        log = redirect_stdout(StringIO())
        log.__enter__()
        self.addCleanup(log.__exit__, None, None, None)
        self.plan = s.group_plan()
        self.state = {"passed": {"1": 100, "3": 100, "7": 100}}

    def test_background_failure_is_retried(self):
        plan = {"normal": 0, "background": 1}
        with TemporaryDirectory() as folder, patch.object(s, "CACHE", Path(folder)), \
                patch.object(s, "STATE", Path(folder) / "state.json"), \
                patch.object(s, "group_plan", return_value=plan), \
                patch.object(s, "binary_and_names", return_value=("test", set(plan), {"background"})), \
                patch.object(s, "run_group", return_value=True) as normal, \
                patch.object(s, "run_selected", return_value=False) as background:
            self.assertFalse(s.run({}))
            normal.assert_called_once_with("test", ["normal"])
            background.assert_called_once_with("test", ["background"])
            self.assertNotIn("1", json.loads(s.STATE.read_text())["passed"])
            background.return_value = True
            self.assertTrue(s.run({}))
            self.assertIn("1", json.loads(s.STATE.read_text())["passed"])

    def test_weekly_icon_failure_keeps_group_due(self):
        icon = "platform::windows::taskbar_icons::taskbar_icons_are_set"
        self.assertEqual(self.plan[icon], 7)
        with TemporaryDirectory() as folder, patch.object(s, "CACHE", Path(folder)), \
                patch.object(s, "STATE", Path(folder) / "state.json"), \
                patch.object(s, "binary_and_names", return_value=("test", set(self.plan), {icon})), \
                patch.object(s, "run_group", return_value=True), \
                patch.object(s, "run_selected", return_value=False) as background:
            self.assertFalse(s.run())
            self.launch_script.assert_called_once_with(s.GROUPS[0] / "test_schedule.py")
            background.assert_called_once_with("test", [icon])
            self.assertNotIn("7", json.loads(s.STATE.read_text())["passed"])
            background.return_value = True
            self.assertTrue(s.run())
            self.assertIn("7", json.loads(s.STATE.read_text())["passed"])
            self.launch_script.return_value = False
            self.assertFalse(s.run())
            self.assertEqual(background.call_count, 2)

    def test_tests_root_allows_only_four_folders_and_two_files(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            for name in ("0_tests", "1_tests", "3_tests", "7_tests"):
                (root / name).mkdir()
            for name in ("main.py", "RunTests.bat"):
                (root / name).touch()
            s.check_layout(root)
            for name in ("extra.txt", "test.rs", ".hidden"):
                (root / name).touch()
                with self.assertRaisesRegex(ValueError, name):
                    s.check_layout(root)
                (root / name).unlink()
            for name in ("manual", "__pycache__"):
                (root / name).mkdir()
                with self.assertRaisesRegex(ValueError, name):
                    s.check_layout(root)
                (root / name).rmdir()
            (root / "7_tests").rmdir()
            with self.assertRaisesRegex(ValueError, "7_tests"):
                s.check_layout(root)
            (root / "7_tests").touch()
            with self.assertRaisesRegex(ValueError, "7_tests"):
                s.check_layout(root)
            (root / "7_tests").unlink()
            (root / "7_tests").mkdir()
            (root / "RunTests.bat").unlink()
            with self.assertRaisesRegex(ValueError, "RunTests.bat"):
                s.check_layout(root)
            (root / "RunTests.bat").mkdir()
            with self.assertRaisesRegex(ValueError, "RunTests.bat"):
                s.check_layout(root)

    def test_sources_may_load_but_not_define_tests(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            group = root / "tests" / "7_tests"
            group.mkdir(parents=True)
            (group / "valid.rs").write_text("#[test] fn valid() {}")
            src = root / "src"
            src.mkdir()
            path = src / "sample.rs"
            path.write_text(
                '#[cfg(test)] mod tests { include!("../tests/7_tests/valid.rs"); }\n'
                '// #[test]\n/* outer /* inner */ #[test] */\n'
                'const EXAMPLE: &str = r#"#[test]"#;\n'
            )
            s.check_locations(root)
            for attr in ("#[test]", "# [ /* note */ test ]", "#[tokio::test]",
                         "#[cfg_attr(test, test)]", "#[bench]", "#[test_case(1)]"):
                path.write_text("// example\n    " + attr + " fn misplaced() {}")
                with self.assertRaisesRegex(ValueError, "src/sample.rs:2"):
                    s.check_locations(root)
            path.unlink()
            (root / "misc.py").write_text("def test_elsewhere(): pass")
            with self.assertRaisesRegex(ValueError, "misc.py:1"):
                s.check_locations(root)

    def test_time_boundaries(self):
        for day in s.PERIODS:
            cutoff = 100 + day * 86400
            self.assertFalse(s.due(day, self.state["passed"], cutoff - 1))
            self.assertTrue(s.due(day, self.state["passed"], cutoff))

    def test_first_run_and_clock_rollback(self):
        for day in s.GROUPS:
            self.assertTrue(s.due(day, {}, 99))
            self.assertEqual(s.due(day, self.state["passed"], 99), day == 0)

    def test_skip_recent_day_without_skipping_three_days(self):
        now = 800000
        state = {"passed": {"1": now - 100, "3": now - 259200, "7": now - 500000}}
        with TemporaryDirectory() as folder, patch.object(s, "CACHE", Path(folder)), \
                patch.object(s, "STATE", Path(folder) / "state.json"), \
                patch.object(s, "binary_and_names", return_value=("test", set(self.plan), set())), \
                patch.object(s, "run_group", return_value=True) as launch, patch.object(s.time, "time", return_value=now):
            s.STATE.write_text(json.dumps(state))
            self.assertTrue(s.run())
            self.assertEqual([call.args[1] for call in launch.call_args_list],
                             [[n for n, d in self.plan.items() if d == day] for day in (0, 3)])
            self.assertEqual(json.loads(s.STATE.read_text())["passed"], {**state["passed"], "3": now})

    def test_groups_validate_names_and_intervals(self):
        groups = [(0, ("a",)), (1, ("b", "c")), (3, ("d",)), (7, ("e",))]
        self.assertEqual(s.group_plan(groups), dict(a=0, b=1, c=1, d=3, e=7))
        for invalid in [(7, ("a",)), (2, ("f",)), (1, ("",))]:
            with self.assertRaises(ValueError):
                s.group_plan(groups + [invalid])

    def test_no_early_runs_even_after_edits_or_legacy_retry(self):
        plan = {"always": 0, "daily": 1, "three": 3, "weekly": 7}
        with TemporaryDirectory() as folder, patch.object(s, "CACHE", Path(folder)), \
                patch.object(s, "STATE", Path(folder) / "state.json"), \
                patch.object(s, "group_plan", return_value=plan), \
                patch.object(s, "binary_and_names", return_value=("test", set(plan), {"weekly"})), \
                patch.object(s, "run_group", return_value=True) as normal, \
                patch.object(s, "run_selected") as background, patch.object(s.time, "time", return_value=101):
            s.STATE.write_text(json.dumps(dict(self.state, retry=["daily", "weekly"])))
            self.assertTrue(s.run({"src/main.rs": [1, 2]}))
            normal.assert_called_once_with("test", ["always"])
            background.assert_not_called()
            self.launch_script.assert_called_once_with(s.GROUPS[0] / "test_schedule.py")
            state = json.loads(s.STATE.read_text())
            self.assertEqual(state["passed"], self.state["passed"])
            self.assertNotIn("retry", state)

    def test_skipped_tests_do_not_count_as_passed(self):
        with TemporaryDirectory() as folder, patch.object(s, "CACHE", Path(folder)), \
                patch.object(s.subprocess, "run") as launch:
            launch.return_value = subprocess.CompletedProcess([], 0, b"test result: ok. 1 passed; 1 ignored")
            self.assertFalse(s.run_group("test", ["one", "two"]))


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    sys.exit(0 if result.testsRun and result.wasSuccessful() and not result.skipped else 1)
