"""Exercise a running Chrome profile and a stale Linux process marker under Xvfb."""
import os
import sqlite3
import subprocess
import sys
import time

import desktop as gui


SOURCE = gui.CHROME / "Default"
LOCK = gui.CHROME / "SingletonLock"
PROFILE = "Chrome-Default"
AUTO = "Check when this profile opens"


def record(db, number):
    db.execute("INSERT INTO urls VALUES(?,?,?)",
               (f"https://visits.example/{number}", f"Page {number}", 13340569000000000+number))


def visit(number):
    with sqlite3.connect(SOURCE / "History") as db:
        record(db, number)
    return gui.checksums()


def count():
    return gui.query(PROFILE, "SELECT COUNT(*) FROM pages WHERE list='History'")[0][0]


def pending():
    gui.element("Waiting for history", "label")
    gui.element("Use saved data", "push button")


def launch(profile="Default"):
    gui.app = subprocess.Popen([sys.argv[1], "--profile", profile, "bomby://settings/profiles"])
    gui.page("Settings")


def close(before):
    gui.key("ctrl+shift+w")
    assert gui.app.wait(timeout=12) == 0
    assert gui.checksums() == before


def run():
    if (gui.CHROME.exists() or gui.PROFILES.exists()
            or gui.CHROME != gui.HOME / "config/google-chrome"
            or gui.PROFILES != gui.HOME / "data/bomby/profiles"
            or os.environ.get("GSETTINGS_BACKEND") != "memory"):
        raise RuntimeError("Run under tests/desktop.sh with an empty temporary home")
    SOURCE.mkdir(parents=True)
    (SOURCE / "Preferences").write_text('{"profile":{"name":"Moving"}}')
    with sqlite3.connect(SOURCE / "History") as db:
        db.execute("CREATE TABLE urls(url TEXT,title TEXT,last_visit_time INTEGER)")
    visit(1)
    LOCK.symlink_to("fixture-browser-123")
    launch()
    gui.click("Import all profiles")
    pending()
    gui.click("Cancel")
    gui.element("Import cancelled", "label")
    assert not (gui.PROFILES / PROFILE).exists()
    assert LOCK.is_symlink()

    gui.navigate("bomby://settings/import")
    gui.click("History", "check box")
    gui.click("Import all profiles")
    gui.element("1 profile imported", "label")
    assert count() == 0 and LOCK.is_symlink()
    gui.click("History", "check box")
    gui.click("Import all profiles")
    pending()
    # Chrome's process marker can disappear before its final SQLite commit.
    # A reader here could successfully open the previous snapshot and lose
    # the last visit without receiving any SQLite error.
    with sqlite3.connect(SOURCE / "History") as db:
        record(db, 2)
        assert (SOURCE / "History-journal").stat().st_size > 0
        LOCK.unlink()
        time.sleep(1.4)
        assert count() == 0, "Import raced the last Chrome commit"
    before = gui.checksums()
    gui.wait(lambda: count() == 2, "resume without clicking Import again")
    close(before)
    print("PASS cancelled cleanly, skipped waiting without history and resumed on close.")

    LOCK.symlink_to("fixture-browser-456")
    launch(PROFILE)
    gui.click("Refresh now")
    pending()
    gui.click("Use saved data")
    gui.element("No new saved visits. Close the other browser and refresh again.", "label")
    gui.click(AUTO, "label")
    enabled = "SELECT value FROM prefs WHERE key='chrome_history_startup'"
    gui.wait(lambda: gui.query(PROFILE, enabled) == [("1",)], "opted in")
    close(before)

    before = visit(3)
    launch(PROFILE)
    pending()
    gui.click(AUTO, "label")
    gui.wait(lambda: gui.query(PROFILE, enabled) == [("0",)], "opted out")
    gui.element("History refresh cancelled.", "label")
    assert count() == 2
    gui.click("Refresh now")
    pending()
    with sqlite3.connect(SOURCE / "History") as db:
        record(db, 4)
        LOCK.unlink()
        time.sleep(1.4)
        assert count() == 2, "Refresh raced the last Chrome commit"
    before = gui.checksums()
    gui.wait(lambda: count() == 4, "manual refresh resumed after close")
    close(before)
    print("PASS saved-data override, startup opt-out during a wait and manual refresh.")

    LOCK.symlink_to("stale-marker")
    before = visit(5)
    launch(PROFILE)
    start = time.monotonic()
    gui.click("Refresh now")
    pending()
    gui.wait(lambda: count() == 5, "one-minute timeout", seconds=90)
    elapsed = time.monotonic() - start
    assert elapsed >= 60 and LOCK.is_symlink()
    close(before)
    print(f"PASS stale marker left untouched. Used saved visits after {elapsed:.1f} s.")


if __name__ == "__main__":
    try:
        run()
    finally:
        if hasattr(gui, "app") and gui.app.poll() is None:
            gui.app.terminate()
            gui.app.wait(timeout=12)
