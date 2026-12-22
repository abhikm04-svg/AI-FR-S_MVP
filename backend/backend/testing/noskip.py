"""Gate plugin (`-p backend.testing.noskip`): a test that did not run proves
nothing, so any skipped, expected-to-fail or deselected test fails the run."""
from __future__ import annotations

import pytest


class NoSkip:
    def __init__(self) -> None:
        self.unrun: list[str] = []

    def pytest_runtest_logreport(self, report: pytest.TestReport) -> None:
        # An xfail that fails is reported as skipped; one that passes is not.
        if report.skipped or hasattr(report, "wasxfail"):
            self.unrun.append(report.nodeid)

    def pytest_collectreport(self, report: pytest.CollectReport) -> None:
        if report.skipped:
            self.unrun.append(report.nodeid)

    def pytest_deselected(self, items: list[pytest.Item]) -> None:
        self.unrun.extend(item.nodeid for item in items)

    @pytest.hookimpl(trylast=True)
    def pytest_sessionfinish(self, session: pytest.Session) -> None:
        if self.unrun:
            session.exitstatus = pytest.ExitCode.TESTS_FAILED

    def pytest_terminal_summary(self, terminalreporter) -> None:
        if self.unrun:
            names = "\n".join(f"  {name}" for name in dict.fromkeys(self.unrun))
            terminalreporter.write_line(f"GATE: these tests did not run and pass:\n{names}", red=True)


def pytest_configure(config: pytest.Config) -> None:
    # One recorder per session, so nested runs cannot leak into each other.
    config.pluginmanager.register(NoSkip(), "no-skip-recorder")
