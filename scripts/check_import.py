"""One bookmark and a damaged history, entirely under the check's temporary home."""
from contextlib import closing
import json
import os
import sqlite3
import time

URL = "https://field-notes.example/"


def prepare(home):
    root = "Local/Google/Chrome/User Data" if os.name == "nt" else "Library/Application Support/Google/Chrome"
    profile = home / root / "Default"
    profile.mkdir(parents=True)
    (profile.parent / "Local State").write_text(json.dumps({
        "profile": {"info_cache": {"Default": {"name": "Personal"}}},
    }), encoding="utf-8")
    mark = {"type": "url", "name": "Field notes", "url": URL}
    (profile / "Bookmarks").write_text(json.dumps({
        "roots": {"bookmark_bar": {"name": "Bookmarks bar", "type": "folder", "children": [mark]}},
        "version": 1,
    }), encoding="utf-8")
    history = profile / "History"
    with closing(sqlite3.connect(history)) as db, db:
        db.execute("CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT)")
        db.execute("INSERT INTO urls VALUES(1, ?, 'Field notes')", (URL,))
    return history


def repair(history):
    # The retry must not need to read the bookmarks again.
    history.with_name("Bookmarks").rename(history.with_name("Bookmarks.first"))
    with closing(sqlite3.connect(history)) as db, db:
        db.execute("CREATE TABLE visits(url INTEGER, visit_time INTEGER)")
        db.execute("INSERT INTO visits VALUES(1, ?)", ((int(time.time()) + 11644473600) * 1000000,))
