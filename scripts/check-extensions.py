#!/usr/bin/env python3
"""Interactive check for a human. Build the debug shell with check-app first."""
import http.server
import json
import os
from pathlib import Path
import secrets
import subprocess
import threading
import zipfile

from measure_support import temporary_profile
import start_app

ROOT = Path(__file__).resolve().parents[1]


def fixture(path):
    # Reuse the popup qualifier's public package identity in the throwaway store.
    manifest = json.loads((ROOT / "crates/zephium-webext-windows/fixtures/popup/manifest.json").read_text())
    manifest["action"]["default_title"] = "Access check"
    manifest.update(name="Access check", options_page="popup.html", optional_permissions=["privacy"],
                    host_permissions=["http://127.0.0.1/*"], content_scripts=[
                        dict(matches=["http://127.0.0.1/*"], js=["start.js"], run_at="document_start")])
    with zipfile.ZipFile(path, "x") as archive:
        archive.writestr("manifest.json", json.dumps(manifest))
        archive.writestr("start.js", """
document.addEventListener('DOMContentLoaded', () => {
  document.body.textContent = 'Content script ran before the page was ready.';
}, {once:true});
""")
        archive.writestr("popup.html", """<!doctype html>
<meta charset=utf-8><title>Access check</title>
<style>:root{color-scheme:light dark}body{font:menu;width:300px} button,input,p{margin:8px}</style>
<button id="ask">Request</button><button id="clear">Remove</button>
<input type="file"><p id="result">Ready</p><script src="popup.js"></script>""")
        archive.writestr("popup.js", """
const spec = {permissions: ['privacy']};
let count = 0;
const result = document.getElementById('result');
document.getElementById('ask').onclick = () => {
  result.textContent = 'Waiting';
  chrome.permissions.request(spec, async granted => {
    const reply = ++count;
    const known = await chrome.permissions.contains(spec);
    result.textContent = 'Reply ' + reply + ' · allowed ' + granted + ' · held ' + known;
  });
};
document.getElementById('clear').onclick = async () => {
  result.textContent = 'Removed ' + await chrome.permissions.remove(spec);
};
""")


class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        data = b"<!doctype html><title>Restore check</title><body>Content script missing.</body>"
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


def main():
    binary = ROOT / "target/debug" / ("zephium-shell.exe" if os.name == "nt" else "zephium-shell")
    with temporary_profile("z-ext-") as folder, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        token = secrets.token_hex(16)
        (folder / f"zephium-check-{token}").mkdir(mode=0o700)
        env = dict(os.environ, TMPDIR=f"{folder}/", TMP=str(folder), TEMP=str(folder),
                   ZEPHIUM_BUNDLE_CHECK=token)
        path = folder / "access.zip"
        fixture(path)
        print(f"Settings → Extensions → Choose a file → {path}", flush=True)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            command = start_app.command(binary, "--temporary", "--check-extensions")
            subprocess.run([*command, f"http://127.0.0.1:{server.server_port}/"], env=env, check=True)
            print("Restoring the same temporary workspace", flush=True)
            subprocess.run(command, env=env, check=True)
        finally:
            server.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
