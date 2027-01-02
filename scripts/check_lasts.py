#!/usr/bin/env python3
"""A development copy that is lived in: what was left is there after a restart
and in the next build, one copy is open at a time, and an older one changes
nothing. In a home that is made for it and thrown away.

    python3 scripts/check_lasts.py target/app/zephium-shell [BEFORE]

BEFORE is a build from before this check, with its stage "before": what it
leaves is there for this one too. Both need the feature check-app. The app can't be seen and can't reach the
keychain, so whatever passes here never asked for it.
"""
import contextlib
import hashlib
import http.server
import os
from pathlib import Path
import plistlib
import re
import secrets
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
# A key no script can read, and what was locked with it, both in the page's own
# store. The browser engine writes a cookie out a moment later, so it says that it is done then.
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
    await new Promise(ok => setTimeout(ok, 3000));
    document.title = 'Locked away';
  } else if (kept && had) {
    const plain = await crypto.subtle.decrypt({name: 'AES-GCM', iv}, kept.key, kept.sealed);
    document.title = new TextDecoder().decode(plain) === 'seeds' ? 'Opened again' : 'Something else';
  } else {
    document.title = kept ? 'No cookie' : 'No key';
  }
})().catch(error => document.title = 'Failed: ' + error);
</script>"""


# One without a key of its own.
PLAIN = b"""<!doctype html><title>...</title><script>
const [had, kept] = [document.cookie.includes('plain=yes'), localStorage.getItem('plain')];
document.cookie = 'plain=yes; max-age=86400';
localStorage.setItem('plain', 'seeds');
const says = had && kept === 'seeds' ? 'Opened again' : had || kept ? 'Only half' : 'Locked away';
setTimeout(() => document.title = says, 3000);
</script>"""


class Server(http.server.ThreadingHTTPServer):
    def handle_error(self, *_):
        """An app that quits leaves in the middle of a sentence."""


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(PLAIN if self.path.startswith("/plain") else PAGE, "text/html")

    def do_POST(self):
        # Only the build from before searches, and a recording answers it.
        if self.path != "/v1/search":
            return self.send_error(400)
        self.rfile.read(min(int(self.headers.get("Content-Length", "0")), 8192))
        self.answer((ROOT / "crates/zephium-search/tests/fixtures/shopping.sse").read_bytes(),
                    "text/event-stream")

    def answer(self, data, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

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


def later(root):
    """A profile the list doesn't name, older than any build: the app sees
    that there is an upgrade, and never opens it."""
    known = next(root.glob("profile-*.sqlite"))
    path = known.with_name(f"{known.stem[:-1]}{'0' if known.stem[-1] != '0' else '1'}.sqlite")
    with contextlib.closing(sqlite3.connect(path)) as db:
        db.executescript("CREATE TABLE t(v); PRAGMA user_version=1")
    return path


def rows(path, query):
    with contextlib.closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        return db.execute(query).fetchall()


# Made up: what somebody had who saved a password, answered with a key of
# their own and was signed in. Nothing here opens any of it.
SAVED = {
    "account.cache": '{"origin":"https://api.zephium.app","profile":null,"billing":null,"usage":null}',
    "work.answer-model": ":own/anthropic/claude-made-up",
}


def save(root):
    profile = next(root.glob("profile-*.sqlite")).stem.removeprefix("profile-")
    sealed = root / "passwords" / f"{profile}.sealed"
    sealed.parent.mkdir(exist_ok=True)
    sealed.write_bytes(b"ZEPHPW01" + secrets.token_bytes(300))
    with contextlib.closing(sqlite3.connect(root / "meta.sqlite")) as db, db:
        db.executemany("INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)", SAVED.items())


def saved(root):
    kept = dict(rows(root / "meta.sqlite", "SELECT key,value FROM settings"))
    return [path.read_bytes() for path in root.glob("passwords/*")] + [kept.get(key) for key in SAVED]


def main():
    if sys.platform != "darwin" or len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    binary, *older = [Path(word).resolve(strict=True) for word in sys.argv[1:]]
    failed = []

    def record(label, good, said=""):
        print("PASS" if good else "FAIL", label, flush=True)
        if not good:
            failed.append(label)
            print("".join(f"    {line[:300]}\n" for line in said.splitlines()[-40:]), end="")

    with tempfile.TemporaryDirectory(prefix="zl-", dir="/private/tmp", ignore_cleanup_errors=True) as temp, \
            Server(("127.0.0.1", 0), Site) as site:
        folder = Path(temp)
        home, out = folder / "home", folder / "out"
        before = folder / "before"
        for made in (home / "Library/Application Support", before / "Library/Application Support", out):
            made.mkdir(parents=True)
        threading.Thread(target=site.serve_forever, daemon=True).start()
        env = {name: value for name, value in os.environ.items() if not name.startswith("ZEPHIUM_")}
        env.update(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=f"{folder}/", ZEPHIUM_CHECK_ONLY="lasts",
                   ZEPHIUM_CHECK_ADDRESS=secrets.token_hex(16),
                   ZEPHIUM_CHECK_PORT=str(site.server_port), ZEPHIUM_CHECK_OUT=str(out), **bundle.LOCAL)
        (one, first), (two, second) = (build(binary, folder, n) for n in (1, 2))
        record("another signature", first != second)
        def at(home, **more):
            return dict(env, HOME=str(home), CFFIXED_USER_HOME=str(home), **more)

        root = home / "Library/Application Support/app.zephium.two-dev"

        if older:
            # Its search is answered here; this build takes the local service only.
            exe, _ = build(older[0], folder, 0)
            here = f"http://127.0.0.1:{site.server_port}"
            said = says(start(exe, at(before, ZEPHIUM_SEARCH_ORIGIN=here), "before"))
            record("the build before leaves its things", "PASS journey complete" in said, said)
            if failed:
                return 1
            old = before / root.relative_to(home)
            save(old)
            had, decoy = saved(old), later(old)
            had_databases = len(databases(old))
            said = says(start(one, at(before), "older"))
            record("they are there for this one", "PASS journey complete" in said, said)
            record("its passwords, keys and account stay as they are", len(had) == 3 and saved(old) == had)
            copies = list(old.glob("before-upgrade/*"))
            good = len(copies) == 1 and len(databases(copies[0])) == had_databases
            good = good and all(rows(path, "PRAGMA integrity_check") == [("ok",)] for path in databases(copies[0]))
            good = good and any(rows(path, "SELECT 1 FROM bookmarks WHERE title='Allotment'")
                                for path in copies[0].glob("profile-*.sqlite") if path.name != decoy.name)
            good = good and any(rows(path, "SELECT 1 FROM cards WHERE json_type(kind,'$.Search') IS NOT NULL")
                                for path in copies[0].glob("product/*.sqlite"))
            record("and a copy of them opens", good)

        said = says(start(one, env, "first"))
        record("first start", "PASS journey complete" in said, said)
        if failed:
            return 1
        kept = rows(next(root.glob("profile-*.sqlite")), "SELECT count(*) FROM bookmarks WHERE title='Allotment'")
        record("bookmark kept", kept == [(1,)])
        key = root / "page-key"
        record("page key only ours", key.stat().st_mode & 0o777 == 0o600 and key.stat().st_size == 16)

        said = says(start(two, env, "again"))
        record("the next build goes on", "PASS journey complete" in said, said)

        lost = folder / "lost"
        shutil.copytree(home, lost, symlinks=True)
        (lost / root.relative_to(home) / "page-key").write_bytes(secrets.token_bytes(16))
        said = says(start(two, at(lost), "lost"))
        record("a page whose key can't be opened goes on", "PASS journey complete" in said, said)

        with start(one, env, "open") as app:
            for line in app.stdout:
                if line.startswith("SEEN open"):
                    break
            said = says(start(two, env, "again"))
            record("another copy is refused beside it", "Another copy of Zephium is open" in said, said)
            (out / "end").touch()
            said = says(app)
        record("the open one went on", "PASS journey complete" in said, said)

        older_one = later(root)
        with small_disk(folder) as disk:
            full = disk / "home"
            shutil.copytree(home, full, symlinks=True)
            said = says(start(two, at(full), "again"))
            record("no room for a copy is said", "No room for a copy of the older database." in said, said)
            record("and all is there", "PASS journey complete" in said, said)
            there = full / root.relative_to(home)
            record("without half a copy", not (there / "before-upgrade").exists())
        said = says(start(two, env, "again"))
        copies = [databases(copy) for copy in root.glob("before-upgrade/*")]
        record("an upgrade keeps a copy", "PASS journey complete" in said and
               [len(copy) for copy in copies] == [len(databases(root))], said)
        older_one.unlink()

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
