import pytest

pytest_plugins = ["pytester"]


def _run(pytester: pytest.Pytester, source: str, *args: str) -> pytest.RunResult:
    pytester.makepyfile(source)
    # The probe project has no async tests; keeping pytest-asyncio out keeps its warnings out.
    return pytester.runpytest("-p", "backend.testing.noskip", "-p", "no:cacheprovider", "-p", "no:asyncio", *args)


def test_a_clean_run_passes(pytester):
    result = _run(pytester, "def test_ok(): pass")
    assert result.ret == pytest.ExitCode.OK
    result.stdout.no_fnmatch_line("GATE:*")


@pytest.mark.parametrize(
    "source",
    [
        "import pytest\ndef test_x(): pytest.skip('later')",
        "import pytest\n@pytest.mark.skip\ndef test_x(): pass",
        "import pytest\n@pytest.mark.xfail\ndef test_x(): assert False",
        "import pytest\n@pytest.mark.xfail\ndef test_x(): pass",
        "import pytest\npytest.skip('whole module', allow_module_level=True)",
        "import pytest\n@pytest.fixture\ndef db(): pytest.skip('no db')\ndef test_x(db): pass",
    ],
    ids=["skip call", "skip mark", "xfail", "xpass", "module skip", "fixture skip"],
)
def test_anything_that_did_not_run_and_pass_fails_the_gate(pytester, source):
    result = _run(pytester, source + "\ndef test_ok(): pass")
    assert result.ret == pytest.ExitCode.TESTS_FAILED
    result.stdout.fnmatch_lines("GATE: these tests did not run and pass:*")


def test_deselecting_tests_fails_the_gate(pytester):
    result = _run(pytester, "def test_one(): pass\ndef test_two(): pass", "-k", "one")
    assert result.ret == pytest.ExitCode.TESTS_FAILED
    result.stdout.fnmatch_lines("*test_two")
