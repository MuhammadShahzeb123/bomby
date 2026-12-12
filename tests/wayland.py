"""Exercise the actual title bar on a nested Wayland desktop."""
import http.server
import os
import subprocess
import sys
import threading
import time

import desktop
from desktop import Atspi, element, key, wait, x


def frame(title, private=False):
    name = title + " — Bomby" + (" Private" if private else "")
    window = element(name, "frame")
    wait(lambda: window.get_state_set().contains(Atspi.StateType.ACTIVE),
         f"active Wayland window {name}")


def visible_buttons(name):
    return [node for node in desktop.desktop()
            if node.get_role_name() == "push button" and node.get_name() == name
            and node.get_state_set().contains(Atspi.StateType.SHOWING)]


def click_button(name):
    # Wayland does not expose global window coordinates. The maximized
    # window fills the virtual display, so coordinates are relative to it.
    def geometry():
        for button in visible_buttons(name):
            r = button.get_extents(Atspi.CoordType.WINDOW)
            # The existing tab has the same accessible name as the +.
            if r.width > 0 and (name != "New tab" or r.width < 50):
                return r
    rect = wait(geometry, name)
    x("mousemove", rect.x + rect.width // 2, rect.y + rect.height // 2)
    time.sleep(.2)
    x("click", 1)


def navigate(url):
    key("ctrl+l")
    entry = element("Address and search bar")
    wait(lambda: entry.get_state_set().contains(Atspi.StateType.FOCUSED), "address focus")
    x("type", "--clearmodifiers", "--delay", 20, url)
    wait(lambda: Atspi.Text.get_text(entry, 0, -1) == url, "address")
    key("Return")


def main():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), desktop.Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    desktop.app = app = subprocess.Popen([sys.argv[1], "--timing"],
                                         env=dict(os.environ, GDK_BACKEND="wayland"))
    try:
        frame("New tab")
        assert Atspi.Action.do_action(element("Maximize", "push button"), 0)
        element("Restore", "push button")
        wait(lambda: len(visible_buttons("Close tab")) == 1, "one tab")
        click_button("New tab")
        wait(lambda: len(visible_buttons("Close tab")) == 2, "two tabs after +")
        navigate(f"http://127.0.0.1:{server.server_port}/alpha")
        frame("Alpha")
        key("ctrl+comma")
        frame("Settings")
        navigate("bomby://settings/system")
        click_button("View details")
        element("Browser diagnostics", "dialog")
        element("Linux x86_64 · Wayland", "label")
        key("Escape")
        frame("Settings")
        key("ctrl+w")
        frame("Alpha")
        key("ctrl+shift+n")
        frame("New tab", private=True)
        key("ctrl+shift+w")
        frame("Alpha")
        key("ctrl+shift+w")
        assert app.wait(timeout=15) == 0
        print("PASS Wayland title bar, +, website, diagnostics and private window.")
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=10)
        server.shutdown()


if __name__ == "__main__":
    main()
