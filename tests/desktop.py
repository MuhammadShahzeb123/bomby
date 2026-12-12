"""Drive the real GTK application in an isolated X11 desktop using named controls."""
from contextlib import closing
import hashlib
import http.server
import json
import os
from pathlib import Path
import sqlite3
import ssl
import subprocess
import sys
import threading
import time
import zipfile

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

HOME = Path(os.environ["HOME"])
CHROME = Path(os.environ["XDG_CONFIG_HOME"]) / "google-chrome"
PROFILES = Path(os.environ["XDG_DATA_HOME"]) / "bomby/profiles"
HISTORY_ROWS = 10000
background_requested = threading.Event()
popup_network = threading.Event()
download_requested = threading.Event()
held_resource = threading.Event()
release_resource = threading.Event()
BOOKMARKS = """<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
<DL><p><DT><H3>Tools</H3>
<DL><p><DT><A HREF="https://tools.example/">Tools</A>
</DL><p></DL><p></DL><p>"""


def seed(server_url):
    assert not CHROME.exists() and not PROFILES.exists()
    work = CHROME / "Default"
    second = CHROME / "Profile 2"
    for folder, name in [(work, "Research"), (second, "Personal")]:
        folder.mkdir(parents=True)
        (folder / "Preferences").write_text(json.dumps({
            "profile": {"name": name},
            "browser": {"show_home_button": True},
            "bookmark_bar": {"show_on_all_tabs": True},
            "download": {"prompt_for_download": False},
            "intl": {"selected_languages": "en-GB,en"},
            "pinned_tabs": [
                {"url": server_url + "/bravo"},
                {"url": "https://skip.example/?code=never-import-this-fixture"},
            ] if folder == second else [],
            "extensions": {"pinned_extensions": ["b" * 32, "a" * 32]},
            "custom_links": {"initialized": True, "list": [
                {"title": "From Chrome", "url": server_url + "/alpha"},
                {"title": "Excluded", "url": "https://skip.example/?code=never-import-this-fixture"},
            ]},
        }))
        for file in ("Login Data", "Cookies", "Web Data"):
            (folder / file).write_text("never-import-this-fixture")
        (folder / "Bookmarks").write_text(json.dumps({"roots": {"bookmark_bar": {
            "children": [{"name": "Tools", "children": [
                {"name": name, "url": f"https://{name.lower()}.example/"}]}]}}}))
    (work / "AccountBookmarks").write_text(json.dumps({"roots": {"other": {
        "children": [{"name": "Account link", "url": "https://account.example/"}]}}}))
    with sqlite3.connect(work / "History") as db:
        db.execute("CREATE TABLE urls(url TEXT,title TEXT,last_visit_time INTEGER)")
        db.executemany("INSERT INTO urls VALUES(?,?,?)",
                       ((f"https://reading.example/{i}", f"Page {i}", 13340568000000000+i)
                        for i in range(HISTORY_ROWS)))
        db.execute("INSERT INTO urls VALUES('https://auth.example/?code=demo','Skipped',1)")
    for letter, manifest in [
        ("a", {"name": "Fixture reader", "permissions": ["storage"], "default_locale": "en",
               "options_ui": {"page": "options.html"},
               "action": {"default_popup": "popup.html"}, "content_scripts": [
            {"matches": ["*://127.0.0.1/*"], "exclude_matches": ["*://127.0.0.1/skip*"],
             "css": ["reader.css"], "js": ["reader.js"]},
            {"matches": ["http://127.0.0.1/proof*"], "js": ["proof.js"]}]}),
        ("b", {"name": "Worker fixture", "background": {"service_worker": "worker.js"}}),
    ]:
        dest = work / "Extensions" / (letter * 32) / "1.2.0_0"
        dest.mkdir(parents=True)
        (dest / "manifest.json").write_text(json.dumps({
            "manifest_version": 3, "version": "1.2.0", **manifest}))
        locale = dest / "_locales/en"
        locale.mkdir(parents=True)
        (locale / "messages.json").write_text(json.dumps({
            "hello": {"message": "Read $COUNT$ times", "placeholders": {"count": {"content": "$1"}}}
        }))
        (dest / "popup.html").write_text("""
            <link rel="stylesheet" href="popup.css">
            <p id="counter">Waiting for the script</p><script src="popup.js"></script>""")
        (dest / "popup.css").write_text("body { --popup-style: yes; }")
        (dest / "options.html").write_text("""
            <label>Reading preferences</label><script src="options.js"></script>""")
        (dest / "options.js").write_text("""
            (async () => {
                try { await fetch("__SERVER__/popup-request", {mode: "no-cors"}); } catch {}
                const {popup} = await browser.storage.local.get("popup");
                if (popup === "Read 2 times" && chrome.runtime.getManifest().options_ui.page === "options.html") {
                    await chrome.storage.local.set({color: "blue"});
                    await chrome.storage.local.set({color: "blue"});
                    await chrome.storage.local.set({color: "indigo"});
                }
            })();
        """.replace("__SERVER__", server_url))
        (dest / "popup.js").write_text("""
            (async () => {
                try { await fetch("__SERVER__/popup-request", {mode: "no-cors"}); } catch {}
                const {visits} = await chrome.storage.local.get("visits");
                const msg = browser.i18n.getMessage("Hello", String(visits));
                document.querySelector("#counter").textContent = msg;
                if (chrome.runtime.id === "a".repeat(32)
                    && browser.runtime.getManifest().name === "Fixture reader"
                    && getComputedStyle(document.body).getPropertyValue("--popup-style").trim() === "yes") {
                    const {opens} = await chrome.storage.local.get({opens: 0});
                    await chrome.storage.local.set({popup: msg, opens: opens + 1});
                }
            })();
        """.replace("__SERVER__", server_url))
        (dest / "reader.css").write_text(":root { --fixture-style: yes; }")
        (dest / "reader.js").write_text(
            "document.documentElement.dataset.first='yes';"
            "if(location.pathname.startsWith('/skip')) document.title='Unexpected script';")
        (dest / "proof.js").write_text("""
            const root = document.documentElement;
            if (root.dataset.first === 'yes' && typeof window.fromPage === 'undefined'
                && chrome.runtime.getManifest().version === "1.2.0"
                && browser.i18n.getMessage("@@extension_id") === "a".repeat(32)
                && getComputedStyle(root).getPropertyValue('--fixture-style').trim() === 'yes') {
                (async () => {
                    const {visits} = await chrome.storage.local.get({visits: 0});
                    await chrome.storage.local.set({visits: visits + 1, temporary: 1});
                    await chrome.storage.local.remove("temporary");
                    const keys = await browser.storage.local.getKeys();
                    if (keys.length !== 1 || keys[0] !== "visits") throw new Error("key count");
                    if (visits === 1) {
                        const area = browser.storage.local.onChanged;
                        const all = chrome.storage.onChanged;
                        function fromPopup(changes, name) {
                            if (changes.popup?.newValue !== "Read 2 times" || name !== "local") return;
                            all.removeListener(fromPopup);
                            if (!all.hasListeners()) document.title = "Popup updated";
                        }
                        all.addListener(fromPopup);
                        const seen = [];
                        function options(changes) {
                            if (changes.color) seen.push(changes.color);
                            if (seen.length === 2 && !("oldValue" in seen[0]) &&
                                seen[0].newValue === "blue" && seen[1].oldValue === "blue" &&
                                seen[1].newValue === "indigo" && area.hasListener(options)) {
                                area.removeListener(options);
                                document.title = "Options updated";
                            }
                        }
                        area.addListener(options);
                    }
                    chrome.storage.local.get("visits", result => {
                        document.title = "Extension passed " + result.visits;
                    });
                })().catch(error => document.title = "Storage error " + error.message);
            }
        """)
    with zipfile.ZipFile(HOME / "takeout.zip", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("Takeout/Chrome/Bookmarks.html", BOOKMARKS)
        z.writestr("Takeout/Chrome/Reading List.html",
                   f'<!doctype html><a href="{server_url}/alpha">Saved story</a>')
        z.writestr("Takeout/Chrome/BrowserHistory.json", json.dumps({
            "Browser History": [{"url": "https://history.example/", "title": "Archive"}]}))
        z.writestr("Takeout/Chrome/SyncSettings.json", json.dumps({
            "Preferences": [{"name": "browser.show_home_button", "value": "false"}]}))
        z.writestr("Takeout/Chrome/Other.json", "never-import-this-fixture")


def checksums():
    return {f: hashlib.sha256(f.read_bytes()).digest() for f in CHROME.rglob("*") if f.is_file()}


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path == "/held-image":
            held_resource.set()
            release_resource.wait(45)
            self.close_connection = True
            return
        if self.path in ("/bravo", "/unload"):
            background_requested.set()
        if self.path == "/popup-request":
            popup_network.set()
        if self.path == "/controls":
            # Ensure responseStart is measurable even on a loopback connection.
            time.sleep(.15)
        if self.path == "/download":
            download_requested.set()
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="sample.txt"')
            self.end_headers()
            self.wfile.write(b"downloaded")
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        if self.path == "/unload":
            self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if self.path == "/pending":
            self.wfile.write(b"""<title>Pending image</title><body>
                <img src="/held-image"><p>Still loading</p>""")
            return
        if self.path == "/escape":
            self.wfile.write(b"""<title>Dialog open</title><body>
                <dialog style="width:80vw;height:70vh">Press Escape</dialog>
                <script>
                const modal = document.querySelector("dialog");
                modal.onclose = () => document.title = "Dialog closed";
                modal.showModal();
                window.addEventListener("keydown", event => {
                    if (event.key === "x" && modal.open) document.title = "Dialog focused";
                });
                </script>""")
            return
        if self.path == "/controls":
            self.wfile.write(b"""<script>
                sessionStorage.loads = +(sessionStorage.loads || 0) + 1;
                document.title = "Controls " + sessionStorage.loads;
                </script>""")
            return
        if self.path == "/permissions":
            self.wfile.write(b"""<title>Permission fixture</title><body>
                <style>body{display:grid;grid-template-columns:1fr 1fr;height:92vh}</style>
                <button id="loc">Request location</button><button id="notice">Notify</button>
                <script>
                loc.onclick = () => navigator.geolocation.getCurrentPosition(
                    () => document.title = "Unexpected location grant",
                    () => document.title = "Location blocked");
                notice.onclick = async () => {
                    if (!window.Notification) return document.title = "Notifications unavailable";
                    const answer = await Notification.requestPermission();
                    document.title = "Notification " + answer;
                    if (answer === "granted") new Notification("Local test message");
                };
                </script>""")
            return
        if self.path == "/unload":
            self.wfile.write(b"""<script>
                const visits = +(localStorage.loads || 0) + 1;
                localStorage.loads = String(visits);
                document.title = "Memory page " + visits;
                </script>""")
            return
        if self.path == "/store":
            self.wfile.write(b"""<script>
                localStorage.setItem('test','yes');
                document.cookie='fixture=ok; Max-Age=120; SameSite=Lax; Path=/';
                document.title = "Stored " + location.hostname;
                </script>""")
            return
        if self.path == "/check":
            self.wfile.write(b"""<script>
                const stored = localStorage.getItem('test') === 'yes';
                const cookie = document.cookie.includes('fixture=ok');
                document.title = stored && cookie ? "Intact" : (stored || cookie ? "Partial" : "Empty");
                </script>""")
            return
        if self.path == "/screen":
            self.wfile.write(b"""<title>Ready</title>
                <button style="height:60vh;width:80vw"
                        onclick="document.documentElement.requestFullscreen()">Full screen</button>
                <script>
                document.addEventListener("fullscreenchange", () =>
                    document.title = document.fullscreenElement ? "Entered" : "Returned");
                </script>""")
            return
        name = {"/alpha": "Alpha", "/bravo": "Bravo", "/proof": "No extension",
                "/external": "External link", "/explicit": "Explicit profile",
                "/skip": "Excluded"}.get(self.path, "Page")
        self.wfile.write((f"<title>{name}</title><script>window.fromPage = true;"
                          "if(window.chrome?.storage || window.browser?.storage) document.title='API leaked';"
                          "</script>"
                          "<body><a href='/download'>Download</a></body>").encode())


def query(name, sql):
    file = PROFILES / name / "browser.sqlite"
    if not file.exists():
        return []
    with closing(sqlite3.connect(f"{file.as_uri()}?mode=ro", uri=True)) as db:
        return db.execute(sql).fetchall()


def x(*args):
    return subprocess.run(["xdotool", *map(str, args)], capture_output=True,
                          text=True).stdout.strip()


def key(*keys):
    for k in keys:
        x("key", "--clearmodifiers", k)
        time.sleep(.13)


def wait(fn, what, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if app.poll() is not None:
            raise RuntimeError(f"Exited while waiting for {what}: {app.returncode}")
        try:
            result = fn()
            if result:
                return result
        except (GLib.Error, sqlite3.OperationalError):
            pass
        time.sleep(.08)
    names = x("search", "--onlyvisible", "--all", "--pid", app.pid, "--name", ".*","getwindowname", "%@")
    raise AssertionError(f"Timed out waiting for {what}. Visible windows: {names}")


def window(name):
    win = wait(lambda: x("search", "--onlyvisible", "--all", "--pid", app.pid, "--name",
                         "^"+name+"$"), name).splitlines()[0]
    x("windowactivate", "--sync", win)
    return win


def page(title, private=False):
    return window(title + " — Bomby" + (" Private" if private else ""))


def navigate(text):
    # A popup or private window can still be releasing keyboard focus. Wait
    # for the browser field before sending keys to a newly activated window.
    key("ctrl+l")
    address = element("Address and search bar")
    wait(lambda: address.get_state_set().contains(Atspi.StateType.FOCUSED),
         "address bar focus")
    x("type", "--clearmodifiers", "--delay", 6, text)
    wait(lambda: Atspi.Text.get_text(address, 0, -1) == text, f"complete address {text}")
    key("Return")


def walk(node):
    if node is None:
        return
    yield node
    if node.get_role_name() in ("document web", "web document"):
        return
    for index in range(node.get_child_count()):
        yield from walk(node.get_child_at_index(index))


def desktop():
    root = Atspi.get_desktop(0)
    for i in range(root.get_child_count()):
        node = root.get_child_at_index(i)
        if node and node.get_process_id() == app.pid:
            # The same action can appear in the toolbars of several profiles.
            windows = [node.get_child_at_index(i) for i in range(node.get_child_count())]
            windows = [w for w in windows if w]
            windows.sort(key=lambda w: not w.get_state_set().contains(Atspi.StateType.ACTIVE))
            for win in windows:
                yield from walk(win)


def element(name, role=None, desc=None, seconds=20):
    def look():
        for node in desktop():
            if node.get_name() != name:
                continue
            if desc and desc not in node.get_description():
                continue
            if role and node.get_role_name() != role:
                continue
            if node.get_state_set().contains(Atspi.StateType.SHOWING):
                return node
    return wait(look, name, seconds)


def click(name, role="push button", desc=None):
    node = element(name, role, desc)
    rect = node.get_extents(Atspi.CoordType.SCREEN)
    x("mousemove", rect.x + rect.width//2, rect.y + rect.height//2, "click", 1)
    time.sleep(.23)


def fill(name, text):
    def field():
        return next((node for node in desktop() if node.get_name() == name
                     and node.get_state_set().contains(Atspi.StateType.EDITABLE)
                     and node.get_state_set().contains(Atspi.StateType.SHOWING)), None)
    entry = wait(field, name)
    rect = entry.get_extents(Atspi.CoordType.SCREEN)
    x("mousemove", rect.x + rect.width//2, rect.y + rect.height//2, "click", 1)
    wait(lambda: entry.get_state_set().contains(Atspi.StateType.FOCUSED), name + " focus")
    key("ctrl+a")
    x("type", "--clearmodifiers", "--delay", 15, text)
    wait(lambda: Atspi.Text.get_text(entry, 0, -1) == text, name + " contents")


def validate_import():
    work = "Chrome-Default"
    assert query(work, "SELECT list, COUNT(*) FROM pages GROUP BY list") == [
        ("Bookmarks", 2), ("History", HISTORY_ROWS)]
    assert query(work, "SELECT folder FROM bookmark_paths WHERE toolbar") == [("Tools",)]
    assert query("Chrome-Profile-2", "SELECT title FROM pages") == [("Personal",)]
    pins = dict(query("Chrome-Profile-2", "SELECT key,value FROM prefs"))["pinned_tabs"]
    assert json.loads(pins) == [server_url + "/bravo"]
    prefs = dict(query(work, "SELECT key,value FROM prefs"))
    assert prefs["display_name"] == "Research" and prefs["language"] == "en-GB"
    assert prefs["bookmarks_bar"] == "1"
    assert prefs["shortcut_mode"] == "custom"
    assert json.loads(prefs["shortcuts"]) == [{"name": "From Chrome", "url": server_url + "/alpha"}]
    assert query(work, "SELECT name,enabled FROM extensions") == [("Fixture reader", 0)]
    assert query(work, "SELECT name FROM extension_pins") == [("Fixture reader",)]
    assert not query("Chrome-Profile-2", "SELECT name FROM extension_pins")
    assert not query("Default", "SELECT * FROM pages")
    assert set(p.name for p in PROFILES.iterdir()) == {work, "Chrome-Profile-2", "Default"}
    assert all(b"never-import-this-fixture" not in p.read_bytes()
               for p in PROFILES.rglob("browser.sqlite*"))


def migrate():
    initial = page("New tab")
    click("Import Chrome")
    page("Settings")
    element("All local profiles (2)", "combo box")
    start = time.monotonic()
    click("Import all profiles")
    element("2 of 2 profiles imported", "label")
    print(f"Imported two profiles with {HISTORY_ROWS} history entries in "
          f"{time.monotonic()-start:.2f} s including UI polling.")
    validate_import()
    click("Import all profiles")
    element("New bookmarks 0  ·  History 0  ·  Settings 0  ·  Extensions 0", "label")
    validate_import()
    click("Open profile")
    work = page("New tab")
    assert work != initial
    element("Manage profiles · Research", "push button")
    click("From Chrome")
    page("Alpha")
    navigate(server_url + "/proof")
    page("No extension")
    navigate("bomby://extensions")
    page("Extensions")
    click("Enable Fixture reader", None)
    window("Review extension access")
    click("Cancel")
    assert query("Chrome-Default", "SELECT enabled FROM extensions") == [(0,)]
    click("Enable Fixture reader", None)
    window("Review extension access")
    click("Allow and enable")
    wait(lambda: query("Chrome-Default", "SELECT enabled FROM extensions") == [(1,)], "consent")
    navigate(server_url + "/proof")
    page("Extension passed 1")
    key("ctrl+r")
    page("Extension passed 2")
    assert query("Chrome-Default", "SELECT key,value FROM extension_storage") == [("visits", "2")]
    assert not query("Default", "SELECT key,value FROM extension_storage")
    click("Pinned extension · Fixture reader")
    wait(lambda: query("Chrome-Default", "SELECT value FROM extension_storage WHERE key='popup'") ==
         [('"Read 2 times"',)], "localized popup with local stylesheet and shared storage")
    assert not popup_network.is_set(), "The local popup unexpectedly contacted the server"
    click("Close extension popup")
    page("Popup updated")
    click("Extensions")
    click("Unpin Fixture reader from toolbar")
    wait(lambda: not query("Chrome-Default", "SELECT name FROM extension_pins"),
         "extension removed from toolbar")
    click("Extensions")
    click("Open Fixture reader popup")
    wait(lambda: query("Chrome-Default", "SELECT value FROM extension_storage WHERE key='opens'") ==
         [("2",)], "same popup via extensions menu")
    click("Close extension popup")
    click("Extensions")
    click("Pin Fixture reader to toolbar")
    element("Pinned extension · Fixture reader", "push button")
    print("Imported a toolbar pin, used both popup launchers, unpinned and pinned the action.")
    key("ctrl+t")
    page("New tab")
    navigate("bomby://extensions")
    page("Extensions")
    click("Options for Fixture reader")
    window("Fixture reader options")
    wait(lambda: query("Chrome-Default", "SELECT value FROM extension_storage WHERE key='color'") ==
         [('"indigo"',)], "offline options page with shared extension storage")
    assert not popup_network.is_set(), "The local options page unexpectedly contacted the server"
    click("Done")
    page("Extensions")
    key("ctrl+w")
    page("Options updated")
    print("Offline options notified an open tab of changed values without a reload.")
    navigate(server_url + "/skip")
    page("Excluded")
    time.sleep(.5)
    assert x("getwindowname", work) == "Excluded — Bomby"
    key("ctrl+shift+n")
    page("New tab", True)
    navigate(server_url + "/proof")
    page("No extension", True)
    key("ctrl+shift+w")
    page("Excluded")
    print("Consent, CSS, isolated scripts, storage, exclusions and private-window isolation passed.")
    (HOME / "Downloads/sample.txt").write_text("old")
    navigate(server_url + "/download")
    wait(download_requested.is_set, "HTTP download request")
    target = HOME / "Downloads/sample (1).txt"
    wait(lambda: target.exists() and target.read_text() == "downloaded", "download")
    wait(lambda: query("Chrome-Default", "SELECT path FROM transfers") == [(str(target),)],
         "download history")
    assert (HOME / "Downloads/sample.txt").read_text() == "old"
    key("ctrl+shift+w")
    x("windowactivate", "--sync", initial)
    page("Settings")
    key("ctrl+r")
    time.sleep(.35)
    print("Profile deduplication and collision-safe download passed.")


def movement():
    key("ctrl+1")
    win = page("New tab")
    navigate(server_url + "/alpha")
    page("Alpha")
    navigate(server_url + "/bravo")
    page("Bravo")
    for shortcut, title in [("alt+Home", "New tab"), ("alt+Left", "Bravo"),
                            ("alt+Left", "Alpha"), ("alt+Left", "New tab"),
                            ("alt+Right", "Alpha"), ("alt+Right", "Bravo"),
                            ("alt+Right", "New tab")]:
        key(shortcut)
        page(title)
    key("ctrl+j")
    page("Downloads")
    key("ctrl+h")
    page("History")
    x("mousemove", "--window", win, 382, 27, "mousedown", 1)
    for pos in range(410, 696, 25):
        x("mousemove", "--window", win, pos, 27)
        time.sleep(.05)
    x("mouseup", 1)
    key("ctrl+2")
    page("Downloads")
    key("ctrl+3")
    page("Settings")
    x("mousemove", "--window", win, 595, 25, "click", 2)
    page("History")
    key("ctrl+1", "ctrl+shift+a")
    x("type", "--delay", 12, "history")
    time.sleep(.4)
    key("Return")
    page("History")
    print("Mixed web/native history, reorder, middle-click close and tab search passed.")


def archive():
    subprocess.run([sys.argv[1], "--profile", "Archive", "bomby://settings/import"],
                   check=True, timeout=15)
    page("Settings")
    click("Choose file…")
    window("Choose a Google Takeout ZIP or Chrome export")
    element("Open", "push button")
    time.sleep(.5)
    key("ctrl+l", "ctrl+a")
    x("type", "--delay", 24, HOME / "takeout.zip")
    time.sleep(.5)
    key("Return")
    wait(lambda: query("Archive", "SELECT list FROM pages ORDER BY list") ==
         [("Bookmarks",), ("History",)], "Takeout ZIP import")
    assert query("Archive", "SELECT folder FROM bookmark_paths") == [("Tools",)]
    assert query("Archive", "SELECT value FROM prefs WHERE key='show_home'") == [("0",)]
    assert query("Archive", "SELECT title,is_read FROM reading_list") == [("Saved story", 0)]
    page("Settings")
    key("ctrl+f")
    x("type", "--delay", 15, "hardware acceleration")
    element("Search results", "label")
    key("Return")
    element("Use graphics acceleration when available", "label")
    key("alt+Left")
    element("Import into separate profiles", "label")
    key("alt+f")
    click("Reading list")
    element("Unread", "label")
    click("Pin reading list to toolbar")
    click("Mark as read · Saved story")
    element("Read", "label")
    click("Mark as unread · Saved story")
    click("Open saved page · Saved story")
    page("Alpha")
    assert query("Archive", "SELECT is_read FROM reading_list") == [(1,)]
    navigate(server_url + "/bravo")
    page("Bravo")
    click("Add current tab")
    element("Open saved page · Bravo", "push button")
    fill("Search reading list", "nothing123")
    element("No saved pages match your search.", "label")
    fill("Search reading list", "story")
    element("Open saved page · Saved story", "push button")
    click("Close reading list")
    click("Reading list")
    click("Unpin reading list from toolbar")
    click("Close reading list")
    assert query("Archive", "SELECT title,is_read FROM reading_list ORDER BY title") == [
        ("Bravo",0), ("Saved story",1)]
    assert not query("Default", "SELECT * FROM reading_list")
    key("ctrl+shift+w")
    page("History")
    print("Takeout ZIP, settings search, reading list, pinning and per-profile read states passed.")


def preferences(name, **prefs):
    profile = PROFILES / name
    profile.mkdir(exist_ok=True)
    with sqlite3.connect(profile / "browser.sqlite") as db:
        db.execute("CREATE TABLE IF NOT EXISTS prefs(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        db.executemany("INSERT OR REPLACE INTO prefs VALUES (?,?)", prefs.items())


def pinned_session():
    name = "Chrome-Profile-2"
    command = [sys.argv[1], "--profile", name]
    preferences(name, startup="restore")
    background_requested.clear()
    subprocess.run(command, check=True, timeout=15)
    page("New tab")
    element("Manage profiles · Personal", "push button")
    navigate(server_url + "/alpha")
    page("Alpha")
    assert not background_requested.is_set(), "The imported pin loaded before selection"
    key("ctrl+1")
    page("Bravo")
    assert background_requested.is_set()
    key("ctrl+2")
    page("Alpha")
    key("ctrl+shift+w")
    page("History")
    state = dict(query(name, "SELECT key,value FROM prefs"))
    assert json.loads(state["pinned_tabs"]) == [server_url + "/bravo"]
    assert json.loads(state["session"]) == [server_url + "/alpha"]
    assert state["session_active"] == "1"
    background_requested.clear()
    subprocess.run(command, check=True, timeout=15)
    page("Alpha")
    assert not background_requested.is_set(), "A restored background pin made a request"
    key("ctrl+1")
    page("Bravo")
    key("ctrl+w")
    page("Alpha")
    key("ctrl+shift+w")
    page("History")
    assert dict(query(name, "SELECT key,value FROM prefs"))["pinned_tabs"] == "[]"
    print("Imported a deferred pin, restored the selected website and removed the pin.")


def interaction():
    preferences("Session", startup="restore")
    background_requested.clear()
    command = [sys.argv[1], "--profile", "Session"]
    first, second = server_url + "/screen", server_url + "/bravo"
    subprocess.run([*command, first, second], check=True, timeout=15)
    win = page("Ready")
    time.sleep(.6)
    x("mousemove", "--window", win, 345, 307, "click", 1)
    page("Entered")
    element(server_url + "   ·   Press Esc or F11 to exit full screen", "label")
    key("Escape")
    page("Returned")
    element("Address and search bar")
    x("mousemove", "--window", win, 314, 388, "keydown", "ctrl", "click", 4, "keyup", "ctrl")
    element("Zoom  110%", "label")
    assert query("Session", "SELECT host,percent FROM site_zoom") == [("127.0.0.1", 110)]
    subprocess.run([*command, server_url + "/alpha"], check=True, timeout=15)
    page("Alpha")
    key("alt+f")
    element("110%", "push button")
    key("Escape")
    navigate(server_url.replace("127.0.0.1", "localhost") + "/skip")
    page("Excluded")
    key("alt+f")
    element("100%", "push button")
    key("Escape")
    navigate("bomby://settings/accessibility")
    page("Settings")
    click("Reset zoom for 127.0.0.1")
    element("Zoom in or out on a website to save its zoom level. Ctrl+0 restores the default.", "label")
    assert not query("Session", "SELECT * FROM site_zoom")
    key("ctrl+w")
    page("Returned")
    key("alt+f")
    element("100%", "push button")
    key("Escape")
    key("ctrl+0")
    element("Zoom  100%", "label")
    key("F11")
    element(server_url + "   ·   Press Esc or F11 to exit full screen", "label")
    key("ctrl+l")
    element("Address and search bar")
    assert not background_requested.is_set(), "A background tab made an early request"
    key("Escape", "ctrl+shift+w")
    page("History")

    def session():
        return json.loads(dict(query("Session", "SELECT key,value FROM prefs"))["session"])

    assert session() == [first, second]
    subprocess.run(command, check=True, timeout=15)
    page("Ready")
    key("ctrl+2")
    page("Bravo")
    assert background_requested.is_set()
    key("ctrl+w")
    page("Ready")
    key("ctrl+w")
    page("History")
    assert session() == [first]
    subprocess.run(command, check=True, timeout=15)
    page("Ready")
    key("ctrl+shift+w")
    page("History")
    print("Fullscreen, Ctrl+scroll and restoring both a closed window and its last tab passed.")


def unloading():
    subprocess.run([sys.argv[1], "--profile", "Memory", server_url + "/alpha"],
                   check=True, timeout=15)
    page("Alpha")
    navigate(server_url + "/unload")
    page("Memory page 1")
    key("ctrl+t")
    page("New tab")
    navigate("bomby://settings/performance")
    page("Settings")
    background_requested.clear()
    click("Review tabs")
    click("Cancel")
    click("Review tabs")
    click("Unload")
    element("Unloaded one tab.", "label")
    click("Review tabs")
    element("No background tabs can be unloaded right now.", "label")
    assert not background_requested.is_set(), "Unloading made a new request"
    key("ctrl+1")
    page("Memory page 2")
    assert background_requested.is_set(), "Selecting the unloaded tab did not reload it"
    key("alt+Left")
    page("Alpha")
    key("alt+Right")
    wait(lambda: x("getwindowname", x("getactivewindow")).startswith("Memory page "), "forward")
    key("ctrl+shift+w")
    page("History")
    print("Explicit tab unloading preserved back/forward history and reloaded on selection.")


def diagnostics():
    # The clipboard belongs to the disposable Xvfb desktop.
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk, Gdk
    subprocess.run([sys.argv[1], "--profile", "DiagnosticFixture", "bomby://settings/system"],
                   check=True, timeout=15)
    page("Settings")
    click("View details")
    window("Browser diagnostics")
    element("Acceleration policy", "label")
    click("Dismiss dialog")
    page("Settings")
    click("View details")
    window("Browser diagnostics")
    click("Copy details")
    page("Settings")
    clip = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    text = wait(clip.wait_for_text, "diagnostics clipboard")
    assert "WebKitGTK 2." in text and "GTK 3." in text and "JavaScript" in text
    for private in [str(HOME), "DiagnosticFixture", "http:", "https:", "bomby://", "Fixture reader"]:
        assert private not in text, private
    key("ctrl+shift+w")
    page("History")
    print("Copied browser diagnostics without paths, URLs, profile or extension names.")


def sites():
    other = server_url.replace("127.0.0.1", "localhost")
    subprocess.run([sys.argv[1], "--profile", "Sites", server_url + "/store"],
                   check=True, timeout=15)
    page("Stored 127.0.0.1")
    navigate(other + "/store")
    page("Stored localhost")
    navigate("bomby://settings/sites")
    page("Settings")
    element("2 sites", "label")
    click("Remove data for 127.0.0.1")
    window("Delete site data")
    key("Return")
    page("Settings")
    element("2 sites", "label")
    click("Remove data for 127.0.0.1")
    click("Cancel")
    element("2 sites", "label")
    click("Remove data for 127.0.0.1")
    window("Delete site data")
    click("Delete data")
    element("Site data removed.", "label")
    element("Remove data for localhost")
    navigate(server_url + "/check")
    page("Empty")
    navigate(other + "/check")
    page("Intact")
    key("ctrl+shift+w")
    page("History")
    print("Clearing a selected site preserved the other site's cookie and storage.")


def failures():
    subprocess.run([sys.argv[1], "--profile", "Errors", server_url + "/alpha"],
                   check=True, timeout=15)
    page("Alpha")
    # Bind, address and certify the same loopback IP. "localhost" can
    # resolve to ::1 first, which has no listener in this IPv4-only fixture.
    key_path, cert_path = HOME / "test.key", HOME / "test.crt"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
                    "-keyout", key_path, "-out", cert_path],
                   check=True, capture_output=True, timeout=20)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert_path, key_path)
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site) as untrusted:
        untrusted.socket = tls.wrap_socket(untrusted.socket, server_side=True)
        threading.Thread(target=untrusted.serve_forever, daemon=True).start()
        try:
            navigate(f"https://127.0.0.1:{untrusted.server_port}/bravo")
            try:
                page("Connection blocked")
            except AssertionError:
                for node in desktop():
                    if node.get_role_name() == "label" and node.get_state_set().contains(Atspi.StateType.SHOWING):
                        print("Certificate check", node.get_name()[:160])
                raise
            element("This connection isn’t private", "label")
            click("Go back")
            page("Alpha")
        finally:
            untrusted.shutdown()
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site, bind_and_activate=False) as paused:
        paused.server_bind()
        navigate(f"http://127.0.0.1:{paused.server_port}/bravo")
        page("Site unreachable")
        assert query("Errors", "SELECT url FROM pages WHERE list='History'") == [
            (server_url + "/alpha",)]
        paused.server_activate()
        threading.Thread(target=paused.serve_forever, daemon=True).start()
        try:
            click("Try again")
            page("Bravo")
            key("alt+Left")
            page("Alpha")
        finally:
            paused.shutdown()
    key("ctrl+shift+w")
    page("History")
    print("Blocked an untrusted certificate and retried an offline page without logging failures.")


