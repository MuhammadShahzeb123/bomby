"""Time a real import under Xvfb with tests/desktop.sh /usr/bin/bomby --large-import."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

import desktop as gui


PROFILES = [
    ("Default", "Research", 200_000, "Chrome-Default"),
    ("Profile 2", "Personal", 50_000, "Chrome-Profile-2"),
]


def seed():
    if (gui.CHROME.exists() or gui.PROFILES.exists()
            or gui.CHROME != gui.HOME / "config/google-chrome"
            or gui.PROFILES != gui.HOME / "data/bomby/profiles"
            or os.environ.get("GSETTINGS_BACKEND") != "memory"):
        raise RuntimeError("Run under tests/desktop.sh with an empty temporary home")
    for folder, name, amount, _ in PROFILES:
        work = gui.CHROME / folder
        work.mkdir(parents=True)
        (work / "Preferences").write_text(json.dumps({"profile": {"name": name}}))
        with sqlite3.connect(work / "History") as db:
            db.execute("CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, "
                       "last_visit_time INTEGER)")
            db.executemany("INSERT INTO urls(url,title,last_visit_time) VALUES(?,?,?)",
                           ((f"https://{name.lower()}.example/archive/{i}", f"Page {i}",
                             13340568000000000 + i) for i in range(amount)))
            db.execute("CREATE INDEX urls_url_index ON urls(url)")
            db.execute("CREATE INDEX urls_last_visit_time_index ON urls(last_visit_time)")


def memory(field):
    status = Path(f"/proc/{gui.app.pid}/status").read_text()
    line = next(row for row in status.splitlines() if row.startswith(field + ":"))
    return int(line.split()[1]) / 1024


def run():
    gui.page("Settings")
    button = gui.element("Import all profiles", "push button")
    rect = button.get_extents(gui.Atspi.CoordType.SCREEN)
    before = memory("VmRSS")
    start = time.monotonic()
    gui.x("mousemove", rect.x + rect.width // 2, rect.y + rect.height // 2, "click", 1)
    key_time = time.monotonic()
    gui.key("ctrl+t")
    gui.page("New tab")
    tab_ms = (time.monotonic() - key_time) * 1000
    gui.key("ctrl+w")
    gui.page("Settings")
    gui.element("2 of 2 profiles imported", "label", seconds=120)
    elapsed = time.monotonic() - start
    peak = memory("VmHWM")
    for _, _, amount, dest in PROFILES:
        assert gui.query(dest, "SELECT COUNT(*) FROM pages WHERE list='History'") == [(amount,)]
    assert not gui.query("Default", "SELECT * FROM pages")
    print(f"Imported 250,000 visits in {elapsed:.2f} s including a tab round trip and UI polling.")
    print(f"Ctrl+T to new tab window title including keyboard driver and polling took {tab_ms:.1f} ms.")
    print(f"Main process RSS before import {before:.1f} MiB. Peak since launch {peak:.1f} MiB.")
    gui.key("ctrl+shift+w")
    assert gui.app.wait(timeout=15) == 0


if __name__ == "__main__":
    seed()
    original = gui.checksums()
    gui.app = subprocess.Popen([sys.argv[1], "bomby://settings/profiles"])
    try:
        run()
        assert original == gui.checksums()
        print("PASS separate profiles, expected history counts and unchanged source files.")
    finally:
        if gui.app.poll() is None:
            gui.app.terminate()
            gui.app.wait(timeout=15)
