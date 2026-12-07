"""Make a demo vault and settings for trying Tasuki and for screenshots.

Usage (from the repo root):
    python scripts/demo-vault.py
    cargo run -- --data-dir tmp/demo/data

Writes tmp/demo/vault (daily, weekly, monthly and yearly notes dated around
today, in Obsidian's default formats) and tmp/demo/data/config.toml (made-up
sessions placed around the current time so one is always in progress, and
two chores: one due, one overdue). Everything in it is invented; running it
again replaces it.
"""

import shutil
from datetime import date, datetime, timedelta
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DEMO = REPO / "tmp" / "demo"
VAULT = DEMO / "vault"
DATA = DEMO / "data"

SESSION_NAMES = ["Planning", "Deep work", "Lunch", "Meetings", "Admin", "Wind down"]
SESSION_MINUTES = 80


def week_name(day: date) -> str:
    """Moment's `gggg-[W]ww` in its English locale: weeks start on Sunday and
    week 1 is the week with 1 January in it."""
    sunday = day - timedelta(days=(day.weekday() + 1) % 7)
    week_year = (sunday + timedelta(days=6)).year
    jan1 = date(week_year, 1, 1)
    first_sunday = jan1 - timedelta(days=(jan1.weekday() + 1) % 7)
    week = (sunday - first_sunday).days // 7 + 1
    return f"{week_year}-W{week:02d}"


def sessions(now: datetime) -> list[tuple[str, str, str]]:
    """Six sessions with the current one third if the day allows; sessions
    may not cross midnight."""
    minute_of_day = now.hour * 60 + now.minute
    current_start = (minute_of_day - 35) // 5 * 5
    for index in [2, 1, 3, 0, 4, 5]:
        first = current_start - index * SESSION_MINUTES
        last_end = first + len(SESSION_NAMES) * SESSION_MINUTES
        if first >= 0 and last_end <= 23 * 60 + 59:
            break
    else:
        first = max(0, min(current_start, 23 * 60 + 59 - 6 * SESSION_MINUTES))
    result = []
    for number, name in enumerate(SESSION_NAMES):
        start = first + number * SESSION_MINUTES
        end = start + SESSION_MINUTES
        result.append((name, f"{start // 60:02d}:{start % 60:02d}", f"{end // 60:02d}:{end % 60:02d}"))
    return result


def note(folder: str, name: str, text: str) -> None:
    path = VAULT / folder / f"{name}.md"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text.strip() + "\n", encoding="utf-8")


def main() -> None:
    now = datetime.now()
    today = now.date()
    if DEMO.exists():
        shutil.rmtree(DEMO)

    note("Daily", today.isoformat(), """
# Today

- [ ] Write the project proposal
    - [x] Outline
    - [ ] Introduction
        - [ ] Find two sources
        - [ ] First draft
    - [ ] Budget table
- [x] Morning run
- [ ] Reply to Sam about the venue
- [ ] Book a dentist appointment
- [x] Water the tomatoes
- [-] Car service (moved to next week)
""")
    # Chore history: ticked tasks in earlier daily notes.
    for days_ago, task in [
        (2, "Change the bed sheets"),
        (4, "Back up photos"),
        (13, "Descale the kettle"),
    ]:
        day = today - timedelta(days=days_ago)
        note("Daily", day.isoformat(), f"- [x] {task}\n- [x] Morning run")

    note("Weekly", week_name(today), """
# This week

- [ ] Plan next week's meals
- [x] Renew library books
- [ ] Fix the squeaky door
- [ ] Call the bank about the new card
""")
    note("Monthly", today.strftime("%Y-%m"), """
# This month

- [x] Pay rent
- [ ] Review the budget
- [ ] Take old clothes to the charity shop
""")
    note("Yearly", today.strftime("%Y"), """
# This year

- [ ] Run a half marathon
    - [x] Run 10 km
    - [ ] Run 15 km
- [ ] Learn to bake sourdough
- [x] Visit the coast
""")

    session_toml = "\n".join(
        f'[[sessions]]\nname = "{name}"\nstart = "{start}"\nend = "{end}"\n'
        for name, start, end in sessions(now)
    )
    root = VAULT.as_posix()
    config = f"""# Demo settings made by scripts/demo-vault.py.

{session_toml}
[day_periods.rest]
enabled = false
start = "22:00"
end = "08:00"
label = "Resting"

[day_periods.sleep]
enabled = false
start = "23:45"
end = "06:00"
label = "Sleep time"

[day_periods.very_late]
enabled = false
start = "01:00"
end = "06:00"

[notes]
root = '{root}'

[notes.day]
folder = "Daily"
format = "YYYY-MM-DD"

[notes.week]
folder = "Weekly"
format = "gggg-[W]ww"

[notes.month]
folder = "Monthly"
format = "YYYY-MM"

[notes.year]
folder = "Yearly"
format = "YYYY"

[chores]
lookback_days = 60

[[chores.list]]
name = "Back up photos"
keywords = ["back up photos"]
show_after_days = 3
overdue_after_days = 7

[[chores.list]]
name = "Descale kettle"
keywords = ["descale"]
show_after_days = 7
overdue_after_days = 10

[[chores.list]]
name = "Bed sheets"
keywords = ["bed sheets"]
show_after_days = 7
overdue_after_days = 14
"""
    DATA.mkdir(parents=True, exist_ok=True)
    (DATA / "config.toml").write_text(config, encoding="utf-8")
    print(f"Demo vault: {VAULT}")
    print(f"Demo settings: {DATA / 'config.toml'}")
    print("Run: cargo run -- --data-dir tmp/demo/data")


if __name__ == "__main__":
    main()