def shortcuts():
    links = [{"name": "From Chrome", "url": server_url + "/alpha"},
             {"name": "A long name — a <sample> & test", "url": server_url + "/bravo"}]
    preferences("Tiles", shortcut_mode="custom", shortcuts=json.dumps(links))
    subprocess.run([sys.argv[1], "--profile", "Tiles", "bomby://settings/shortcuts"],
                   check=True, timeout=15)
    tiles = page("Settings")
    click("Move down · From Chrome")
    sql = "SELECT value FROM prefs WHERE key='shortcuts'"
    def saved():
        return json.loads(query("Tiles", sql)[0][0])
    wait(lambda: saved()[0] == links[1], "reordered shortcut")
    click("Edit shortcut · From Chrome")
    window("Edit shortcut")
    fill("Shortcut name", "Renamed")
    click("Save")
    wait(lambda: saved()[1]["name"] == "Renamed", "edited shortcut")
    click("Preview")
    wait(lambda: x("getwindowname", tiles) == "New tab — Bomby", "shortcuts preview")
    x("windowactivate", "--sync", tiles)
    click("Add shortcut")
    window("Add shortcut")
    fill("Shortcut name", "Work")
    fill("Web address", server_url + "/controls")
    click("Save")
    wait(lambda: len(saved()) == 3, "new shortcut")
    x("windowactivate", "--sync", tiles)
    click("Work")
    page("Controls 1")
    key("ctrl+shift+w")
    print("Reordered, renamed, added and opened custom new-tab shortcuts.")


