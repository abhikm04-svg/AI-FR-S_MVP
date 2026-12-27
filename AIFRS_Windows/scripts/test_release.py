"""Tests of the release script against a stand-in for GitHub; nothing is published."""
from __future__ import annotations

import hashlib
import tempfile
import unittest
from pathlib import Path

import release

SHA = "a" * 40
VERSION = next(iter(release.app_versions().values()))
TAG = f"aifrs-v{VERSION}"
BUILT = b"the tested installer"


class FakeGitHub:
    def __init__(self):
        self.on_develop = "identical"
        self.runs = [{"id": 7, "head_sha": SHA, "status": "completed", "conclusion": "success"}]
        self.checks = [{"name": "installer", "status": "completed", "conclusion": "success"}]
        self.releases: list[dict] = []
        self.served = BUILT
        self.commands: list[tuple[str, ...]] = []
        self.notes = ""

    def api(self, path):
        if "/compare/" in path:
            return {"status": self.on_develop}
        if "/check-runs" in path:
            page = int(path.rsplit("=", 1)[1])
            return {"check_runs": self.checks[(page - 1) * 100:page * 100]}
        if "/workflows/" in path:
            assert "event=push&branch=develop" in path and SHA in path
            return {"workflow_runs": self.runs}
        return self.releases

    def run(self, *args):
        self.commands.append(args)
        if args[:2] == ("run", "download"):
            folder = Path(args[args.index("--dir") + 1])
            folder.mkdir(parents=True)
            (folder / "setup.exe").write_bytes(BUILT)
        elif args[:2] == ("release", "create"):
            self.releases.append({"tag_name": args[2], "draft": True, "assets": []})
            self.notes = Path(args[args.index("--notes-file") + 1]).read_text(encoding="utf-8")
        elif args[:2] == ("release", "upload"):
            assets = self.releases[0]["assets"]
            assets[:] = [a for a in assets if a["name"] != "setup.exe"] + [{"name": "setup.exe"}]
        elif args[:2] == ("release", "download"):
            folder = Path(args[args.index("--dir") + 1])
            folder.mkdir(parents=True)
            (folder / "setup.exe").write_bytes(self.served)
        elif "--draft=false" in args:
            self.releases[0]["draft"] = False
        return ""

    @property
    def published(self):
        return any(not r["draft"] for r in self.releases)


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.gh = FakeGitHub()

    def release(self, tag=TAG):
        return release.release(self.gh, "owner/repo", tag, SHA)

    def refused(self, why, tag=TAG):
        with self.assertRaisesRegex(release.Refused, why):
            self.release(tag)

    def test_the_tested_file_is_published_with_its_checksum_and_commit(self):
        sha256 = hashlib.sha256(BUILT).hexdigest()
        self.assertEqual(self.release(), sha256)
        self.assertTrue(self.gh.published)
        self.assertIn(sha256, self.gh.notes)
        self.assertIn(SHA, self.gh.notes)
        self.assertNotIn("{", self.gh.notes)
        self.assertEqual(self.gh.commands[0][:3], ("run", "download", "7"))
        self.assertIn("--draft", self.gh.commands[1])

    def test_a_wrong_version_or_tag_is_refused(self):
        self.refused("the tag says 9.9.9", "aifrs-v9.9.9")
        self.refused("not a tag of the form", f"v{VERSION}")
        self.assertEqual(self.gh.commands, [])

    def test_a_commit_that_is_not_on_develop_is_refused(self):
        for status in ("behind", "diverged"):
            self.gh.on_develop = status
            self.refused("not on develop")
        self.assertEqual(self.gh.commands, [])

    def test_only_a_successful_run_of_this_commit_counts(self):
        good = self.gh.runs[0]
        self.gh.runs = []
        self.refused("no 'AIFRS Windows' push run")
        for later in ({"conclusion": "failure"}, {"status": "in_progress", "conclusion": None},
                      {"head_sha": "b" * 40}):
            self.gh.runs = [good, {**good, "id": 8, **later}]
            self.refused("the 'AIFRS Windows' run")
        self.assertEqual(self.gh.commands, [])

    def test_every_other_check_must_have_succeeded(self):
        passed = self.gh.checks[0]
        for conclusion in ("failure", "skipped", "neutral", None):
            self.gh.checks = [passed] * 100 + [{**passed, "name": "gate", "conclusion": conclusion}]
            self.refused("gate:")
        self.assertEqual(self.gh.commands, [])
        self.gh.checks = [passed, {"name": release.JOB, "status": "completed", "conclusion": "failure"}]
        self.release()
        self.assertTrue(self.gh.published)

    def test_a_file_that_comes_back_different_stays_a_draft(self):
        self.gh.served = b"something else"
        self.refused("stays a draft")
        self.assertFalse(self.gh.published)

    def test_a_draft_is_used_again_and_a_published_release_never_changed(self):
        self.gh.releases = [{"tag_name": TAG, "draft": True, "assets": [{"name": "setup.exe"}]}]
        self.release()
        self.assertNotIn("create", [c[1] for c in self.gh.commands])
        self.assertTrue(self.gh.published)
        self.gh.commands.clear()
        self.refused("already published")
        self.assertEqual(self.gh.commands, [])

    def test_a_draft_holding_anything_else_is_not_published(self):
        self.gh.releases = [{"tag_name": TAG, "draft": True, "assets": [{"name": "other.exe"}]}]
        self.refused("not only setup.exe")
        self.assertFalse(self.gh.published)
        self.gh.releases = [{"tag_name": TAG, "draft": True, "assets": []}] * 2
        self.refused("more than one draft")


class FileTests(unittest.TestCase):
    def test_the_three_versions_agree(self):
        self.assertEqual(len(set(release.app_versions().values())), 1)
        folder = Path(tempfile.mkdtemp())
        for place in ("app/Directory.Build.props", "installer/aifrs.iss", "backend/Cargo.toml"):
            (folder / place).parent.mkdir(parents=True, exist_ok=True)
            (folder / place).write_text("nothing", encoding="utf-8")
        with self.assertRaisesRegex(release.Refused, "gives no version"):
            release.app_versions(folder)

    def test_the_notes_carry_the_disclaimer_and_the_warnings(self):
        notes = (release.ROOT / "RELEASE_NOTES.md").read_text(encoding="utf-8")
        disclaimer = (release.ROOT / "legal" / "DISCLAIMER.txt").read_text(encoding="utf-8").strip()
        for needed in (disclaimer, "{sha256}", "{commit}", "Get-FileHash", "More info", "Run anyway"):
            self.assertIn(needed, notes)

    def test_the_workflow_runs_on_the_tag_only_and_builds_nothing(self):
        path = release.ROOT.parent / ".github" / "workflows" / "aifrs-release.yml"
        workflow = path.read_text(encoding="utf-8")
        self.assertIn('tags: ["aifrs-v*"]', workflow)
        self.assertNotIn("branches", workflow)
        self.assertNotIn("pull_request", workflow)
        self.assertIn(f"name: {release.JOB}\n", workflow)
        self.assertEqual(workflow.count("contents: write"), 1)
        for command in (line for line in workflow.splitlines() if "run:" in line):
            self.assertNotIn("${{", command)
        self.assertNotRegex(workflow, "cargo|dotnet|ISCC|build_windows")
