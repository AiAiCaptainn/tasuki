"""Builds a release of Tasuki and packs it for download (plan.md 6.14).

Usage:  python scripts/package.py [--release <tag>]

Writes into dist/:

- tasuki-<version>-setup.exe: tasuki.exe, built with
  `cargo build --release --locked` into target/package with the build
  machine's folders taken out of it (see release_build). Named *setup.exe
  it shows the install window; installed, it is the program.
- tasuki-<version>-setup.exe.sig: its Ed25519 signature, if the
  environment has TASUKI_SIGNING_KEY. Installed copies update only to
  signed releases.
- tasuki-<version>-windows-x64.zip: the same program to run without
  installing, with README.md, LICENSE, CHANGELOG.md and
  THIRD-PARTY-LICENSES.txt.
- release-notes.md: the version's section of CHANGELOG.md, for the GitHub
  release.

THIRD-PARTY-LICENSES.txt (the Tabler Icons licence and the licence of every
crate compiled into tasuki.exe, read from the crates' own sources in Cargo's
registry) is also built into the program, which installs it next to itself.

TASUKI_REPOSITORY (owner/name, set by the release workflow) is built in as
where updates come from; without it the program does not update itself.

--release <tag> is for the release workflow: the tag must be v<version>,
and the release notes and the signature must be there.

It stops if a crate has a licence that does not fit an MIT program (AGENTS.md
section 8). Some crates (egui, AccessKit and others) publish no licence file;
those that allow Apache-2.0 are listed as used under it, and the standard
text in scripts/licences/Apache-2.0.txt is included for them. Any other crate
without a licence file stops the script.
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
APACHE = ROOT / "scripts/licences/Apache-2.0.txt"
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.IGNORECASE)
# Licences that may be shipped in an MIT program (AGENTS.md section 8). An
# expression passes when one of its OR choices uses only these.
ALLOWED = {
    "MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause",
    "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unicode-DFS-2016", "BSL-1.0",
    "CC0-1.0", "Unlicense", "0BSD",
}


def release_build(notices: Path) -> Path:
    """Builds tasuki.exe for release and returns its path.

    Rust records source paths for panic messages, and the linker records
    where the debug symbols were written. Left alone, these put the build
    machine's folders (the user name in the Cargo home, the checkout's
    location) into the program, so they are rewritten to neutral names and
    the result is checked.
    """
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    flags = [
        f"--remap-path-prefix={cargo_home}=cargo",
        f"--remap-path-prefix={ROOT}=tasuki",
        "-Clink-arg=/PDBALTPATH:%_PDB%",  # only the .pdb's file name
    ]
    target_dir = ROOT / "target/package"
    # The encoded form keeps paths with spaces in one piece.
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags),
               TASUKI_NOTICES=str(notices))
    subprocess.run(["cargo", "build", "--release", "--locked", "-p", "tasuki",
                    "--target-dir", str(target_dir)], cwd=ROOT, check=True, env=env)

    exe = target_dir / "release/tasuki.exe"
    content = exe.read_bytes().lower()
    for folder in {str(Path.home()), str(cargo_home), str(ROOT)}:
        for encoding in ("utf-8", "utf-16-le"):
            if folder.lower().encode(encoding) in content:
                sys.exit(f"Cannot package: tasuki.exe still contains a build folder path "
                         f"({encoding})")
    return exe


def run(*args: str) -> str:
    result = subprocess.run(args, cwd=ROOT, check=True, capture_output=True, text=True)
    return result.stdout


def licence_allowed(expression: str) -> bool:
    expression = expression.replace("/", " OR ")
    for choice in re.split(r"\s+OR\s+", expression.strip("() ")):
        parts = re.split(r"\s+AND\s+", choice.strip("() "))
        if all(part.strip("() ") in ALLOWED for part in parts):
            return True
    return False


def bundled_packages(metadata: dict) -> list[dict]:
    """The registry crates linked into tasuki.exe: normal dependencies of the
    tasuki package, followed transitively (build and dev dependencies are
    not shipped)."""
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    start = next(id for id, package in packages.items()
                 if package["name"] == "tasuki" and package["source"] is None)
    seen, stack = set(), [start]
    while stack:
        for dep in nodes[stack.pop()]["deps"]:
            normal = any(kind["kind"] is None for kind in dep["dep_kinds"])
            if normal and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                stack.append(dep["pkg"])
    bundled = [packages[id] for id in seen if packages[id]["source"] is not None]
    return sorted(bundled, key=lambda package: (package["name"], package["version"]))


def licence_texts(package: dict) -> list[str]:
    folder = Path(package["manifest_path"]).parent
    files = sorted(path for path in folder.iterdir()
                   if path.is_file() and LICENCE_FILE.match(path.name))
    if package.get("license_file"):
        extra = folder / package["license_file"]
        if extra.is_file() and extra not in files:
            files.append(extra)
    return [path.read_text(encoding="utf-8", errors="replace").strip() for path in files]


def third_party_notices(packages: list[dict]) -> str:
    problems = []
    # Identical licence texts are printed once, with every crate that uses
    # them listed above.
    texts: dict[str, tuple[str, list[str]]] = {}
    summary = []
    for package in packages:
        name = f"{package['name']} {package['version']}"
        expression = package.get("license") or ""
        if not licence_allowed(expression):
            problems.append(f"{name}: licence {expression or 'not stated'!r} needs checking")
        found = licence_texts(package)
        line = f"{name}  ({expression})"
        if not found:
            if "Apache-2.0" in expression.replace("/", " OR ").split():
                found = [APACHE.read_text(encoding="utf-8").strip()]
                line += ", used under Apache-2.0: the crate has no licence file"
            else:
                problems.append(f"{name}: no licence file in its sources")
        summary.append(line)
        for text in found:
            key = hashlib.sha256(" ".join(text.split()).encode()).hexdigest()
            texts.setdefault(key, (text, []))[1].append(name)
    if problems:
        sys.exit("Cannot package:\n  " + "\n  ".join(problems))

    tabler = (ROOT / "assets/icons/LICENSE-tabler.txt").read_text(encoding="utf-8").strip()
    rule = "=" * 78
    parts = [
        "Third-party licences for Tasuki",
        "",
        "Tasuki is MIT-licensed (see LICENSE). It includes the work below.",
        "",
        rule,
        "Tabler Icons 3.55.0 (https://tabler.io/icons), icons in the program",
        rule,
        "",
        tabler,
        "",
        rule,
        "Rust crates compiled into tasuki.exe",
        rule,
        "",
        *summary,
    ]
    for text, users in texts.values():
        parts += ["", rule, "Used by: " + ", ".join(users), rule, "", text]
    return "\n".join(parts) + "\n"


def release_notes(changelog: str, version: str) -> str | None:
    """The text under `## <version> (...)` or `## Unreleased (<version>)` in
    CHANGELOG.md, as tasuki-core's updates::release_notes finds it."""
    lines = changelog.splitlines()
    for index, line in enumerate(lines):
        if not line.startswith("## "):
            continue
        heading = line[3:].strip()
        first = heading.split()[0] if heading.split() else ""
        named = re.search(r"\(([^)]*)\)", heading) if first.lower() == "unreleased" else None
        if first.lstrip("vV") == version or (named and named.group(1).strip() == version):
            body = []
            for following in lines[index + 1:]:
                if following.startswith("## "):
                    break
                body.append(following)
            return "\n".join(body).strip() or None
    return None