def bookmarks():
    key("ctrl+n")
    page("New tab")
    # Click the centre of controls whose icon changed after the first draw.
    # A GTK drawing area with its own GDK window can block just that region.
    navigate(server_url + "/controls")
    page("Controls 1")
    click("Reload")
    page("Controls 2")
    click("Site information and settings")
    element("Manage site data", "push button")
    click("Page timing")
    element("First response", "label")
    element("Load event complete", "label")
    click("Back to site information")
    element("Manage site data", "push button")
    key("Escape")
    navigate(server_url + "/alpha")
    page("Alpha")
    key("ctrl+d")
    select = "SELECT title FROM pages WHERE list='Bookmarks' AND url='" + server_url + "/alpha'"
    wait(lambda: query("Default", select) == [("Alpha",)], "new bookmark")
    click("Edit bookmark")
    window("Edit bookmark")
    fill("Bookmark name", "Keep this title")
    fill("Bookmark folder 1", "Research")
    click("Save")
    wait(lambda: query("Default", select) == [("Keep this title",)], "edited bookmark")
    assert query("Default", "SELECT folder,toolbar FROM bookmark_paths WHERE folder='Research'") == [("Research", 1)]
    page("Alpha")
    key("ctrl+d")
    window("Edit bookmark")
    click("Cancel")
    assert query("Default", select) == [("Keep this title",)]
    page("Alpha")
    key("ctrl+shift+o")
    page("Bookmarks")
    click("Export bookmarks")
    window("Export bookmarks")
    element("Save", "push button")
    time.sleep(.6)
    key("Return")
    output = HOME / "Downloads/Bookmarks.html"
    wait(output.exists, "HTML bookmarks file")
    assert "Keep this title" in output.read_text() and "Research" in output.read_text()
    page("Bookmarks")
    key("ctrl+shift+w")
    print("A second star click edited the bookmark. Cancel preserved it and HTML export included the folder.")


