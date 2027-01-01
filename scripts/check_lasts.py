#!/usr/bin/env python3
"""A development copy that is lived in: what was left is there after a restart
and in the next build, one copy is open at a time, and an older one changes
nothing. In a home that is made for it and thrown away.

    python3 scripts/check_lasts.py target/app/zephium-shell

The app needs the feature check-app. It can't be seen and can't reach the
keychain, so whatever passes here never asked for it.
"""
import contextlib
import hashlib
import http.server
import os
from pathlib import Path
import plistlib
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/release"))
import bundle
import start_app

LIMIT = 120
# A key no script can read, and what was locked with it, both in the page's own store.
PAGE = b"""<!doctype html><title>...</title><script>
const store = (mode, act) => new Promise((ok, no) => {
  const open = indexedDB.open('locked', 1);
  open.onupgradeneeded = () => open.result.createObjectStore('all');
  open.onerror = () => no(open.error);
  open.onsuccess = () => {
    const change = open.result.transaction('all', mode), asked = act(change.objectStore('all'));
    change.oncomplete = () => ok(asked.result);
    change.onabort = () => no(change.error);
  };
});
(async () => {
  const iv = new Uint8Array(12), had = document.cookie.includes('stays=yes');
  const kept = await store('readonly', all => all.get('one'));
  if (!kept && !had) {
    const key = await crypto.subtle.generateKey({name: 'AES-GCM', length: 256}, false, ['encrypt', 'decrypt']);
    const sealed = await crypto.subtle.encrypt({name: 'AES-GCM', iv}, key, new TextEncoder().encode('seeds'));
    await store('readwrite', all => all.put({key, sealed}, 'one'));
    document.cookie = 'stays=yes; max-age=86400';
    document.title = 'Locked away';
  } else if (kept && had) {
    const plain = await crypto.subtle.decrypt({name: 'AES-GCM', iv}, kept.key, kept.sealed);
    document.title = new TextDecoder().decode(plain) === 'seeds' ? 'Opened again' : 'Something else';
  } else {
    document.title = kept ? 'No cookie' : 'No key';
  }
})().catch(error => document.title = 'Failed: ' + error);
</script>"""


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def log_message(self, *_):
        pass


def build(binary, folder, number):
    """The same program as another build would be: another place, version and signature."""
    app = folder / f"build-{number}" / bundle.DEV_APP
    (app / "Contents/MacOS").mkdir(parents=True)
    about = plistlib.loads(bundle.info(bundle.version(), dev=True))
    # Never the identity the development app on this Mac has with the system.
    about.update(CFBundleIdentifier=about["CFBundleIdentifier"] + ".check", CFBundleVersion=str(number))
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps(about))
    exe = app / "Contents/MacOS" / bundle.EXE
    shutil.copy(binary, exe)
    subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", "--entitlements",
                    bundle.PACK / "Entitlements.plist", app], check=True, capture_output=True)
    told = subprocess.run(["codesign", "-dvvv", app], check=True, capture_output=True, text=True).stderr
    return exe, re.search(r"^CDHash=(\w+)", told, re.M)[1]


def start(exe, env, stage):
    command = start_app.command(exe, "--check-app", "--check-unseen")
    return subprocess.Popen(command, env=dict(env, ZEPHIUM_CHECK_STAGE=stage), text=True,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def says(app):
    try:
        return app.communicate(timeout=LIMIT)[0]
    except subprocess.TimeoutExpired:
        app.kill()
        return app.communicate()[0] + "FAIL timeout\n"


@contextlib.contextmanager
def small_disk(folder):
    """One with less room than a copy has to leave. It shows nowhere."""
    image, place = folder / "small.dmg", folder / "small"
    subprocess.run(["hdiutil", "create", "-quiet", "-size", "1g", "-fs", "APFS", "-volname", "zl", image], check=True)
    subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", "-owners", "on", "-mountpoint", place, image],
                   check=True)
    try:
        yield place
    finally:
        subprocess.run(["hdiutil", "detach", "-quiet", "-force", place], check=True)