def sign(setup: Path) -> Path | None:
    """Signs the setup program with TASUKI_SIGNING_KEY, if it is set."""
    if not os.environ.get("TASUKI_SIGNING_KEY"):
        return None
    subprocess.run(["cargo", "run", "--locked", "--quiet", "-p", "tasuki", "--example",
                    "sign_release", "--", str(setup)], cwd=ROOT, check=True)
    return setup.with_name(setup.name + ".sig")


def main() -> None:
    tag = None
    if len(sys.argv) == 3 and sys.argv[1] == "--release":
        tag = sys.argv[2]
    elif len(sys.argv) != 1:
        sys.exit(__doc__)

    metadata = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked",
                              "--filter-platform", TARGET))
    version = next(package["version"] for package in metadata["packages"]
                   if package["name"] == "tasuki" and package["source"] is None)
    if tag is not None and tag != f"v{version}":
        sys.exit(f"Cannot release: the tag {tag} does not match the version {version}")
    changelog = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    notes = release_notes(changelog, version)
    if notes is None and tag is not None:
        sys.exit(f"Cannot release: CHANGELOG.md has no section for {version}")
    if not os.environ.get("TASUKI_REPOSITORY"):
        print("note: TASUKI_REPOSITORY is not set, so this build will not update itself")

    packages = bundled_packages(metadata)
    notices = third_party_notices(packages)
    notices_file = ROOT / "target/package/THIRD-PARTY-LICENSES.txt"
    notices_file.parent.mkdir(parents=True, exist_ok=True)
    notices_file.write_text(notices, encoding="utf-8")

    print("==> cargo build --release")
    exe = release_build(notices_file)

    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    setup = dist / f"tasuki-{version}-setup.exe"
    setup.write_bytes(exe.read_bytes())
    signature = sign(setup)
    if signature is None:
        if tag is not None:
            sys.exit("Cannot release: TASUKI_SIGNING_KEY is not set, so installed copies "
                     "would refuse the update")
        print("note: TASUKI_SIGNING_KEY is not set, so the setup program is not signed")

    name = f"tasuki-{version}-windows-x64"
    archive = dist / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zip:
        zip.write(exe, f"{name}/tasuki.exe")
        zip.write(ROOT / "README.md", f"{name}/README.md")
        zip.write(ROOT / "LICENSE", f"{name}/LICENSE")
        zip.write(ROOT / "CHANGELOG.md", f"{name}/CHANGELOG.md")
        zip.writestr(f"{name}/THIRD-PARTY-LICENSES.txt", notices)
    (dist / "release-notes.md").write_text(
        (notes or "No release notes.") + "\n", encoding="utf-8")
    for path in [setup, signature, archive]:
        if path is not None:
            print(f"==> {path.relative_to(ROOT)} ({path.stat().st_size // 1024} KiB)")
    print(f"==> {len(packages)} crates, notes {'found' if notes else 'missing'}")


if __name__ == "__main__":
    main()