def preferred_profile():
    # Restart completely. Only the user's chosen destination should get the
    # external link. --profile overrides it without changing their choice.
    global app
    choice = PROFILES / ".startup-profile"
    preferred = "Chrome-Default"
    app = subprocess.Popen([sys.argv[1], "--profile", preferred, "bomby://settings/profiles"])
    page("Settings")
    click("Use this profile")
    wait(lambda: choice.exists() and choice.read_text() == preferred, "startup preference")
    key("ctrl+shift+w")
    assert app.wait(timeout=12) == 0
    app = subprocess.Popen([sys.argv[1], server_url + "/external"])
    page("External link")
    external = "SELECT title FROM pages WHERE list='History' AND title='External link'"
    wait(lambda: query(preferred, external), "external link in chosen profile")
    assert not query("Default", external)
    subprocess.run([sys.argv[1], "--profile", "Default", server_url + "/explicit"],
                   check=True, timeout=15)
    page("Explicit profile")
    explicit = "SELECT title FROM pages WHERE list='History' AND title='Explicit profile'"
    wait(lambda: query("Default", explicit), "explicit profile override")
    assert not query(preferred, explicit)
    assert choice.read_text() == preferred
    key("ctrl+shift+m")
    click("Use this profile at startup")
    wait(lambda: choice.read_text() == "Default", "profile menu change")
    key("ctrl+shift+w")
    page("External link")
    key("ctrl+shift+w")
    assert app.wait(timeout=12) == 0
    print("Chose a startup profile, restarted, opened an external link and checked --profile.")


