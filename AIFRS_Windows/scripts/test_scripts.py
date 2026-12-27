"""Tests of the gate and of the licence check."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import gate
import notices

TRX = """<TestRun xmlns="http://microsoft.com/schemas/VisualStudio/TeamTest/2010">
<ResultSummary><Counters total="{total}" passed="{passed}" /></ResultSummary></TestRun>"""


class GateTests(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())

    def trx(self, total, passed):
        path = self.folder / "r.trx"
        path.write_text(TRX.format(total=total, passed=passed), encoding="utf-8")
        return path

    def test_every_test_must_run_and_pass(self):
        gate.check_trx(self.trx(3, 3))
        for total, passed in ((3, 2), (0, 0)):
            with self.assertRaises(gate.GateFailure):
                gate.check_trx(self.trx(total, passed))

    def coverage(self, covered, valid, where="guid"):
        (self.folder / where).mkdir(parents=True, exist_ok=True)
        (self.folder / where / "coverage.cobertura.xml").write_text(
            f'<coverage lines-covered="{covered}" lines-valid="{valid}" />', encoding="utf-8")

    def test_coverage_must_be_measured_and_reach_the_floor(self):
        with self.assertRaisesRegex(gate.GateFailure, "0 coverage results"):
            gate.check_coverage(self.folder, 98)
        for covered, valid, why in ((0, 200, "not measured"), (0, 0, "not measured"), (195, 200, "below")):
            self.coverage(covered, valid)
            with self.assertRaisesRegex(gate.GateFailure, why):
                gate.check_coverage(self.folder, 98)
        self.coverage(196, 200)
        self.coverage(196, 200, "trx/In/host")  # the logger's copy is not a second result
        gate.check_coverage(self.folder, 98)
        self.coverage(200, 200, "another")
        with self.assertRaisesRegex(gate.GateFailure, "2 coverage results"):
            gate.check_coverage(self.folder, 98)

    def test_an_ignored_rust_test_fails(self):
        gate.check_cargo_output("test result: ok. 4 passed; 0 failed; 0 ignored;")
        with self.assertRaises(gate.GateFailure):
            gate.check_cargo_output("test result: ok. 4 passed; 0 failed; 1 ignored;")

    def test_switched_off_tests_are_found(self):
        (self.folder / "a.rs").write_text("#[test]\n#[ig" + "nore]\nfn t() {}\n", encoding="utf-8")
        (self.folder / "b.cs").write_text("[Fact(Sk" + 'ip = "later")]\n', encoding="utf-8")
        (self.folder / "c.cs").write_text("var skipped = 1;\n", encoding="utf-8")
        self.assertEqual(sorted(gate.silenced(self.folder)), ["a.rs:2", "b.cs:1"])
        self.assertEqual(gate.silenced(), [])

    def test_an_unknown_stage_is_refused(self):
        self.assertEqual(gate.main(["nope"]), 2)


class SanitiserTests(unittest.TestCase):
    def test_linux_instruments_the_c_code_and_reports_leaks(self):
        env = gate.asan_environment("Linux")
        self.assertEqual(env["RUSTFLAGS"], "-Zsanitizer=address")
        self.assertIn("-fsanitize=address", env["CFLAGS"])
        self.assertEqual(env["ASAN_OPTIONS"], "detect_leaks=1")

    def test_windows_puts_the_runtime_on_the_path(self):
        env = gate.asan_environment("Windows", Path("runtime"))
        self.assertTrue(env["PATH"].startswith("runtime"))
        self.assertNotIn("CFLAGS", env)


class DocumentTests(unittest.TestCase):
    def test_the_readme_carries_the_whole_disclaimer(self):
        readme = (gate.ROOT / "README.md").read_text(encoding="utf-8")
        disclaimer = (gate.ROOT / "legal" / "DISCLAIMER.txt").read_text(encoding="utf-8").strip()
        self.assertIn(disclaimer, readme)

    def test_the_installer_shows_the_disclaimer_and_the_licence(self):
        script = (gate.ROOT / "installer" / "aifrs.iss").read_text(encoding="utf-8")
        self.assertIn("InfoBeforeFile=..\\legal\\DISCLAIMER.txt", script)
        self.assertIn("LicenseFile=..\\..\\LICENSE", script)


class LicenceTests(unittest.TestCase):
    def test_a_package_manifest_gives_its_licence_or_link(self):
        folder = Path(tempfile.mkdtemp())
        (folder / "x.nuspec").write_text(
            '<package xmlns="urn:x"><metadata><license type="expression">MIT</license>'
            "<licenseUrl>https://example.test/terms</licenseUrl></metadata></package>", encoding="utf-8")
        self.assertEqual(notices.nuget_licence(folder), ("MIT", "https://example.test/terms"))

    def test_permissive_choices_are_accepted(self):
        for expression in ("MIT", "MIT OR GPL-3.0", "Apache-2.0 WITH LLVM-exception", "MIT/Apache-2.0",
                           "(MIT OR Apache-2.0) AND Unicode-3.0"):
            self.assertTrue(notices.allowed(expression), expression)

    def test_copyleft_and_unknown_are_refused(self):
        for expression in ("", "GPL-3.0", "MIT AND GPL-2.0", "(GPL-3.0 OR LGPL-3.0) AND MIT", "Proprietary"):
            self.assertFalse(notices.allowed(expression), expression)


if __name__ == "__main__":
    unittest.main()
