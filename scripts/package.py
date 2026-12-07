"""Builds a release of Tasuki and packs it into a zip for download.

Usage:  python scripts/package.py

Writes dist/tasuki-<version>-windows-x64.zip containing:

- tasuki.exe, built with `cargo build --release --locked` into
  target/package, with the build machine's folders taken out of it (see
  release_build);
- README.md and LICENSE;
- THIRD-PARTY-LICENSES.txt: the Tabler Icons licence and the licence of
  every crate compiled into tasuki.exe, read from the crates' own sources in
  Cargo's registry.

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


def release_build() -> Path:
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
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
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


def main() -> None:
    print("==> cargo build --release")
    exe = release_build()
    metadata = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked",
                              "--filter-platform", TARGET))
    version = next(package["version"] for package in metadata["packages"]
                   if package["name"] == "tasuki" and package["source"] is None)
    packages = bundled_packages(metadata)
    notices = third_party_notices(packages)

    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    name = f"tasuki-{version}-windows-x64"
    archive = dist / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zip:
        zip.write(exe, f"{name}/tasuki.exe")
        zip.write(ROOT / "README.md", f"{name}/README.md")
        zip.write(ROOT / "LICENSE", f"{name}/LICENSE")
        zip.writestr(f"{name}/THIRD-PARTY-LICENSES.txt", notices)
    print(f"==> {archive.relative_to(ROOT)} ({len(packages)} crates, "
          f"{archive.stat().st_size // 1024} KiB)")


if __name__ == "__main__":
    main()