def new_visits():
    # Simulate later visits in our synthetic source. Only this fixture writer
    # changes it. Verify the source is unchanged after each browser run.
    global app
    source = CHROME / "Default" / "History"
    assert CHROME.parent == HOME / "config" and source.is_file()
    profile = "Chrome-Default"
    visits = "SELECT title FROM pages WHERE list='History' AND url LIKE 'https://updates.test/%' ORDER BY url"
    enabled = "SELECT value FROM prefs WHERE key='chrome_history_startup'"

    def record(number):
        with sqlite3.connect(source) as db:
            db.execute("INSERT INTO urls VALUES(?,?,?)",
                       (f"https://updates.test/{number}", f"Visit {number}", 13340569000000000+number))
        return checksums()

    def close(expected):
        key("ctrl+shift+w")
        assert app.wait(timeout=15) == 0
        assert checksums() == expected

    before = record(1)
    args = [sys.argv[1], "--profile", profile, "bomby://settings/profiles"]
    app = subprocess.Popen(args)
    page("Settings")
    element("Refresh now", "push button")
    assert query(profile, enabled) == [("0",)]
    assert not query(profile, visits)
    click("Refresh now")
    element("Updated 1 page in history.", "label")
    assert query(profile, visits) == [("Visit 1",)]
    click("Refresh now")
    element("History is up to date.", "label")
    title = "Check when this profile opens"
    click(title, "toggle button")
    wait(lambda: query(profile, enabled) == [("1",)], "opt-in with switch")
    click(title, "label")
    wait(lambda: query(profile, enabled) == [("0",)], "opt-out with label")
    click(title, "label")
    wait(lambda: query(profile, enabled) == [("1",)], "opt-in to checking on startup")
    close(before)

    before = record(2)
    app = subprocess.Popen([sys.argv[1], "--private", "--profile", profile])
    page("New tab", True)
    close(before)
    assert query(profile, visits) == [("Visit 1",)]

    app = subprocess.Popen(args)
    page("Settings")
    wait(lambda: query(profile, visits) == [("Visit 1",), ("Visit 2",)], "new visits after startup")
    assert not query("Default", visits)
    assert not query("Chrome-Profile-2", visits)
    key("ctrl+h")
    page("History")
    click("Clear history")
    window("Clear browsing history")
    click("Clear history")
    wait(lambda: not query(profile, enabled) and not query(profile, visits), "history disconnected")
    # The database commits before the window manager has handed keyboard
    # focus back to the history tab. Target that window before closing it.
    page("History")
    close(before)

    before = record(3)
    app = subprocess.Popen(args)
    page("Settings")
    element("Import all profiles", "push button")
    assert not query(profile, visits)
    assert not query(profile, enabled)
    assert not query(profile, "SELECT value FROM prefs WHERE key='chrome_history_link'")
    close(before)
    print("Manual history refresh, opt-in on startup, private isolation and disconnect after clearing passed.")


