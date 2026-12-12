"""Only the untouched background tab should reload after an idle period."""
import collections
import http.server
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import threading
import time

hits = collections.Counter()
labels = {"/pin": "Pinned", "/quiet": "Quiet", "/form": "Form", "/active": "Active"}


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path not in labels:
            self.send_error(404)
            return
        hits[self.path] += 1
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        name = f"{labels[self.path]} {hits[self.path]}"
        self.wfile.write(f"<!doctype html><title>{name}</title>".encode())
        if self.path == "/form":
            self.wfile.write(b"""<textarea style="width:95vw;height:75vh"
                oninput="document.title = 'Draft ' + this.value.length"></textarea>""")


def x(*args):
    return subprocess.run(["xdotool", *map(str, args)], capture_output=True, text=True).stdout.strip()


def focus(title):
    end = time.monotonic() + 50
    while time.monotonic() < end:
        assert app.poll() is None, f"Browser exited with {app.returncode}"
        wins = x("search", "--all", "--onlyvisible", "--pid", app.pid,
                 "--name", f"^{title} — Bomby$").splitlines()
        if wins:
            x("windowfocus", "--sync", wins[0])
            time.sleep(.4)
            return wins[0]
        time.sleep(.12)
    raise AssertionError(f"Missing {title}. Requests so far {hits}")


def select(index, title):
    x("key", f"ctrl+{index}")
    return focus(title)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"
profile = Path(os.environ["XDG_DATA_HOME"]) / "bomby/profiles/Default"
profile.mkdir(parents=True)
with sqlite3.connect(profile / "browser.sqlite") as db:
    db.execute("CREATE TABLE prefs(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
    db.executemany("INSERT INTO prefs VALUES (?,?)", [
        ("unload_after", "5"), ("pinned_tabs", json.dumps([base + "/pin"]))])
app = subprocess.Popen([sys.argv[1], "--timing", base + "/quiet", base + "/form", base + "/active"])
try:
    focus("Quiet 1")
    select(1, "Pinned 1")
    window = select(3, "Form 1")
    x("mousemove", "--window", window, 290, 230, "click", 1)
    x("type", "--delay", "45", "draft")
    focus("Draft 5")
    select(4, "Active 1")
    print("All four tabs loaded. Waiting through the five-minute idle interval.")
    until = time.monotonic() + 345
    while time.monotonic() < until:
        assert app.poll() is None
        time.sleep(1)
    assert hits == {k: 1 for k in labels}, hits
    select(2, "Quiet 2")
    select(1, "Pinned 1")
    select(3, "Draft 5")
    select(4, "Active 1")
    assert hits == {"/pin": 1, "/quiet": 2, "/form": 1, "/active": 1}, hits
    x("key", "ctrl+shift+w")
    assert app.wait(timeout=15) == 0
    print("PASS five-minute automatic unload. The pinned site, draft and active page stayed open.")
finally:
    if app.poll() is None:
        app.terminate()
        app.wait(timeout=10)
    server.shutdown()
