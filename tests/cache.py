"""Measure repeat loads and check persistent site storage on a loopback-only origin."""
import collections
import http.server
import json
import subprocess
import sys
import threading
import time
from urllib.parse import urlparse, parse_qs

hits = collections.Counter()
results = []
ready = threading.Event()


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        req = urlparse(self.path)
        hits[req.path] += 1
        self.send_response(200)
        if req.path == '/slow.js':
            # Make a cache miss observable without relying on Internet traffic.
            time.sleep(.25)
            self.send_header("Content-Type", "application/javascript")
            self.send_header("Cache-Control", "public, max-age=3600")
            self.end_headers()
            self.wfile.write(b"window.scriptLoaded = true;" + b" " * 65536)
            return
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if req.path == '/record':
            results.append(json.loads(parse_qs(req.query)['metrics'][0]))
            ready.set()
        elif req.path == '/visit':
            self.wfile.write(b"""<!doctype html><title>Cache test</title>
            <script src="/slow.js"></script><script>
            window.addEventListener("load", async () => {
                let metrics = {loaded: window.scriptLoaded, ms: Math.round(performance.now()),
                    stored: localStorage.getItem('demo') === 'ok',
                    cookie: document.cookie.includes('fixture=ok')};
                localStorage.setItem('demo','ok');
                document.cookie = 'fixture=ok; Max-Age=120; SameSite=Lax; Path=/';
                await fetch('/record?metrics=' + encodeURIComponent(JSON.stringify(metrics)));
                if (location.search === '?1') location.href = '/visit?2';
            });</script>""")


def run(binary, first, count):
    ready.clear()
    url = f"http://127.0.0.1:{server.server_port}/visit?{first}"
    p = subprocess.Popen([binary, "--timing", url])
    try:
        until = time.monotonic() + 35
        while len(results) < count:
            assert p.poll() is None, f"Browser exited with {p.returncode}"
            assert time.monotonic() < until, f"No response for visit {count} ({hits}, {results})"
            ready.wait(.1)
            ready.clear()
        # Allow outstanding cache and storage writes to be flushed.
        time.sleep(1)
        window = subprocess.check_output(
            ["xdotool", "search", "--all", "--onlyvisible", "--pid", str(p.pid),
             "--name", "Bomby"], text=True).splitlines()[0]
        subprocess.run(["xdotool", "windowfocus", "--sync", window, "key", "ctrl+shift+w"], check=True)
        assert p.wait(timeout=12) == 0
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=10)


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
try:
    run(sys.argv[1], 1, 2)
    run(sys.argv[1], 3, 3)
    print("Loopback visits (cold, warm, restart)", results, "Script requests", hits['/slow.js'])
    assert all(v.get('loaded') for v in results)
    assert [v['stored'] for v in results] == [False, True, True]
    assert [v['cookie'] for v in results] == [False, True, True]
    assert hits['/slow.js'] == 1, "Expected HTTP cache reuse across a restart"
finally:
    server.shutdown()
