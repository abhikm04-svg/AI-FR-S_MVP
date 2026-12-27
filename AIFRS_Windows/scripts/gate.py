"""The gate for AIFRS for Windows: `python scripts/gate.py [stage ...]`.

A change is done only when every stage passes. A skipped test fails a stage just
as a failing test does.

  rust    format, lint, tests with a line-coverage floor
  memory  every Rust test again under AddressSanitizer (nightly Rust)
  audit   no dependency with a known vulnerability or warning (cargo-audit)
  dotnet  AIFRS.Core tests with a line-coverage floor
  scripts the gate's and the build scripts' own tests
  parity  the parity fixtures are still what the Python backend gives
  windows (Windows only) setup.exe, silent install, UI tests, uninstall

With no stage named, every stage this system can run is run; the ones that do not
build on the same output run side by side.
"""
from __future__ import annotations

import os
import platform
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
BACKEND = ROOT / "backend"
APP = ROOT / "app"

RUST_LINE_FLOOR = 95
# Pinned, so that a new nightly cannot change what the gate means.
NIGHTLY = "nightly-2026-12-25"
DOTNET_LINE_FLOOR = 98

# Ways a test can be switched off without failing.
SILENCERS = {
    ".rs": re.compile(r"#\[ignore|cfg_attr\([^)]*\bignore\b"),
    ".cs": re.compile(r"\bSkip(Unless|When)?\s*=|Assert\.Skip"),
}


class GateFailure(Exception):
    pass


def run(argv: list[str], cwd: Path = ROOT, env: dict[str, str] | None = None) -> str:
    """Runs a command, prints its output in one piece and returns it."""
    program = shutil.which(argv[0]) or argv[0]
    done = subprocess.run([program, *argv[1:]], cwd=cwd, capture_output=True, text=True,
                          env=None if env is None else {**os.environ, **env},
                          encoding="utf-8", errors="replace")
    output = done.stdout + done.stderr
    print(f"\n$ {' '.join(argv)}\n{output}", flush=True)
    if done.returncode != 0:
        raise GateFailure(f"`{' '.join(argv)}` exited with {done.returncode}")
    return output


def silenced(root: Path = ROOT) -> list[str]:
    found = []
    for path in root.rglob("*"):
        pattern = SILENCERS.get(path.suffix)
        if not pattern or {"target", "bin", "obj", "dist"} & set(path.relative_to(root).parts):
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if pattern.search(line):
                found.append(f"{path.relative_to(root)}:{number}")
    return found


def check_cargo_output(output: str) -> None:
    for ignored in re.findall(r"(\d+) ignored", output):
        if int(ignored):
            raise GateFailure(f"{ignored} Rust test(s) were ignored")


def check_trx(path: Path) -> None:
    """Every test in a .NET result file ran and passed."""
    counters = ElementTree.parse(path).getroot().find(".//{*}Counters")
    if counters is None:
        raise GateFailure(f"{path}: no test counters")
    total, passed = int(counters.get("total", 0)), int(counters.get("passed", 0))
    if total == 0 or passed != total:
        raise GateFailure(f"{path}: {passed} of {total} tests passed; none may fail or be skipped")
    print(f"{path.name}: all {total} tests passed")


def check_coverage(results: Path, floor: float) -> None:
    """One coverage result, with hits, at or above the floor. No result is a failure."""
    # The collector writes to a folder of its own; the trx logger keeps a second copy deeper down.
    found = sorted(results.glob("*/coverage.cobertura.xml"))
    if len(found) != 1:
        raise GateFailure(f"{results}: {len(found)} coverage results, where there must be one")
    root = ElementTree.parse(found[0]).getroot()
    covered, valid = int(root.get("lines-covered", 0)), int(root.get("lines-valid", 0))
    if valid == 0 or covered == 0:
        raise GateFailure(f"{found[0]}: no line was recorded as run ({covered} of {valid}); "
                          "the coverage was not measured")
    percent = 100 * covered / valid
    print(f"line coverage {percent:.2f}% ({covered} of {valid}), floor {floor}%")
    if percent < floor:
        raise GateFailure(f"line coverage {percent:.2f}% is below the {floor}% floor")


def rust_stage() -> None:
    run(["cargo", "fmt", "--check"], BACKEND)
    run(["cargo", "clippy", "--all-targets", "--locked", "--", "-D", "warnings"], BACKEND)
    check_cargo_output(run(
        ["cargo", "llvm-cov", "--locked", "--fail-under-lines", str(RUST_LINE_FLOOR)], BACKEND))
    # Speed means something only in an optimised build.
    run(["cargo", "run", "--release", "--locked", "--example", "whatif_speed"], BACKEND)


def asan_environment(system: str, runtime: Path | None = None) -> dict[str, str]:
    """What a sanitised build needs. On Linux the bundled C code (SQLite) is
    instrumented too and leaks are reported; on Windows the sanitiser's DLL,
    which comes with Visual Studio, has to be found at run time."""
    env = {"RUSTFLAGS": "-Zsanitizer=address", "RUSTDOCFLAGS": "-Zsanitizer=address",
           "CARGO_TARGET_DIR": str(BACKEND / "target" / "asan")}
    if system == "Linux":
        env.update(CC="clang", CFLAGS="-fsanitize=address -fno-omit-frame-pointer",
                   ASAN_OPTIONS="detect_leaks=1")
    elif runtime is not None:
        env["PATH"] = f"{runtime}{os.pathsep}{os.environ.get('PATH', '')}"
    return env