def escape_key():
    key("ctrl+n")
    page("New tab")
    navigate(server_url + "/escape")
    win = page("Dialog open")
    x("mousemove", "--window", win, 420, 345, "click", 1)
    key("x")
    page("Dialog focused")
    fill("Address and search bar", "discard this edit")
    key("Escape")
    entry = element("Address and search bar")
    wait(lambda: Atspi.Text.get_text(entry, 0, -1) == server_url + "/escape",
         "original address after Escape")
    page("Dialog focused")
    key("Escape")
    page("Dialog closed")
    try:
        navigate(server_url + "/pending")
        page("Pending image")
        wait(held_resource.is_set, "incomplete page resource")
        stop = element("Stop loading", "push button")
        key("Escape")
        wait(lambda: stop.get_name() == "Reload", "stopped pending image")
        page("Pending image")
    finally:
        release_resource.set()
    key("ctrl+shift+w")
    print("Escape restored an edited address, dismissed a web dialog and stopped an incomplete load.")


def permissions():
    key("ctrl+n")
    page("New tab")
    navigate(server_url + "/permissions")
    win = page("Permission fixture")
    x("mousemove", "--window", win, 260, 385, "click", 1)
    element("Allow this page or its embedded content to use your location?", "label")
    click("Always block")
    page("Location blocked")
    check = "SELECT origin,permission FROM site_blocks"
    assert query("Default", check) == [(server_url, "ask_location")]
    key("ctrl+r")
    page("Permission fixture")
    x("mousemove", "--window", win, 260, 385, "click", 1)
    page("Location blocked")
    navigate("bomby://settings/permissions")
    page("Settings")
    click("Reset Location for " + server_url)
    wait(lambda: not query("Default", check), "location block removed")
    navigate(server_url + "/permissions")
    win = page("Permission fixture")
    x("mousemove", "--window", win, 850, 385, "click", 1)
    allow = element("Allow", "push button")
    wait(lambda: allow.get_state_set().contains(Atspi.StateType.SENSITIVE), "notification choice")
    click("Allow")
    page("Notification granted")
    assert not query("Default", check)
    key("ctrl+shift+n")
    page("New tab", True)
    navigate(server_url + "/permissions")
    win = page("Permission fixture", True)
    x("mousemove", "--window", win, 260, 385, "click", 1)
    page("Location blocked", True)
    key("ctrl+shift+w")
    page("Notification granted")
    key("ctrl+shift+w")
    print("Blocked location, reset a site rule, allowed a test notification and checked private isolation.")


if __name__ == "__main__":
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    server_url = f"http://127.0.0.1:{server.server_port}"
    seed(server_url)
    before = checksums()
    app = subprocess.Popen([sys.argv[1], "--timing"])
    try:
        migrate()
        movement()
        pinned_session()
        archive()
        interaction()
        unloading()
        diagnostics()
        sites()
        failures()
        shortcuts()
        # A newly closed secondary window can still own the keyboard.
        # Explicitly activate the original window before sending Ctrl+N.
        page("History")
        bookmarks()
        page("History")
        permissions()
        page("History")
        escape_key()
        page("History")
        assert before == checksums()
        key("ctrl+shift+w")
        assert app.wait(timeout=12) == 0
        preferred_profile()
        assert before == checksums()
        new_visits()
        print("Desktop test passed. Bomby left Chrome source files unchanged.")
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=10)
        server.shutdown()
