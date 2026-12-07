"""Copy Tabler outline icons into assets/icons (AGENTS.md section 3, plan.md 6.13).

Usage (from the repo root):
    python scripts/copy-tabler-icon.py list-check [more-icon-names...]

Each icon is read from ../tabler-icons-3.55.0/icons/outline/<name>.svg, its
metadata comment is removed and `currentColor` is replaced with white (the
SVG renderer draws `currentColor` as black, and the app tints icons by
multiplying their colour). Tabler's licence is copied next to the icons and
the icon is listed in NOTICE.md.
"""

import re
import shutil
import sys
from pathlib import Path

VERSION = "3.55.0"
REPO = Path(__file__).resolve().parent.parent
SOURCE = REPO.parent / f"tabler-icons-{VERSION}"
TARGET = REPO / "assets" / "icons"
NOTICE = REPO / "NOTICE.md"

NOTICE_HEADER = f"""# Third-party notices

## Tabler Icons

Icons in `assets/icons/` are from [Tabler Icons](https://tabler.io/icons)
{VERSION}, Copyright (c) 2020-2026 Paweł Kuna, MIT licence (see
[assets/icons/LICENSE-tabler.txt](assets/icons/LICENSE-tabler.txt)).
Changes: the metadata comment is removed and the stroke colour is set to
white.

Icons used:
"""


def copy_icon(name: str) -> None:
    source = SOURCE / "icons" / "outline" / f"{name}.svg"
    if not source.is_file():
        sys.exit(f"no such Tabler outline icon: {source}")
    text = source.read_text(encoding="utf-8")
    text = re.sub(r"<!--.*?-->\s*", "", text, flags=re.S)
    text = text.replace('"currentColor"', '"#ffffff"')
    (TARGET / f"{name}.svg").write_text(text, encoding="utf-8", newline="\n")


def update_notice() -> None:
    icons = sorted(p.stem for p in TARGET.glob("*.svg"))
    lines = "".join(f"- `{icon}`\n" for icon in icons)
    NOTICE.write_text(NOTICE_HEADER + "\n" + lines, encoding="utf-8", newline="\n")


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    TARGET.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(SOURCE / "LICENSE", TARGET / "LICENSE-tabler.txt")
    for name in sys.argv[1:]:
        copy_icon(name)
    update_notice()


if __name__ == "__main__":
    main()