def windows_asan_runtime() -> Path:
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    install = run([str(vswhere), "-latest", "-property", "installationPath"]).strip().splitlines()[-1]
    found = sorted(Path(install).glob("VC/Tools/MSVC/*/bin/Hostx64/x64/clang_rt.asan_dynamic-x86_64.dll"))
    if not found:
        raise GateFailure("Visual Studio's AddressSanitizer runtime was not found")
    return found[-1].parent


def memory_stage() -> None:
    system = platform.system()
    if system not in ("Linux", "Windows"):
        raise GateFailure(f"the memory stage does not run on {system}")
    runtime = windows_asan_runtime() if system == "Windows" else None
    target = "x86_64-pc-windows-msvc" if system == "Windows" else "x86_64-unknown-linux-gnu"
    check_cargo_output(run(["cargo", f"+{NIGHTLY}", "test", "--locked", "--target", target], BACKEND,
                           asan_environment(system, runtime)))


def audit_stage() -> None:
    run(["cargo", "audit", "--deny", "warnings"], BACKEND)


def dotnet_stage() -> None:
    run(["cargo", "build", "--locked", "--bins", "--examples"], BACKEND)  # the .NET tests start the real backend and fakes
    results = ROOT / "app" / "AIFRS.Core.Tests" / "TestResults"
    shutil.rmtree(results, ignore_errors=True)
    # The collector, not coverlet.msbuild: that writes its hits as the test host exits, and a host
    # that is slow to exit is killed first (coverlet's KnownIssues.md), leaving 0%.
    run(["dotnet", "test", str(APP / "AIFRS.Core.Tests" / "AIFRS.Core.Tests.csproj"),
         "--logger", "trx;LogFileName=core.trx", "--results-directory", str(results),
         "--collect", "XPlat Code Coverage", "--",
         "DataCollectionRunSettings.DataCollectors.DataCollector.Configuration.ExcludeByAttribute="
         "GeneratedCodeAttribute"])
    check_trx(results / "core.trx")
    check_coverage(results, DOTNET_LINE_FLOOR)


def scripts_stage() -> None:
    found = silenced()
    if found:
        raise GateFailure("tests are switched off at " + ", ".join(found))
    output = run([sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-v"])
    if "skipped=" in output:
        raise GateFailure("a script test was skipped")


def parity_stage() -> None:
    """The committed fixtures are what the Python code still gives.
    Needs `pip install -r backend/requirements.txt` (the repository's Python backend)."""
    os.environ.setdefault("GEMINI_API_KEY", "not-used-by-the-fixtures")
    run([sys.executable, str(ROOT / "parity" / "generate.py"), "--check"])


def windows_stage() -> None:
    if platform.system() != "Windows":
        raise GateFailure("the windows stage needs Windows (CI runs it)")
    for script in ("build_windows.ps1", "test_installed.ps1"):
        run(["pwsh", "-NoProfile", "-File", str(ROOT / "scripts" / script)])


STAGES = {"rust": rust_stage, "memory": memory_stage, "audit": audit_stage, "dotnet": dotnet_stage, "scripts": scripts_stage,
          "parity": parity_stage, "windows": windows_stage}


def attempt(name: str) -> str:
    try:
        STAGES[name]()
        return "PASS"
    except (GateFailure, OSError, ElementTree.ParseError) as failure:
        return f"FAIL: {failure}"


def main(argv: list[str]) -> int:
    if argv[:1] == ["check-trx"] and len(argv) == 2:
        try:
            check_trx(Path(argv[1]))
        except (GateFailure, OSError, ElementTree.ParseError) as failure:
            print(failure, file=sys.stderr)
            return 1
        return 0

    names = argv or [n for n in STAGES if n != "windows" or platform.system() == "Windows"]
    unknown = [n for n in names if n not in STAGES]
    if unknown:
        print(f"Unknown stage(s): {', '.join(unknown)}. Choose from: {', '.join(STAGES)}", file=sys.stderr)
        return 2

    # rust, memory and dotnet share cargo's target folder (cargo locks it); windows rebuilds everything.
    together = [n for n in names if n != "windows"]
    workers = max(1, min(len(together), (os.cpu_count() or 2) // 2))
    with ThreadPoolExecutor(workers) as pool:
        results = dict(zip(together, pool.map(attempt, together)))
    if "windows" in names:
        results["windows"] = attempt("windows")

    print("\n===== gate =====")
    for name, result in results.items():
        print(f"  {name:<8} {result}")
    if "windows" not in results:
        print("  windows  not run here (needs Windows; CI runs it)")
    passed = all(r == "PASS" for r in results.values())
    print("GATE PASSED" if passed else "GATE FAILED")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
