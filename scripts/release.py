"""Prepares a release (plan.md 6.14): version, changelog, commit and tag.

Usage (from the repo root, on an up-to-date main with nothing uncommitted):
    python scripts/release.py 0.2.0

- sets the workspace version in Cargo.toml (and Cargo.lock);
- turns `## Unreleased` (or `## Unreleased (0.2.0)`) in CHANGELOG.md into
  `## 0.2.0 (<today>)`, and starts a new empty `## Unreleased` above it;
- commits that as `chore(release): 0.2.0` and tags it `v0.2.0`.

It pushes nothing. Pushing the tag (`git push <remote> main v0.2.0`) starts
.github/workflows/release.yml, which builds, signs and publishes the release
with that changelog section as its text. A version with a suffix
(0.3.0-beta.1) becomes a pre-release, which the Stable channel ignores.
"""

import datetime
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SEMVER = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z.-]+)?$")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True,
                          text=True).stdout.strip()


def core(version: str) -> tuple[int, int, int]:
    match = SEMVER.match(version)
    if match is None:
        sys.exit(f"{version!r} is not a version like 0.2.0 or 0.3.0-beta.1")
    return int(match[1]), int(match[2]), int(match[3])


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    version = sys.argv[1].lstrip("v")
    new = core(version)

    if git("rev-parse", "--abbrev-ref", "HEAD") != "main":
        sys.exit("Release from main.")
    if git("status", "--porcelain"):
        sys.exit("Commit or put away your changes first.")
    if f"v{version}" in git("tag", "--list").split():
        sys.exit(f"The tag v{version} already exists.")

    cargo = ROOT / "Cargo.toml"
    text = cargo.read_text(encoding="utf-8")
    section = re.search(r"(\[workspace\.package\][^\[]*?\nversion = \")([^\"]+)(\")", text)
    if section is None:
        sys.exit("Could not find the version in Cargo.toml's [workspace.package].")
    current = section[2]
    if new < core(current.split("-")[0]) or version == current:
        sys.exit(f"{version} is not newer than the current version {current}.")

    changelog_path = ROOT / "CHANGELOG.md"
    changelog = changelog_path.read_text(encoding="utf-8")
    heading = re.search(r"^## Unreleased[^\n]*\n", changelog, re.MULTILINE)
    if heading is None:
        sys.exit("CHANGELOG.md has no '## Unreleased' section.")
    following = re.search(r"^## ", changelog[heading.end():], re.MULTILINE)
    body = changelog[heading.end():heading.end() + following.start()] if following \
        else changelog[heading.end():]
    if not body.strip():
        sys.exit("The '## Unreleased' section of CHANGELOG.md is empty: nothing to release.")
    today = datetime.date.today().isoformat()
    changelog = (changelog[:heading.start()] + "## Unreleased\n\n"
                 + f"## {version} ({today})\n" + changelog[heading.end():])

    cargo.write_text(text[:section.start(2)] + version + text[section.end(2):],
                     encoding="utf-8", newline="\n")
    changelog_path.write_text(changelog, encoding="utf-8", newline="\n")
    # Brings the workspace's own entries in Cargo.lock up to date.
    subprocess.run(["cargo", "update", "--workspace", "--quiet"], cwd=ROOT, check=True)

    git("add", "Cargo.toml", "Cargo.lock", "CHANGELOG.md")
    git("commit", "--quiet", "-m", f"chore(release): {version}")
    git("tag", "-a", f"v{version}", "-m", f"Tasuki {version}")
    remote = (git("remote").splitlines() or ["origin"])[0]
    print(f"Committed and tagged v{version}. Nothing has been pushed.")
    print(f"To publish:  git push {remote} main v{version}")


if __name__ == "__main__":
    main()