def databases(root):
    return [root / "meta.sqlite", *root.glob("profile-*.sqlite"), *root.glob("product/product-*.sqlite")]


def main():
    if sys.platform != "darwin" or len(sys.argv) != 2:
        raise SystemExit(__doc__)
    binary = Path(sys.argv[1]).resolve(strict=True)
    failed = []

    def record(label, good, said=""):
        print("PASS" if good else "FAIL", label, flush=True)
        if not good:
            failed.append(label)
            print("".join(f"    {line[:300]}\n" for line in said.splitlines()[-40:]), end="")

    with tempfile.TemporaryDirectory(prefix="zl-", dir="/private/tmp", ignore_cleanup_errors=True) as temp, \
            http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site) as site:
        folder = Path(temp)
        home, out = folder / "home", folder / "out"
        for made in (home / "Library/Application Support", out):
            made.mkdir(parents=True)
        threading.Thread(target=site.serve_forever, daemon=True).start()
        env = {name: value for name, value in os.environ.items() if not name.startswith("ZEPHIUM_")}
        env.update(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=f"{folder}/", ZEPHIUM_CHECK_ONLY="lasts",
                   ZEPHIUM_CHECK_PORT=str(site.server_port), ZEPHIUM_CHECK_OUT=str(out), **bundle.LOCAL)
        (one, first), (two, second) = (build(binary, folder, n) for n in (1, 2))
        record("another signature", first != second)
        root = home / "Library/Application Support/app.zephium.two-dev"

        said = says(start(one, env, "first"))
        record("first start", "PASS journey complete" in said, said)
        with contextlib.closing(sqlite3.connect(next(root.glob("profile-*.sqlite")))) as db:
            kept = db.execute("SELECT count(*) FROM bookmarks WHERE title='Allotment'").fetchone()
        record("bookmark kept", kept == (1,))
        key = root / "page-key"
        record("page key only ours", key.stat().st_mode & 0o777 == 0o600 and key.stat().st_size == 16)

        said = says(start(two, env, "again"))
        record("the next build goes on", "PASS journey complete" in said, said)

        with start(one, env, "open") as app:
            for line in app.stdout:
                if line.startswith("SEEN open"):
                    break
            said = says(start(two, env, "again"))
            record("another copy is refused beside it", "Another copy of Zephium is open" in said, said)
            (out / "end").touch()
            said = says(app)
        record("the open one went on", "PASS journey complete" in said, said)

        # A profile the list doesn't name, older than this build: the app sees
        # that there is an upgrade, and never opens it.
        known = next(root.glob("profile-*.sqlite"))
        older = known.with_name(f"{known.stem[:-1]}{'0' if known.stem[-1] != '0' else '1'}.sqlite")
        with contextlib.closing(sqlite3.connect(older)) as db:
            db.executescript("CREATE TABLE t(v); PRAGMA user_version=1")
        with small_disk(folder) as disk:
            full = disk / "home"
            shutil.copytree(home, full, symlinks=True)
            said = says(start(two, dict(env, HOME=str(full), CFFIXED_USER_HOME=str(full)), "again"))
            record("no room for a copy is said", "No room for a copy of the older database." in said, said)
            record("and all is there", "PASS journey complete" in said, said)
            there = full / root.relative_to(home)
            record("without half a copy", not (there / "before-upgrade").exists())
        said = says(start(two, env, "again"))
        copies = [databases(copy) for copy in root.glob("before-upgrade/*")]
        record("an upgrade keeps a copy", "PASS journey complete" in said and
               [len(copy) for copy in copies] == [len(databases(root))], said)
        older.unlink()

        with contextlib.closing(sqlite3.connect(next(root.glob("product/product-*.sqlite")))) as db:
            db.execute("PRAGMA user_version=10000")
        before = {path: hashlib.sha256(path.read_bytes()).digest() for path in databases(root)}
        said = says(start(one, env, "again"))
        record("an older copy says so", "A newer copy of Zephium was here last" in said, said)
        record("and changes nothing",
               before == {path: hashlib.sha256(path.read_bytes()).digest() for path in databases(root)})
        site.shutdown()
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
