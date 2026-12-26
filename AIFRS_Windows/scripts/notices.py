"""Writes THIRD-PARTY-NOTICES.txt for what the installer ships, and fails on a
licence that an Apache-2.0 project cannot redistribute.

    python scripts/notices.py --app dist/app --out dist/app/THIRD-PARTY-NOTICES.txt

Rust crates come from `cargo metadata` (only what is linked into the Windows
backend); .NET packages from the published app's AIFRS.deps.json.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = "x86_64-pc-windows-msvc"

PERMISSIVE = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0",
    "CDLA-Permissive-2.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "Unicode-3.0",
    "Unlicense", "Zlib",
}
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|third-party-notices)", re.IGNORECASE)


def allowed(expression: str) -> bool:
    """Whether some choice the SPDX expression offers is made only of permissive licences."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))
    position = 0

    def either() -> bool:
        nonlocal position
        result = both()
        while position < len(tokens) and tokens[position] == "OR":
            position += 1
            result = both() or result
        return result

    def both() -> bool:
        nonlocal position
        result = one()
        while position < len(tokens) and tokens[position] == "AND":
            position += 1
            result = one() and result
        return result

    def one() -> bool:
        nonlocal position
        token = tokens[position]
        position += 1
        if token == "(":
            result = either()
            position += 1
            return result
        if position < len(tokens) and tokens[position] == "WITH":
            position += 2  # an exception only adds permissions
        return token in PERMISSIVE

    return bool(tokens) and either()


def licence_texts(folder: Path) -> list[str]:
    found = sorted(p for p in folder.iterdir() if p.is_file() and LICENCE_FILE.match(p.name))
    return [f"--- {p.name} ---\n{p.read_text(encoding='utf-8', errors='replace').strip()}" for p in found]


def rust_packages() -> list[tuple[str, str, Path]]:
    raw = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", WINDOWS],
        cwd=ROOT / "backend", check=True, capture_output=True, text=True,
    ).stdout
    data = json.loads(raw)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    seen: set[str] = set()
    queue = [data["resolve"]["root"]]
    while queue:
        current = queue.pop()
        for dep in nodes[current]["deps"]:
            # Build and development dependencies are not part of what ships.
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                queue.append(dep["pkg"])
    result = []
    for identifier in seen:
        package = packages[identifier]
        result.append((f"{package['name']} {package['version']}", package.get("license") or "",
                       Path(package["manifest_path"]).parent))
    return sorted(result)


def nuget_licence(folder: Path) -> tuple[str, str]:
    """(SPDX expression, licence URL) from the package's manifest; either may be empty."""
    nuspec = next(folder.glob("*.nuspec"))
    expression = url = ""
    for element in ElementTree.parse(nuspec).getroot().iter():
        if element.tag.endswith("license") and element.get("type") == "expression":
            expression = (element.text or "").strip()
        elif element.tag.endswith("licenseUrl"):
            url = (element.text or "").strip()
    return expression, url


def nuget_packages(app: Path) -> list[tuple[str, tuple[str, str], Path]]:
    cache = Path(os.environ.get("NUGET_PACKAGES", Path.home() / ".nuget" / "packages"))
    libraries = json.loads((app / "AIFRS.deps.json").read_text(encoding="utf-8-sig"))["libraries"]
    result = []
    for key, entry in libraries.items():
        if entry["type"] not in ("package", "runtimepack"):
            continue
        name, version = key.split("/")
        name = name.removeprefix("runtimepack.")
        folder = cache / name.lower() / version.lower()
        result.append((f"{name} {version}", nuget_licence(folder), folder))
    return sorted(result)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, help="published app folder (omit to list Rust crates only)")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()

    sections = ["AIFRS uses the following third-party software. Each keeps its own licence."]
    refused = []
    for name, licence, folder in rust_packages():
        if not allowed(licence):
            refused.append(f"crate {name}: {licence or 'no licence stated'}")
        sections.append("\n".join([f"=== {name} ({licence}) ===", *licence_texts(folder)]))
    for name, (licence, url), folder in nuget_packages(args.app) if args.app else []:
        texts = licence_texts(folder)
        # Microsoft ships its own redistributable terms, as a file or a link, instead of an SPDX name.
        microsoft = name.lower().startswith("microsoft.") and bool(texts or url)
        if url and not texts and not licence:
            texts = [f"Licence terms: {url}"]
        if not (allowed(licence) or microsoft):
            refused.append(f"package {name}: {licence or 'no licence stated'}")
        sections.append("\n".join([f"=== {name} ({licence or 'see the licence text'}) ===", *texts]))

    if refused:
        print("Licences that cannot be shipped with this project:", *refused, sep="\n  ", file=sys.stderr)
        return 1
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("\n\n".join(sections) + "\n", encoding="utf-8")
    print(f"{args.out}: {len(sections) - 1} components")
    return 0


if __name__ == "__main__":
    sys.exit(main())
