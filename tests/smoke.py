"""A local-only GUI exercise. Run via smoke.sh with a clean data directory."""
import http.server
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import threading
import time

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        if self.path == '/forms':
            script = Path("src/fill.js").read_text()
            self.wfile.write(("""<form>
                <input type=email autocomplete=email>
                <input type=password>
                <input type=text autocomplete=name></form>
                <script>const fill = """ + script + """;
                const fields = document.querySelectorAll('input');
                const rejected = !fill('https://different.invalid', false, ['test','synthetic']);
                const login = fill(location.origin, false, ['test','synthetic']);
                const contact = fill(location.origin, true, ['Demo']);
                if (rejected && login && contact && fields[0].value === 'test' &&
                    fields[1].value === 'synthetic' && fields[2].value === 'Demo')
                    document.title = 'Forms passed';
                </script>""").encode())
            return
        self.wfile.write(b"""<title>Loading</title>
            <script>
            let state = localStorage.getItem('marker') || 'empty';
            document.title = state + location.pathname;
            if (location.pathname == '/normal') localStorage.setItem('marker','saved');
            </script>""")

def x(*args):
    return subprocess.run(['xdotool', *map(str, args)], capture_output=True, text=True).stdout.strip()

def wait_for(predicate, label):
    for _ in range(250):
        value = predicate()
        if value:
            return value
        if app.poll() is not None:
            raise RuntimeError(f"Browser exited with {app.returncode}")
        time.sleep(0.08)
    raise RuntimeError(f"Timeout waiting for {label}. Windows: {x('search','--onlyvisible','--name','Bomby','getwindowname','%@')}")

def focus(title):
    win = wait_for(lambda: x("search", "--all", "--onlyvisible", "--pid", app.pid, "--name", "^"+title+"$"), title).splitlines()[0]
    x("windowfocus", "--sync", win)
    return win

def keys(*names):
    for name in names:
        x("key","--clearmodifiers",name)
        time.sleep(0.12)

def visit(path):
    keys("ctrl+l")
    x("type", "--delay", "4", root+path)
    keys("Return")

def records(profile):
    with sqlite3.connect(base / profile / "browser.sqlite") as db:
        return db.execute("SELECT list,title,url FROM pages").fetchall()

server = http.server.ThreadingHTTPServer(("127.0.0.1",0), Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
root = f"http://127.0.0.1:{server.server_port}"
base = Path(os.environ["XDG_DATA_HOME"])/"bomby/profiles"
app = subprocess.Popen([sys.argv[1],"--timing"])
try:
    first = focus("New tab — Bomby")
    x("windowsize", "--sync", first, "1240", "820")
    time.sleep(0.5)
    keys("ctrl+comma")
    focus("Settings — Bomby")
    keys("ctrl+w")
    focus("New tab — Bomby")
    # New tab customization opens the Appearance route inside the window.
    x("mousemove", "--window", first, 1168, 775, "click", 1)
    focus("Settings — Bomby")
    keys("ctrl+w")
    focus("New tab — Bomby")
    extension = {
        "name": "Fixture", "matches": ["http://127.0.0.1/*"], "early": False, "css": [],
        "js": ["""if (location.pathname === '/extension') {
            const style = getComputedStyle(document.documentElement);
            document.title = style.getPropertyValue('--css-only').trim() === 'ok'
                ? 'Extension passed' : 'Missing standalone stylesheet';
        }"""]
    }
    stylesheet = {
        "name": "Reading style", "matches": ["http://127.0.0.1/extension*"],
        "early": False, "css": [":root { --css-only: ok; }"], "js": []
    }
    with sqlite3.connect(base / "Default" / "browser.sqlite") as db:
        for record in [extension, stylesheet]:
            db.execute("INSERT INTO extensions VALUES (?,?,1)", (record["name"], json.dumps(record)))
    # Click through the placeholder and submit with the new-tab arrow.
    x("mousemove", "--window", first, 450, 413, "click", 1)
    x("type", "--delay", "4", root+"/normal")
    x("mousemove", "--window", first, 900, 413, "click", 1)
    focus("empty/normal — Bomby")
    keys("ctrl+d")
    # Hit the actual plus and the close button in the tab strip.
    x("mousemove", "--window", first, 294, 25, "click", 1)
    focus("New tab — Bomby")
    x("mousemove", "--window", first, 481, 27, "click", 1)
    focus("empty/normal — Bomby")
    keys("ctrl+t")
    focus("New tab — Bomby")
    keys("ctrl+w")
    focus("empty/normal — Bomby")
    keys("ctrl+shift+t")
    focus("New tab — Bomby")
    keys("ctrl+1")
    focus("empty/normal — Bomby")
    keys("ctrl+9")
    focus("New tab — Bomby")
    keys("ctrl+w", "ctrl+shift+n")
    focus("New tab — Bomby Private")
    visit("/private")
    focus("empty/private — Bomby Private")
    keys("ctrl+d","ctrl+shift+w")
    focus("empty/normal — Bomby")
    visit("/again")
    focus("saved/again — Bomby")
    subprocess.run([sys.argv[1],"--profile","Work",root+"/second"],check=True,timeout=10)
    focus("empty/second — Bomby")
    keys("ctrl+shift+w")
    focus("saved/again — Bomby")
    for shortcut, title in [("ctrl+h", "History"), ("ctrl+shift+o", "Bookmarks"),
                            ("ctrl+j", "Downloads"), ("ctrl+comma", "Settings")]:
        keys(shortcut)
        focus(title+" — Bomby")
        keys("ctrl+w")
        focus("saved/again — Bomby")
    visit("/forms")
    focus("Forms passed — Bomby")
    visit("/extension")
    focus("Extension passed — Bomby")
    keys("ctrl+shift+w")
    assert app.wait(timeout=10) == 0
    regular, work = records("Default"), records("Work")
    assert ("Bookmarks","empty/normal",root+"/normal") in regular, regular
    assert ("History","saved/again",root+"/again") in regular, regular
    assert not any("/private" in url or "/second" in url for _,_,url in regular), regular
    assert work == [("History","empty/second",root+"/second")], work
    assert sorted(p.name for p in base.iterdir()) == ["Default","Work"]
    print("PASS: navigation, JavaScript, tabs, bookmarks, history, private storage, profile isolation, form logic and extension injection")
finally:
    if app.poll() is None:
        app.terminate()
        app.wait(timeout=10)
    server.shutdown()
