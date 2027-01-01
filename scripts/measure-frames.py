"""Real-window frames with forty notes and with two live pages, three rounds.

Usage: measure-frames.py <zephium-shell built by perf-report.sh>. Temporary profile only."""
import http.server, os, subprocess, sys, threading
from pathlib import Path
import runpy
memory = runpy.run_path(str(Path(__file__).with_name("check-app.py")))["memory"]
from measure_support import H, temporary_profile
import start_app

srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
with temporary_profile("zephium-frames-") as folder, (folder / "err").open("wb") as err:
    tmp = str(folder)
    env = dict(os.environ, TMPDIR=tmp, TEMP=tmp, TMP=tmp, ZEPHIUM_MEASURE_URL=f"http://127.0.0.1:{srv.server_port}/"); env.pop("ZEPHIUM_MODEL_ORIGIN", None)
    with subprocess.Popen(start_app.command(sys.argv[1], "--temporary", "--measure"), env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err) as app:
        dog = threading.Timer(300, app.kill); dog.start()
        def wait(*words):
            for raw in iter(app.stdout.readline, b""):
                t = raw.decode("utf-8", "replace").strip()
                if t.startswith("MEASURE"):
                    if any(t.startswith("MEASURE " + w) for w in words): return t
                    if not t.startswith(("MEASURE interactive", "MEASURE draws")): print("  ", t)
            raise SystemExit(f"app ended while waiting for {words}; exit {app.poll()}; " + Path(err.name).read_text(encoding="utf-8", errors="replace")[-1500:])
        def ask(step, *words):
            app.stdin.write((step + "\n").encode()); app.stdin.flush(); return wait(*(words or (step,)))
        def rss(): return memory(app) if os.name == "nt" else int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(app.pid)])) / 1024
        try:
            wait("ready"); print(f"start: {rss():.0f} MiB resident")
            for scene in ("cards", "pair"):
                print(ask(scene)); print(f"{scene}: {rss():.0f} MiB resident")
                for n in range(3):
                    for how in ("pan", "zoom"): print(f"{scene} {n+1}", ask(how))
            app.stdin.write(b"quit\n"); app.stdin.flush(); app.wait(timeout=30); print("exit", app.returncode)
        finally:
            if app.poll() is None:
                app.stdin.close()
                app.wait()
            dog.cancel()
