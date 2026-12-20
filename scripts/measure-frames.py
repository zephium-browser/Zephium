"""Real-window frames with forty notes and with two live pages, three rounds.

Usage: measure-frames.py <zephium-shell built by perf-report.sh>. Temporary profile only."""
import http.server, os, subprocess, sys, tempfile, threading
body = "".join(f"<h2>Part {i}</h2><p>{'A quiet line about walking along the coast in March. ' * 12}</p>" for i in range(60))
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        d = f"<!doctype html><title>Page {self.path}</title><body style='font:17px sans-serif;max-width:70ch;margin:3em auto'>{body}".encode()
        self.send_response(200); self.send_header("content-type", "text/html; charset=utf-8"); self.send_header("content-length", str(len(d))); self.end_headers(); self.wfile.write(d)
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
tmp = tempfile.mkdtemp(prefix="zephium-frames-")
env = dict(os.environ, TMPDIR=tmp, TEMP=tmp, TMP=tmp, ZEPHIUM_MEASURE_URL=f"http://127.0.0.1:{srv.server_port}/"); env.pop("ZEPHIUM_MODEL_ORIGIN", None)
err = open(os.path.join(tmp, "err"), "wb")
app = subprocess.Popen([sys.argv[1], "--temporary", "--measure"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err)
dog = threading.Timer(300, app.kill); dog.start()
def wait(*words):
    for raw in iter(app.stdout.readline, b""):
        t = raw.decode("utf-8", "replace").strip()
        if t.startswith("MEASURE"):
            if any(t.startswith("MEASURE " + w) for w in words): return t
            if not t.startswith(("MEASURE interactive", "MEASURE draws")): print("  ", t)
    raise SystemExit(f"app ended while waiting for {words}; exit {app.poll()}; " + open(err.name, errors="replace").read()[-1500:])
def ask(step, *words):
    app.stdin.write((step + "\n").encode()); app.stdin.flush(); return wait(*(words or (step,)))
def rss(): return 0 if os.name == "nt" else int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(app.pid)])) / 1024
wait("ready"); print(f"start: {rss():.0f} MiB resident")
for scene in ("cards", "pair"):
    print(ask(scene)); print(f"{scene}: {rss():.0f} MiB resident")
    for n in range(3):
        for how in ("pan", "zoom"): print(f"{scene} {n+1}", ask(how))
app.stdin.write(b"quit\n"); app.stdin.flush(); app.wait(timeout=30); dog.cancel(); print("exit", app.returncode)
