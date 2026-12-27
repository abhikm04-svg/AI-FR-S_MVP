"""Publishes the tested setup.exe as a GitHub Release. The release workflow runs it for a tag
`aifrs-vX.Y.Z`; it builds nothing.

The tag must name the app's version and a commit on develop whose "AIFRS Windows" push run, and every
other check, succeeded. The installer that run tested goes into a draft, is downloaded back and compared,
and only then published. Any doubt stops it, leaving at most a draft.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = "aifrs-windows.yml"
ARTIFACT = "aifrs-setup"
ASSET = "setup.exe"
# The release job's own name: its checks, this one's or an earlier try's, are not waited for.
JOB = "publish AIFRS release"


class Refused(Exception):
    pass


class Gh:
    """The `gh` command line, signed in by the workflow's token."""

    def api(self, path: str):
        return json.loads(self.run("api", path))

    def run(self, *args: str) -> str:
        done = subprocess.run(["gh", *args], capture_output=True, text=True, encoding="utf-8")
        if done.returncode != 0:
            raise Refused(f"`gh {' '.join(args)}` failed: {done.stderr.strip()}")
        return done.stdout


def app_versions(root: Path = ROOT) -> dict[str, str]:
    """The version each of the three places gives."""
    places = {
        "app/Directory.Build.props": r"<Version>([^<]+)</Version>",
        "installer/aifrs.iss": r'#define AppVersion "([^"]+)"',
        "backend/Cargo.toml": r'(?m)^version = "([^"]+)"',
    }
    found = {}
    for place, pattern in places.items():
        match = re.search(pattern, (root / place).read_text(encoding="utf-8"))
        if not match:
            raise Refused(f"{place} gives no version")
        found[place] = match[1]
    return found


def version_of(tag: str, versions: dict[str, str]) -> str:
    match = re.fullmatch(r"aifrs-v(\d+\.\d+\.\d+)", tag)
    if not match:
        raise Refused(f"'{tag}' is not a tag of the form aifrs-v1.2.3")
    wrong = [f"{place} says {version}" for place, version in versions.items() if version != match[1]]
    if wrong:
        raise Refused(f"the tag says {match[1]}, but " + "; ".join(wrong))
    return match[1]


def check_runs(gh, repo: str, sha: str) -> list[dict]:
    found: list[dict] = []
    page = 1
    while True:
        batch = gh.api(f"repos/{repo}/commits/{sha}/check-runs?per_page=100&page={page}")["check_runs"]
        found += batch
        if len(batch) < 100:
            return found
        page += 1


def tested_run(gh, repo: str, sha: str) -> int:
    """The run whose installer may be published."""
    if gh.api(f"repos/{repo}/compare/{sha}...develop")["status"] not in ("ahead", "identical"):
        raise Refused(f"{sha} is not on develop")
    runs = gh.api(f"repos/{repo}/actions/workflows/{WORKFLOW}/runs"
                  f"?head_sha={sha}&event=push&branch=develop&per_page=100")["workflow_runs"]
    if not runs:
        raise Refused(f"no 'AIFRS Windows' push run on develop for {sha}")
    newest = max(runs, key=lambda r: r["id"])
    if newest["head_sha"] != sha or newest["conclusion"] != "success":
        raise Refused(f"the 'AIFRS Windows' run for {sha} is {newest['status']}, {newest['conclusion']}")
    bad = [f"{c['name']}: {c['status']}, {c['conclusion']}" for c in check_runs(gh, repo, sha)
           if c["name"] != JOB and c["conclusion"] != "success"]
    if bad:
        raise Refused("checks on this commit have not all succeeded: " + "; ".join(bad))
    return newest["id"]


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def releases_for(gh, repo: str, tag: str) -> list[dict]:
    """Drafts included: the by-tag endpoint leaves them out."""
    return [r for r in gh.api(f"repos/{repo}/releases?per_page=100") if r["tag_name"] == tag]


def publish(gh, repo: str, tag: str, sha: str, version: str, run: int, template: str, folder: Path) -> str:
    existing = releases_for(gh, repo, tag)
    if any(not r["draft"] for r in existing):
        raise Refused(f"{tag} is already published; a published release is never changed")
    if len(existing) > 1:
        raise Refused(f"there is more than one draft for {tag}; delete them and run again")

    built = folder / "built"
    gh.run("run", "download", str(run), "--name", ARTIFACT, "--dir", str(built))
    setup = built / ASSET
    if not setup.is_file():
        raise Refused(f"run {run} has no {ASSET}")
    sha256 = digest(setup)
    notes = folder / "notes.md"
    notes.write_text(template.replace("{sha256}", sha256).replace("{commit}", sha), encoding="utf-8")
    described = ["--title", f"AIFRS {version} for Windows", "--notes-file", str(notes)]
    if existing:
        gh.run("release", "edit", tag, *described)
    else:
        gh.run("release", "create", tag, "--draft", "--verify-tag", *described)
    gh.run("release", "upload", tag, str(setup), "--clobber")

    back = folder / "back"
    gh.run("release", "download", tag, "--pattern", ASSET, "--dir", str(back))
    if not (back / ASSET).is_file() or digest(back / ASSET) != sha256:
        raise Refused("the file downloaded from the draft is not the tested one; the release stays a draft")
    assets = sorted(a["name"] for r in releases_for(gh, repo, tag) for a in r["assets"])
    if assets != [ASSET]:
        raise Refused(f"the draft holds {assets}, not only {ASSET}; it stays a draft")
    gh.run("release", "edit", tag, "--draft=false")
    return sha256


def release(gh, repo: str, tag: str, sha: str, root: Path = ROOT) -> str:
    version = version_of(tag, app_versions(root))
    template = (root / "RELEASE_NOTES.md").read_text(encoding="utf-8")
    run = tested_run(gh, repo, sha)
    folder = Path(tempfile.mkdtemp())
    try:
        return publish(gh, repo, tag, sha, version, run, template, folder)
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def main() -> int:
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True)
    try:
        sha256 = release(Gh(), os.environ["GITHUB_REPOSITORY"], os.environ["TAG"], head.stdout.strip())
    except Refused as refusal:
        print(f"Not published: {refusal}", file=sys.stderr)
        return 1
    print(f"Published {os.environ['TAG']}, setup.exe SHA-256 {sha256}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
