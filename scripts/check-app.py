"""Supervise just this throwaway shell. No desktop automation or screen capture."""
import ctypes
from contextlib import contextmanager, nullcontext
import datetime
import http.server
import json
import os
from pathlib import Path
import re
import secrets
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

# Other scripts run this file by its path, without its folder to import from.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_cost
import check_outside
import check_sessions
import check_windows
import check_quit
import start_app
from check_documents import private

ROOT = Path(__file__).resolve().parents[1]
SITE = b"""<!doctype html><meta charset=utf-8><title>Field notes</title>
<style>
body{background:#e5efeb;color:#153a34;font:20px system-ui;margin:0}
main{padding:48px; background:#174c42;color:white;min-height:220px}
h1{font:64px Georgia;margin:30px 0 16px}
a,button{position:absolute;left:40px;width:230px;height:48px;background:white;
color:#174c42;border:0;border-radius:8px;font:18px/48px system-ui;text-align:center}
</style><main><small>FIELD NOTES &nbsp; / &nbsp; ISSUE 08</small>
<h1>Along the coast</h1>Photographs and observations from a summer walk.</main>
<a style="top:200px" href="/link" target="_blank">Read the journal</a>
<button style="top:260px" onclick="window.open('/window')">Open the map</button>
<button style="top:320px" onclick="document.title=confirm('Keep this walk?')?'Kept':'Discarded'">Keep walk</button>
<button style="top:380px" onclick="document.title=prompt('Name this walk','Cliffs')??'Skipped'">Name walk</button>"""


def paper():
    """The least a reader takes for a document, one line of it for each mile."""
    lines = b"".join(b"(Mile %d, and then the coast.) Tj T* " % n for n in range(1, 13))
    words = b"BT /F 14 Tf 60 720 Td 40 TL " + lines + b"ET"
    parts = (b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
             b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>",
             b"<</Length %d>>stream\n%s\nendstream" % (len(words), words),
             b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>")
    data, at = b"%PDF-1.4\n", []
    for n, part in enumerate(parts, 1):
        at.append(len(data))
        data += b"%d 0 obj%s endobj\n" % (n, part)
    table = b"".join(b"%010d 00000 n \n" % n for n in at)
    return data + b"xref\n0 6\n0000000000 65535 f \n%strailer<</Size 6/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % (table, len(data))


def picture(wide, high):
    """A PNG with a shade across it."""
    def part(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes(v for x in range(wide) for v in (40 + x // 4, 90 + y // 3, 160))
                    for y in range(high))
    return (b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0))
            + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))


# Only fake values. The browser reports fixed outcomes, never form contents.
def sign_in(title, user="ana", secret="", *, split=False, same=False):
    name = "" if split else f'<input id="who" autocomplete="username" value="{user}">'
    return f"""<!doctype html><title>{title}</title>
    <style>input,button{{position:absolute;left:40px;width:210px;height:40px}}
    #who{{top:60px}} #field{{top:120px}} button{{top:200px}}</style>
    <main><h1>Member area</h1><form action="/try" method="post">
    {name}<input id="field" type="password" name="check" autocomplete="current-password">
    <button>Continue</button></form>
    <button style="top:260px" onclick="field.value='incorrect';field.focus()">Try another</button>
    </main><script>
    const field = document.getElementById('field');
    field.value = '{secret}';
    field.oninput = () => {{
      const who = document.getElementById('who');
      document.title = who?.value === 'ana' && field.value.length > 0 ? 'Filled' : 'Unexpected';
    }};
    if ({int(same)}) field.form.onsubmit = event => {{
      event.preventDefault();
      if (field.value === '{secret}') {{
        field.form.remove();
        document.title = 'Member home';
      }}
    }};
    </script>""".encode()


MEMBER = b"""<!doctype html><title>Welcome</title>
<button style="position:absolute;top:200px;left:40px;width:210px;height:40px"
onclick="location.href='/workflow'">Sign out</button>"""
NAME = b"""<!doctype html><title>Account name</title>
<form action="/next" method="post">
<input id="who" autocomplete="username" value="bea">
<button style="position:absolute;top:200px;left:40px;width:210px;height:40px">Next</button></form>"""


def recording():
    """One quiet second, as a page carries it inside itself."""
    import base64
    import io
    import math
    import wave
    sound = io.BytesIO()
    with wave.open(sound, "wb") as track:
        track.setparams((1, 1, 8000, 0, "NONE", ""))
        track.writeframes(bytes(round(128 + 7 * math.sin(n * math.pi * 440 / 8000)) for n in range(8000)))
    return base64.b64encode(sound.getvalue())


def asks(kind):
    """A page that asks about its cookies, or only looks as if it did. What is
    pressed there is its title."""
    button = '<button onclick="document.title=this.textContent">{}</button>'.format
    yes, no = button("Accept all"), button("Reject all")
    about = "<p>We use cookies for statistics and advertising.</p>"
    notice = '<div class="fixture-consent-7" style="position:fixed;bottom:0;background:#ddd;padding:24px">{}</div>'.format
    decline = button("Accept") + button("Decline")
    box = '<div {} style="position:fixed;top:20%;background:#ddd;padding:24px">{}</div>'.format
    frame = '<iframe src="/asks/{}" style="width:600px;height:300px;position:fixed;top:0"></iframe>'.format
    # Called by no name; it only floats over the page.
    improve = box('class="x1a"', "<h2>Help us improve</h2><p>We use cookies to measure ads.</p>" + yes + button("Only necessary"))
    baking = "<h2>Cookie baking on Friday</h2><p>Ann invites you and 4 others.</p>"
    held = '<style>html,body{overflow:hidden}</style><div id="onetrust-consent-sdk"><p>We use cookies.</p>' + yes + "</div>"
    body = {
        "plain": notice(about + yes + no),
        "late": "<script>setTimeout(() => document.body.insertAdjacentHTML('beforeend', " +
                json.dumps(notice(about + yes + no)).replace("</", "<\\/") + "), 1200)</script>",
        "pay": notice(about + "<p>Or read without ads for 4.99 € a month.</p>" + yes + no),
        "settings": notice(about + yes + button("Settings")),
        "form": notice(about + '<input type="email">' + yes + no),
        "other": '<div role="dialog" style="position:fixed;top:0">Delete this file?' + yes + no + "</div>",
        "unnamed": box('role="dialog"', "<p>We and our 12 partners store cookies on your device.</p>" + yes + no),
        "floating": improve,
        "holding": "<style>html,body{overflow:hidden}</style>" + improve,
        "product": frame("cmp/product"),
        "cmp/product": "<script>const price = '$1', words = 'subscribe';</script>" + about
                       + button("I do not agree").replace("<button", '<button class="message-button sp_choice_type_13"') + button("I agree"),
        "terms": frame("cmp/terms"),
        "cmp/terms": "<p>Our terms have changed. We use cookies.</p>" + button("I do not agree") + button("I agree"),
        "invited": box('role="dialog" aria-label="Cookie baking on Friday"', baking + decline),
        "order": box('role="dialog" class="cookie-order"',
                     "<p>Order 1204: 200 personalised cookies. Tracking number 88.</p>" + decline),
        "friend": '<div class="page has-cookie-consent">' + box('role="dialog"', "<p>Ann wants to be your friend.</p>" + decline)
                  + f'<footer>{about}</footer></div>',
        "mail": frame("message/invited"),
        "message/invited": baking + about + yes + no,
        "framed": frame("consent/plain"),
        "consent/plain": about + yes + no,
        "held": held,
        # The page put it away itself, and a menu of its own holds the page.
        "menu": '<style>html,body{overflow:hidden}</style><div class="fixture-consent-7" style="display:none">We use cookies.</div>'
                '<div class="cmp-banner cmp-menu" style="display:none">Menu</div>',
        "app": '<style>html,body{overflow:hidden;height:100%}main{height:100%!important}</style>'
               '<div id="onetrust-consent-sdk">We use cookies.</div>',
    }.get(kind, "")
    return f'<title>nothing</title><main style="height:3000px"><h1>Coastal path</h1></main>{body}'.encode()


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def leaves(self):
        """Waits until the one who asked goes away."""
        self.connection.settimeout(60)
        try:
            self.connection.recv(1)
        except OSError:
            pass
        self.close_connection = True

    def html(self, data, kind="text/html; charset=utf-8"):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'self'"
        if self.path == "/a7-iii":
            policy += "; connect-src 'self'"
        if self.path in ("/garden", "/pond"):
            policy += "; img-src 'self'"
        if self.path == "/services":
            policy += "; media-src data:"
        if self.path.startswith("/asks/"):
            policy += "; frame-src 'self'"
        if self.path == "/workflow" and getattr(self.server, "slow_journal", False):
            policy += "; frame-src 'self'"
        self.send_header("Content-Security-Policy", policy)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if self.path == "/a7-iii" and length == 0 and hasattr(self.server, "agent_tick"):
            self.server.agent_tick.touch()
            try:
                change = (self.server.agent_tick.parent / "outside-changes").read_bytes()
            except OSError:
                change = b""
            return self.html(change)
        if self.path == "/next" and length == 0:
            return self.html(sign_in("Password only", secret="fixture-one", split=True))
        if self.path == "/try" and 0 < length <= 128:
            if self.rfile.read(length) in (b"check=fixture-one", b"check=fixture-two"):
                return self.html(MEMBER)
            return self.html(sign_in("Try again", secret="fixture-one"))
        if self.path != "/v1/search" or not 0 < length <= 8192:
            self.send_error(400)
            return
        self.rfile.read(length)
        data = (ROOT / "crates/zephium-search/examples/recordings/everything.sse").read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/locked":
            # Opens for nobody, and has nothing to say to who leaves again.
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="Fixture"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if self.path == "/paper.pdf":
            data = paper()
            self.send_response(200)
            self.send_header("Content-Type", "application/pdf")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        if self.path in ("/quit/loading/0", "/never"):
            if self.path == "/never":
                # It is asked, and says nothing.
                return self.leaves()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", "65536")
            self.end_headers()
            self.wfile.write(b"<title>Still loading</title><p>Walking map</p>" + b" " * 4096)
            self.wfile.flush()
            return self.leaves()
        if self.path.startswith("/asks/"):
            return self.html(asks(self.path.removeprefix("/asks/")))
        if re.fullmatch(r"/quit/(one|twelve)/[0-9]{1,2}", self.path):
            return self.html(b"<title>Walking map</title><main>Coastal path</main>")
        title = {"/link": "Coastal journal", "/window": "Walking map"}.get(self.path)
        # Signing out leads to the form at the one address that readers and
        # recorders may look at here.
        left = self.path == "/workflow" and self.headers.get("Referer", "").endswith("/try")
        if self.path == "/watch":
            cost = 849 if getattr(self.server, "camera_seen", False) else 949
            self.server.camera_seen = True
            data = (f'<title>Camera · ${cost}</title><main style="background:#174c42;color:white;padding:48px;min-height:100vh;font:20px system-ui">'
                    f'<h1>Camera</h1><p>${cost}</p></main>').encode()
        elif self.path == "/signin" or left:
            data = sign_in("Sign in", user="")
        elif self.path == "/change":
            data = sign_in("New password", secret="fixture-two")
        elif self.path in ("/same", "/again"):
            data = sign_in("Member form", "cam" if self.path == "/same" else "dan", "fixture-one", same=True)
        elif self.path == "/name":
            data = NAME
        elif title:
            data = SITE.split(b"<a ")[0].replace(b"Field notes", title.encode()).replace(
                b"Along the coast", title.encode())
        elif self.path in ("/a7c-ii", "/a7-iii") and "Cookie" not in self.headers:
            body = ("A7C II | price: 2199 USD | resolution: 33 MP" if self.path == "/a7c-ii"
                    else "A7 III | price: 1499 USD | resolution: 24 MP")
            name = body.split(" |")[0]
            # Live captures verify the same green as Field notes. Leave enough
            # room to move away from the cited passage before clicking it.
            style = ""
            if os.getenv("ZEPHIUM_CHECK_ONLY", "talk") in ("talk", "voice"):
                style = ' style="background:#174c42;color:white;padding:48px;min-height:250vh;font:20px system-ui"'
            # Bold right before a comma: the reader sets a space between them.
            told = re.sub(r"(\d+ MP)", r"<b>\1</b>, <i>body</i> only", body)
            data = (f'<title>{name} body</title><main{style}><p>product: {told}</p><label>'
                    '<input type="checkbox" aria-label="Compare body">Compare body</label></main>').encode()
            if self.path == "/a7-iii" and hasattr(self.server, "agent_tick"):
                data += b"""<script>
                let ticks = 0;
                const timer = setInterval(() => {
                    if (++ticks >= 480) clearInterval(timer);
                    fetch("/a7-iii", {method: "POST", credentials: "omit"}).then(r => r.text()).then(what => {
                        if (what === "control")
                            document.querySelector("input").setAttribute("aria-label", "Order body");
                        if (what === "address" && location.pathname === "/a7-iii")
                            history.pushState({}, "", "/a7-iii/order");
                    });
                }, 250);
                </script>"""
        elif self.path == "/results":
            data = b"""<!doctype html><title>Lume</title><main>
            <article><h2><a href="https://lume.example.org/">Lume</a></h2>
            <p>Lume is a guide to walking and photographing the coast.</p>
            <a href="https://lume.example.org/walks">Walks</a></article>
            <article><h2><a href="https://journal.example.org/">A walk with Lume</a></h2>
            <p>Photographs and observations from a summer walk.</p></article></main>"""
        elif self.path == "/workflow":
            data = SITE.split(b"<h1>")[0] + b"""
            <h1 id="walks" style="position:absolute;left:40px;top:80px;margin:0;
            width:360px;height:60px;font-size:32px">Coastal walks</h1></main>
            <a style="top:260px" href="/journal.txt" download>Save journal</a>"""
            if getattr(self.server, "slow_journal", False):
                # Let the page finish loading before the attachment asks to be saved.
                data += b"""<script>
                onload = () => setTimeout(() => {
                    const file = document.createElement('iframe');
                    file.src = '/journal.txt';
                    document.body.append(file);
                }, 350);
                </script>"""
        elif self.path == "/services":
            data = SITE.split(b"<a ")[0] + b"""
            <button id="listen" style="top:230px" onclick="sample.play().catch(e => document.title = e.name)">Play recording</button>
            <aside id="banner" style="padding:24px 48px;background:white">Weekly bulletin</aside>
            <audio id="sample" loop src="data:audio/wav;base64,""" + recording() + b""""></audio>"""
        elif self.path.split("?")[0] == "/words":
            # The page itself says which of its words is selected.
            data = b"<!doctype html><title>Words</title><style>p{margin:0;padding:24px}</style>" + b"".join(
                b"<p data-n='%d'>Mile %d, and then the coast.</p>" % (n, n) for n in range(1, 13)) + b"""<script>
                document.onselectionchange = () => {
                    const at = getSelection();
                    const mile = at.rangeCount && !at.isCollapsed && at.anchorNode.parentElement.dataset.n;
                    if (mile) document.title = `Mile ${mile} ${at}`;
                };
                </script>"""
        elif self.path == "/long":
            # Tall enough to scroll, with the place written down its side.
            data = (SITE.split(b"<a ")[0].replace(b"Field notes", b"Long walk")
                    + b"".join(b"<p style='height:68px;margin:0;padding:32px 48px 0;"
                               b"background:%s;color:white'>Mile %d</p>"
                               % ((b"#174c42", b"#2c6a5d")[n % 2], n) for n in range(1, 41)))
        elif self.path == "/playing":
            # Moves without end. Scrolling makes it say how evenly it did.
            data = b"""<!doctype html><title>Playing</title><style>
            body{margin:0;height:300vh;background:#174c42}
            canvas{position:fixed;inset:0;width:100vw;height:100vh}</style><canvas></canvas><script>
            const view = document.querySelector('canvas'), draw = view.getContext('2d');
            let last = 0, gaps = [];
            const step = now => {
                if (last) gaps.push(now - last);
                last = now;
                if (view.width != innerWidth) view.width = innerWidth;
                if (view.height != innerHeight) view.height = innerHeight;
                draw.clearRect(0, 0, view.width, view.height);
                draw.fillStyle = '#2c6a5d';
                for (let n = 0; n < 24; n++) {
                    const x = (now / 4 + n * 173) % (view.width + 120) - 120;
                    draw.fillRect(x, n * 61 % view.height, 120, 36);
                }
                requestAnimationFrame(step);
            };
            requestAnimationFrame(step);
            onscroll = () => {
                if (gaps.length < 20) return;
                gaps.sort((a, b) => a - b);
                const at = part => gaps[Math.min(gaps.length - 1, Math.floor(gaps.length * part))].toFixed(1);
                document.title = `${gaps.length} frames, median ${at(.5)} p95 ${at(.95)} worst ${at(1)} ms`;
                gaps = [];
            };
            </script>"""
        elif self.path.startswith("/late"):
            # Loads at once and stands white until its script has drawn it.
            data = (b"<!doctype html><title>Late</title><body style='margin:0'><script>"
                    b"setTimeout(() => document.body.innerHTML = `<h1 style='margin:0;"
                    b"padding:48px;height:60vh;background:#174c42;color:white'>Arrived"
                    b" late</h1>`, 3000);</script>")
        elif self.path == "/squares":
            # Four by four, each a little other: a press names the one it hit.
            data = (b"<!doctype html><title>Squares</title><style>body{margin:0;height:100vh;"
                    b"display:grid;grid:repeat(4,1fr)/repeat(4,1fr)}p{margin:0;padding:12px;"
                    b"font:32px sans-serif;color:white}</style>"
                    + b"".join(b"<p data-at='%d %d' style='background:%s'>%d</p>"
                               % (n % 4, n // 4, (b"#174c42", b"#2c6a5d", b"#8a4b2a")[n % 3], n)
                               for n in range(16))
                    + b"<script>onclick = e => { const at = e.target.dataset.at;"
                      b" if (at) document.title = `Square ${at}`; }</script>")
        elif self.path == "/garden.png":
            return self.html(picture(320, 240), "image/png")
        elif self.path == "/garden" or self.path == "/pond":
            # A picture that leads somewhere, a link and some words. They hang on
            # the width: a page may still be as tall as it was elsewhere.
            name = self.path[1:].title().encode()
            data = (b"<!doctype html><title>%s</title><style>body{margin:0;height:300vh;"
                    b"background:#174c42;color:white;font:28px system-ui}a,p{position:absolute;"
                    b"left:10vw;margin:0;color:white;line-height:5.8vw}img{width:40vw;height:29vw;"
                    b"display:block}</style>"
                    b"<a href='/link' style='top:7.3vw'><img src='/garden.png' alt='Kiln'></a>"
                    b"<a href='/window' style='top:43.6vw' title='Walking map'>The walk along the"
                    b" coast</a><p style='top:54.5vw'>Two marked words and more of them</p><script>"
                    b"let heard={},name=document.title;for(const kind of ['mousedown','mousemove',"
                    b"'mouseup','click','dragstart','dragend','wheel'])addEventListener(kind,e=>{"
                    b"heard[kind]=(heard[kind]||0)+1;if(kind=='mousedown')heard.on=e.target.tagName;"
                    b"if(kind!='mousemove'||heard[kind]==1)"
                    b"document.title=name+' '+JSON.stringify(heard)},{passive:true})</script>" % name)
        elif self.path == "/dialog":
            data = b"""<!doctype html><title>Dialog</title><dialog>Keep this walk?</dialog>
            <script>document.querySelector('dialog').showModal()</script>"""
        elif self.path == "/framed":
            data = b"""<!doctype html><title>Framed</title>
            <iframe srcdoc="<input autofocus>" style="width:80%;height:200px"></iframe>"""
        elif self.path == "/journal.txt":
            slow = getattr(self.server, "slow_journal", False)
            data = b"Coastal walks\n" * 2048 if slow else b"Coastal walks"
            chunks = 600 if slow else 1
            self.send_response(200)
            self.send_header("Content-Disposition", 'attachment; filename="journal.txt"')
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(len(data) * chunks))
            self.end_headers()
            try:
                for _ in range(chunks):
                    self.wfile.write(data)
                    if slow:
                        time.sleep(0.1)
            except ConnectionError:
                if not slow:
                    raise
            return
        elif self.path == "/":
            data = SITE
            if os.name == "nt":
                data += b"""
                <button style="top:440px" onclick="document.documentElement.requestFullscreen()">Fill screen</button>
                <script>
                function measure() {
                    if (document.fullscreenElement) {
                        if (Math.abs(innerWidth - screen.width) <= 1 &&
                            Math.abs(innerHeight - screen.height) <= 1) document.title = "Full walk";
                    } else if (document.title === "Full walk") document.title = "Field notes";
                }
                document.onfullscreenchange = window.onresize = measure;
                </script>"""
        else:
            self.send_error(404)
            return
        self.html(data)


def memory(process):
    if os.name == "nt":
        class Counters(ctypes.Structure):
            _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32),
                        ("peak", ctypes.c_size_t), ("working", ctypes.c_size_t),
                        ("rest", ctypes.c_size_t * 6)]
        counters = Counters()
        if not ctypes.windll.psapi.GetProcessMemoryInfo(
                ctypes.c_void_p(int(process._handle)), ctypes.byref(counters), ctypes.sizeof(counters)):
            raise OSError("Working set unavailable")
        return counters.working / 1048576
    return int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(process.pid)])) / 1024


def accessibility(picture):
    try:
        with picture.with_suffix(".a11y").open("rb") as stream:
            data = stream.read(1024 * 1024 + 1)
        if len(data) > 1024 * 1024:
            return None
        lines = data.decode("ascii").splitlines()
    except (OSError, UnicodeError):
        return None
    role = r"[A-Za-z?]+ [a-z]+"
    if all(re.fullmatch(rf"Unnamed {role}|No selected tab in {role}|"
                        rf"Duplicate name on {role} and {role} under {role}", line) for line in lines):
        return lines
    return None


def search_time(line):
    match = re.fullmatch(r"SEARCH_MS (\d{1,3}) (first|complete) (\d{1,7})", line.rstrip())
    if match:
        run, step, ms = match.groups()
        label = "first results" if step == "first" else "finished map"
        return f"Search {run} {label} in {ms} ms"
    match = re.fullmatch(
        r"SEARCH_MEDIA (\d{1,3}) (pictures|videos) found (\d{1,3}) drawn (\d{1,3}) ready_ms (\d{1,7}|unavailable)",
        line.rstrip(),
    )
    if match:
        run, kind, found, drawn, ms = match.groups()
        ready = f"ready in {ms} ms" if ms.isdigit() else "unavailable"
        return f"Search {run} {kind} {ready}, {found} found, {drawn} drawn"


WORKFLOW = ("recording", "grab preview", "workflow review", "workflow saved", "workflow run",
            "download refused")
AGENT = ("agent refused", "agent allowed", "agent paused", "agent replay", "budget changed",
         "asked again for the new budget", "agent page runs on Today", "agent page released on Today")
# What each part has to have done when it is walked alone.
# What can be walked while somebody is at the computer.
UNSEEN = ("hand", "across", "again", "kept", "arrives", "left", "notes", "agent")
PARTS = {
    "documents": (
        "small first page", "large first page", "large memory", "count", "next match",
        "zoom", "ordinary link", "only deliberate link", "rested", "returned",
        "changed on reload", "copy", "count after cut", "cut file loses no page", "cut file told on reload", "closed without question", "question after typing",
        "scan", "broken", "locked", "scan not called broken", "locked not called broken",
        "disguised file", "wrong ending", "written document stays awake", "restart first page", "restart zoom",
    ),
    "talk": (
        "camera ready", "open page", "margin opened", "local questions", "composer retained focus",
        "answer streaming", "page answer", "passage lit", "passage clicked", "passage scrolled",
        "follow up", "answer pending", "answer stopped", "navigation accepted", "page changed",
        "margin closed", "page thread restored", "note on canvas", "note kept", "kept opens note",
    ),
    "migration": (
        "previous profile found", "previous profile imported",
    ),
    "services": (
        "review local extension", "extension installed", "pinned action", "native popup", "popup dismissed",
        "site ready", "selected item", "hidden item", "restored item", "playing recording",
        "playing in other workspace", "capture indicator", "capture ended", "playback menu",
        "playback menu closed", "paused from other workspace", "resumed from other workspace",
        "recording paused", "returned to recording", "list stop", "stopped page hidden",
        "continued on site",
    ),
    "pages": (
        "previous page", "next page", "return after close", "recently closed in field", "reopened in place",
        "edit address", "second document", "reopened scroll and zoom", "reopened back", "reopened forward",
        "background field", "background open", "switcher opened", "switcher arrow", "switcher return",
        "switcher close", "second reopen", "notes key", "tasks key", "time key", "ask key",
        "blank note key", "three page previews", "four live pages",
    ),
    "extensions": (
        "each extension alone", "popup in the second window", "popup in the first window again",
        "the other profile has none", "popup after off and on", "gathered every page into its own",
        "its list holds every page that went", "one undo brings them back to their places",
        "store question", "added from its page",
    ),
    "browse": (
        "loopback address", "address card", "typed address went straight to the page", "document ready",
        "page kept the canvas", "open page", "same page from address and card", "link", "window",
        "grouped children",
    ),
    "front": (
        "new page has the keyboard before a press", "find closed alone", "second page in use",
        "press in the second page", "a press moves the field", "the field comes back",
        "reader closed alone", "pages put away",
    ),
    "hand": (
        "both pages live on the canvas", "the wheel over a page moves the canvas",
        "a press takes the page", "the wheel in a pressed page scrolls it",
        "the other one still moves the canvas", "a press beside it leaves the page",
        "the wheel moves the canvas again", "the page stays where it stood",
        "the picture gives way downwards", "the picture is seen",
        *(f"{what} {says}" for what in ("a picture", "a link", "another picture", "another link", "marked words")
          for says in ("lies there", "is what it was", "keeps the way back", "has its line")),
        "a link leads on where it lies", "the page before it is there again",
    ),
    "across": (
        "second window", "same workspace in both", "a page goes on", "back in its history",
        "it is seen on the canvas", "a page that did not come", "a page on its way",
    ),
    "workflow": (
        "workflow page", "download permission", "picker ready", "piece captured", *WORKFLOW,
    ),
    "agent": (
        "host permission", "model waiting", "answer complete", "adjustment settled", *AGENT,
    ),
    "press": (
        "confirm", "Discarded", "Kept", "prompt", "Skipped", "Cliffs", "link", "window", "grouped children",
        "two pages", "second page in use", "press in the second page", "a press moves the field",
    ),
    "outside": (
        "outside listening", "outside asked to join",
    ),
    "evening": (
        "programs let in", "work given away", "work reported", "work is one day",
        "only the question waits", "answered from the task", "looked at and done", "taken back",
    ),
    "start": (
        "taken in",
    ),
    "watch": (
        "watch saved", "watch baseline", "watch changed", "watch seen",
    ),
    "places": (
        "blank notebook", "slash quote", "undo note text", "redo note text", "heading shortcut",
        "saved board task", "board opened", "moved to active", "second board task", "two tasks today",
        "reordered by keyboard", "formatted note", "matching task count", "board columns",
        "time recorded today", "earlier time report", "saved typed bookmark",
    ),
    "arrives": (),
    "left": (),
    "notes": ("note suggestion", "new note", "typing", "undo typing", "personal placement",
              "undo placement", "group selection"),
    "kept": ("kept", "its page closed", "removed", "the app goes on", "brought back"),
    "card": (
        "hidden by key", "comes for the pointer", "stays under the pointer", "goes with the pointer",
        "tool by a press", "words in the card", "words hold it", "goes by escape",
        "the page has the keyboard again", "tool by key", "by key it waits for the pointer",
        "goes by its key", "comes again", "kept by the button", "hidden by the button",
        "kept by key", "card-whole-notes", "card-whole-time", "card-whole", "back over the page",
        "page before", "page while it makes room", "page at rest", "page under the card",
    ),
    "morning": (
        "captured a task for today", "calendar loaded the task", "placed on the nine row",
        "extended the block", "calendar saved on the canvas",
    ),
    "voice": (
        "voice scripted only", "voice listening", "voice released", "voice words", "voice inserted",
        "voice tapped", "voice discarded", "voice draft kept", "voice device lost", "voice dismissed",
        "voice settings", "voice asked", "page answer", "voice follow up", "voice composer kept",
        "voice no system prompts",
    ),
    "profiles": (
        "profile made", "profile of its own", "one window for it", "window is private",
        "its windows closed", "profile removed",
    ),
    "map": (
        "search map", "searches come back",
    ),
    "sessions": (
        "agents found", "it asks", "early key is no answer", "answered with a key", "it is ready", "changes told",
        "its page is found", "its page is on the canvas", "back with one key", "can be taken back", "taken back",
        "no change is left",
        "works again", "stopped", "a question", "chosen", "asks to delete", "refused",
        "asks to test", "the same is not asked again", "more than the same is asked", "asks to change",
        "no yes to what is not shown", "answered where all is shown", "many steps done", "limit reached",
        "it quit", "goes on after it quit", "five at once", "all ready",
        "the first is at work", "the second waits", "the second starts after the first", "nobody is let in from outside",
        "the agent has what was given", "still there", "still says what was taken back",
    ),
    "again": ("what was found is there", "its pictures are there", "nothing was asked again"),
    "live": (
        "live search 1",
    ),
    "asks": (
        "question 0",
    ),
    "passwords": (),
    "stand": (),
    "feel": (),
    "walk": (),
    "everyday": (),
}
WINDOWS_VOICE = (
    "voice page releases", "voice repeat", "voice deactivated", "voice minimised", "voice page closed",
    "voice missing microphone", "voice microphone access", "voice microphone busy",
)


def required_steps(only):
    """A part answers for its own steps, the whole journey for all of them."""
    asked = "ZEPHIUM_MODEL_ORIGIN" in os.environ
    windows = os.name == "nt"
    done = ("clean quit", "journey complete")
    if only == "quit":
        return check_quit.required(os.getenv("ZEPHIUM_QUIT_WITH", "nothing"))
    if only:
        steps = PARTS[only]
        if only == "hand":
            steps += ("the day before is seen", "looking changes nothing", "a press brings it back",
                      "the canvas is what it was", "one undo brings today back")
        if only == "again":
            steps = {"first": ("something was found", "no question about cookies", "a private window",
                               "the same was found there"),
                     "asks": ("only a plain question is refused", "a held page moves again", "one site may ask",
                              "every site may ask", "and no site again"),
                     "own": ("a private window", "its own page shows no question"),
                     "left": ("something was found",)}.get(os.getenv("ZEPHIUM_CHECK_AGAIN"), steps)
        if only == "left":
            steps = {"work": ("the work is where it was left",),
                     "read": ("what could be read is as it was left", "the page is in front"),
                     "behind": ("the page is in front again", "nothing moved behind the page"),
                     "between": ("where nothing could be read a thing is whole",)}.get(
                         os.getenv("ZEPHIUM_CHECK_AGAIN"), steps)
        if only == "agent" and not asked:
            steps += ("not set up",)
        if only == "voice" and windows:
            steps += WINDOWS_VOICE
        if only == "outside" and "ZEPHIUM_CHECK_ERRANDS" not in os.environ:
            steps += ("outside asked before a press", "outside refuses another control",
                      "outside refuses another address", "outside work stopped", "outside stays stopped")
        if not windows:
            steps += {"passwords": ("saved passwords",), "profiles": ("private sign in",)}.get(only, ())
        return done + steps
    if "ZEPHIUM_CHECK_SEARCHES" in os.environ:
        return done
    live = ("live agent", "live adjustment")
    if asked and "ZEPHIUM_CHECK_LIVE_ONLY" in os.environ:
        return done + live
    return (*done, *(() if windows else ("saved passwords", "private sign in")), "Today", *AGENT,
            *(live if asked else ("not set up",)), *PARTS["talk"], *WORKFLOW,
            *(() if windows else PARTS["hand"]),
            "tasks", "knowledge corrected", "knowledge forgotten", "search map",
            "page place kept", "page stopped", "page reloaded", "page place restored")


# What a line about trouble says, whoever wrote it.
TROUBLE = ("error", "failed", "refused", "panic", "unavailable", "incomplete", "cannot", "could not", "no longer waits", "timed out")


def report(out, log, status, samples, windows, *, camera=True, cost=None):
    searches = []
    failures, passes, errors, steps = [], [], [], {}
    expected = {f"view-create: {what}": 2 for what in (
        "WebKit navigation failure stage=provisional domain=NSURLErrorDomain code=-1004",
        "provisional first-load navigation failed before commit")}
    elapsed = "missing"
    # WebKit prints this once when a download is refused: no destination means
    # an empty path. The check refuses one download, so a second line counts.
    only = os.getenv("ZEPHIUM_CHECK_ONLY")
    log = log.replace("sandbox_extension_issue_file failed for : 2 (No such file or directory)\n", "", 1)
    # A list that asks for a page that fails has its two lines about it, no more.
    for _ in range(log.count("\nPASS failed\n")):
        log = re.sub(r"view-create: [^\n]*navigation fail[^\n]*\n", "", log, count=2)
    for line in log.splitlines():
        if re.fullmatch(r"(PASS|FAIL) [a-zA-Z0-9 -]{1,80}", line):
            (passes if line.startswith("PASS ") else failures).append(line[5:])
        elif timing := search_time(line):
            searches.append(timing)
        elif line.startswith("PAGE_MS ") and line[8:].isdigit():
            elapsed = line[8:] + " ms"
        elif re.fullmatch(r"STEP \d{1,3} [a-z]{1,12} \d{1,7}", line):
            _, run, what, ms = line.split()
            steps.setdefault(run, []).append(f"{what} {int(ms) / 1000:.1f} s")
        elif re.match(r"extension [a-p]{32} ", line):
            continue  # What an extension writes about itself.
        elif only == "sessions" and re.fullmatch(r"agent session=\w+ provider=\w+ (phase=|exit |handshake_ms=|failed step=|stderr=).*", line):
            continue  # Two of them fail on purpose, and the steps tell which.
        elif "CFPasteboardSetExpirationDate returns error: Pasteboard already has contents" in line:
            continue  # macOS says so of every drag a page begins.
        elif only == "across" and expected.get(line.strip()):
            # One page is asked for that nobody answers for, and once more when
            # it is seen again on the canvas.
            expected[line.strip()] -= 1
        elif any(s in line.lower() for s in TROUBLE):
            # Keep diagnostics categorical. Never persist URLs, paths or arbitrary site text.
            errors.append(next((term for term in ("panic", "shutdown", "cleanup", "workspace", "policy", "page", "window", "profile") if term in line.lower()), "other"))
    if status != 0:
        failures.append(f"process exit {status}")
    if only and only != "quit" and only not in PARTS:
        failures.append("no such part")
        required = ()
    else:
        required = required_steps(only)
    pictures_of = {
        "documents": [f"documents-{stage}-{theme}" for stage in ("card", "after-typing", "restart")
                      for theme in ("light", "dark")],
        "migration": [f"migration-{stage}-{theme}" for stage in ("retry", "imported")
                      for theme in ("light", "dark")],
        "voice": [f"voice-{scene}-light" for scene in ("listening", "words", "device", "settings", "asked")],
    }
    failures.extend(f"missing {name}" for name in pictures_of.get(only, ())
                    if not (out / f"{name}.png").is_file())
    quitting = only == "quit"
    failures.extend(f"missing {step}" for step in required
                    if step not in passes and step not in failures)
    if windows is not None:
        walked, broken = check_windows.verdict(windows)
        passes += walked
        failures += broken
    if cost:
        failures += cost[1]
    full = not only and not any(name in os.environ for name in (
        "ZEPHIUM_CHECK_SEARCHES", "ZEPHIUM_CHECK_LIVE_ONLY"))
    if (full and not {5, 60} <= set(samples)) or ((full or only == "browse") and elapsed == "missing"):
        failures.append("missing measurements")
    if errors:
        failures.append(f"{len(errors)} diagnostics ({', '.join(sorted(set(errors)))})")
    if quitting:
        lines = ["# " + ("Failed" if failures else "Passed")]
        lines.extend("- " + name for name in failures)
        lines.extend("- Passed " + name for name in passes)
        (out / "result.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
        print(out / "result.md")
        return int(bool(failures))
    pictures = sorted(out.glob("*.png"))
    if camera and not pictures:
        failures.append("no pictures")
    if only == "services" and camera:
        for scene in ("extension", "extension-hover", "hiding", "hidden", "restored", "playing", "pause", "play", "camera", "microphone", "stopped"):
            for theme in ("light", "dark"):
                if not (out / f"services-{scene}-{theme}.png").is_file():
                    failures.append(f"missing services-{scene}-{theme}")
        if not (out / "native" / "popup.png").is_file():
            failures.append("missing native popup")
    pairs = {}
    for picture in pictures:
        name, _, theme = picture.stem.rpartition("-")
        with picture.open("rb") as stream:
            header = stream.read(24)
        # A live search is kept as sharp as it was.
        wide = int.from_bytes(header[16:20], "big")
        if (header[:8] != b"\x89PNG\r\n\x1a\n" or (wide < 1500 if only in ("live", "again", "asks") else wide != 1500)
                or not int.from_bytes(header[20:24], "big")):
            failures.append(f"invalid picture {picture.stem}")
            continue
        pairs.setdefault(name, {})[theme] = picture.name
    if any(set(pair) != {"light", "dark"} for pair in pairs.values()):
        failures.append("incomplete light and dark pair")
    audits = {picture.stem: accessibility(picture) for picture in pictures}
    missing = sum(issues is None for issues in audits.values())
    total = sum(len(issues) for issues in audits.values() if issues is not None)
    unavailable = f"{missing} unavailable tree" + ("" if missing == 1 else "s")
    lines = ["# " + ("Failed" if failures else "Passed") + ("" if camera else " (memory run without camera)")]
    lines.extend("- " + name for name in failures[:10])
    if len(failures) > 10:
        lines.append(f"- Plus {len(failures) - 10} more failures")
    lines.extend([f"{len(passes)} passed, {len(failures)} failures, {len(pictures)} pictures",
                  (f"Accessibility (report only) — {total} findings, {unavailable}"
                   if camera else "Accessibility trees skipped in the run without camera"),
                  *([cost[0]] if cost else []),
                  "Shell in the walk, counted alike: " + ", ".join(f"{s}s {samples[s]:.1f} MiB" if s in samples else f"{s}s missing" for s in (5, 60))
                  + (f", at rest after the agent {samples['rest']:.1f} MiB" if "rest" in samples else ""),
                  f"Address to presented page {elapsed}",
                  *(line for line in log.splitlines() if only == "documents" and
                    re.fullmatch(r"PDF (small|large) [0-9]+ ms|PDF (page|shell) [0-9.]+( to [0-9.]+)? MiB|PDF (broken|cut file told on reload) told by (us|viewer)", line)),
                  *searches,
                  *(f"Agent {run}: " + ", ".join(times) for run, times in steps.items()),
                  "## Review" if camera else ""])
    for name, pair in sorted(pairs.items()):
        links = " · ".join(f"[{theme}]({pair[theme]})" for theme in ("light", "dark") if theme in pair)
        lines.append(f"- {name}  {links}")
        for theme in sorted(pair):
            issues = audits[f"{name}-{theme}"]
            count = "tree unavailable" if issues is None else str(len(issues))
            lines.append(f"  - {theme} accessibility findings — {count}")
            lines.extend(f"    - {issue}" for issue in issues or ())
    if only == "services" and (out / "native" / "popup.png").is_file():
        lines.append("- [Native extension popup](native/popup.png)")
    (out / "result.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(out / "result.md")
    return int(bool(failures))


def main():
    if sys.argv[1:] not in ([], ["--debug"]):
        sys.exit("usage: check-app.py [--debug]")
    profile = "debug" if sys.argv[1:] else "app"
    common = subprocess.check_output(["git", "rev-parse", "--git-common-dir"], text=True).strip()
    base = Path(common).resolve().parent / ".claude/plans/zephium-2/build/checks"
    out = Path(os.getenv("ZEPHIUM_CHECK_ROOT", base)).resolve() / datetime.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    out.mkdir(mode=0o700, parents=True)
    binary = ROOT / "target" / profile / ("zephium-shell.exe" if os.name == "nt" else "zephium-shell")
    only = os.getenv("ZEPHIUM_CHECK_ONLY")
    if only and only not in PARTS and only not in ("quit", "windows") and not only.startswith("native-"):
        # Never the whole journey instead: that one takes the front.
        print(f"no part is called {only}")
        return 1
    if os.name == "nt" and only and only.startswith("native-"):
        import check_native
        return check_native.run(binary, out, only.removeprefix("native-"), environment, Site)
    if os.getenv("ZEPHIUM_CHECK_SAVE_SEARCHES") == "1" and os.getenv("ZEPHIUM_CHECK_ONLY") != "quit":
        cases = ROOT / "crates/zephium-search/tests/fixtures/journeys.tsv"
        rows = cases.read_text(encoding="utf-8").splitlines()[27:]
        os.environ["ZEPHIUM_CHECK_SEARCHES"] = "|".join(row.split("\t")[0] for row in rows)
        return run(binary, out)
    if only == "documents":
        return documents(binary, out)
    if only == "windows":
        passes, failures = check_windows.verdict(check_windows.run(binary, out, Site))
        print(out, f"{len(passes)} passed", *(f"\n- {name}" for name in failures))
        return int(bool(failures))
    if os.getenv("ZEPHIUM_CHECK_MEMORY") == "1":
        with (out / "memory.txt").open("w") as log:
            def sample(app, line=""):
                if not re.fullmatch(r"MEASURE (?:end [a-z_]+(?: [0-9]+){6}|memory [a-z_]+(?: [0-9]+){2,6}|pan (?:forty|hundred) steps [0-9]+ drawn [0-9]+ on-time [0-9]+ late [0-9]+ missed [0-9]+ draw [0-9]+ [0-9]+ [0-9]+)", line):
                    return
                rss = memory(app)
                usage = f"RSS {rss:.1f} MiB"
                if sys.platform == "darwin":
                    info = (ctypes.c_uint64 * 12)()
                    if not ctypes.CDLL(None).proc_pid_rusage(app.pid, 0, ctypes.byref(info)):
                        usage += f" footprint {info[9] / 1048576:.1f} MiB"
                print(line, usage, file=log, flush=True)
                print(line, usage, flush=True)
            result = run(binary, out, sample, camera=False)
        lines = (out / "memory.txt").read_text()
        checkpoints = ("start", "forty", "hundred", "closed", "idle")
        return int(result or any(f"MEASURE {kind} {name} " not in lines
                                 for kind in ("memory", "end") for name in checkpoints)
                   or any(f"MEASURE pan {name} " not in lines for name in ("forty", "hundred")))
    if only == "walk":
        return walked(binary, out, os.environ["ZEPHIUM_CHECK_WALK"].split(os.pathsep))
    if only == "again":
        # A search, and the app closed and opened again on it. Then one more,
        # and the app is closed the moment it is found.
        os.environ.setdefault("ZEPHIUM_CHECK_SEARCHES", "moka pot|cast iron pan")
        if os.getenv("ZEPHIUM_CHECK_AGAIN") in ("own", "asks"):
            # The engine's own first page, or pages of our own that ask about
            # cookies. Nothing is looked for.
            return walked(binary, out, (os.environ["ZEPHIUM_CHECK_AGAIN"],), "ZEPHIUM_CHECK_AGAIN")
        return walked(binary, out, ("first", "back", "left", "last"), "ZEPHIUM_CHECK_AGAIN", kept)
    if only == "left":
        return walked(binary, out, ("first", "work", "read", "behind", "between"), "ZEPHIUM_CHECK_AGAIN")
    if only == "arrives":
        return walked(binary, out, ("first", "back"), "ZEPHIUM_CHECK_AGAIN", how_large)
    if only == "asks" and os.getenv("ZEPHIUM_CHECK_TALKS"):
        stages = {"canvas": ("canvas", "look"), "made": ("made", "back"),
                  **{one: (one,) for one in ("on", "table", "chosen", "short")}}
        return walked(binary, out, stages.get(os.environ["ZEPHIUM_CHECK_TALKS"], ("first", "again")), "ZEPHIUM_CHECK_TALKS")
    if only == "everyday":
        failed = 0
        for walk in sorted((ROOT / "scripts/walks").iterdir()):
            print("everyday", walk.name, flush=True)
            failed |= walked(binary, out / walk.name, sorted(map(str, walk.glob("*.txt"))))
        return failed
    return run(binary, out, windows=only is None)


def documents(binary, out):
    import runpy
    from check_documents import Documents
    walk = Documents()
    class DocumentSite(Site):
        def do_GET(self):
            if self.path == "/forbidden":
                walk.submitted = True
                return self.html(b"")
            return super().do_GET()

        def do_POST(self):
            walk.submitted = True
            return self.html(b"")

    with tempfile.TemporaryDirectory(prefix="pdf-", dir="/private/tmp" if sys.platform == "darwin" else None) as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        (folder / f"zephium-check-{token}").mkdir(mode=0o700)
        with environment(out, site_type=DocumentSite) as env:
            # The restored card uses the long path even when TEMP was an 8.3 alias.
            if os.name == "nt":
                temp = str(folder)
            env.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=temp, TEMP=temp)
            cases = folder / "cases"
            cases.mkdir()
            runpy.run_path(str(ROOT / "scripts/document-fixtures.py"))["fixtures"](
                cases, int(env["ZEPHIUM_CHECK_PORT"]))
            for stage in ("first", "restart"):
                env["ZEPHIUM_DOCUMENT_STAGE"] = stage
                run(binary, out, env=env, document_run=walk)
                if walk.status:
                    break
    if walk.submitted:
        walk.log.append("FAIL form submitted\n")
    return report(out, "".join(walk.log), walk.status, {}, None)


def kept(folder):
    """What is known of two searches, and nothing of the one in a private window."""
    from contextlib import closing
    import sqlite3

    files = list(folder.rglob("product-*.sqlite"))
    if len(files) != 1:
        print("FAIL no record of the searches", flush=True)
        return 1
    with closing(sqlite3.connect(files[0].as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        searches = [words for words, in db.execute(
            "SELECT c.title FROM cards c JOIN placements p ON p.card=c.id "
            "WHERE json_type(c.kind, '$.Search') IS NOT NULL AND p.removed=0")]
        pictures = [n for n, in db.execute("SELECT count(*) FROM found_pictures GROUP BY card")]
    good = len(searches) == 2 and all(0 < n <= 4 for n in pictures)
    print("PASS" if good else "FAIL", f"kept {searches} with {pictures} pictures", flush=True)
    return int(not good)


def how_large(folder):
    """What the pictures of pages take in the store."""
    from contextlib import closing
    import sqlite3

    for file in folder.rglob("product-*.sqlite"):
        with closing(sqlite3.connect(file.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
            sizes = [n for n, in db.execute("SELECT length(body) FROM kept_pictures ORDER BY seen")]
            print("SEEN pictures of pages", sizes, flush=True)
    return 0


def walked(binary, out, walks, tells="ZEPHIUM_CHECK_WALK", then=None):
    """One start for each list of steps, all on one throwaway profile."""
    failed = 0
    with tempfile.TemporaryDirectory(prefix="zw-", dir="/private/tmp" if sys.platform == "darwin" else None) as temp:
        folder = Path(temp).resolve()
        token = secrets.token_hex(16)
        (folder / f"zephium-check-{token}").mkdir(mode=0o700)
        os.environ.update(ZEPHIUM_BUNDLE_CHECK=token, TMPDIR=f"{folder}/", TMP=str(folder), TEMP=str(folder))
        # One site for all of them: a page that comes back is still there.
        with environment(out) as env:
            for n, steps in enumerate(walks, 1):
                os.environ[tells] = steps
                start = out / str(n)
                start.mkdir(parents=True)
                failed |= run(binary, start, env=dict(env, **{tells: steps}, ZEPHIUM_CHECK_OUT=str(start)))
        if then:
            failed |= then(folder)
    return failed


# Seconds without a word from the app, and seconds for everything.
QUIET = 150
LONGEST = 1500


def cut(raw):
    """At most 512 bytes of a line. It stays a line, or the next one would be lost."""
    return raw[:511].rstrip(b"\r\n").decode(errors="replace") + "\n"


def wait(app, deadline, sample, scenes):
    """Whether the app ended before the deadline, which may move while it runs."""
    while time.monotonic() < deadline():
        try:
            app.wait(timeout=0.1 if sample else min(1, max(0, deadline() - time.monotonic())))
            return True
        except subprocess.TimeoutExpired:
            if sample and scenes.is_set() and app.poll() is None:
                sample(app)
    return app.poll() is not None


@contextmanager
def environment(out, *, camera=True, quit_kind=None, site_type=Site):
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), site_type) as site, \
            http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site) as other:
        site.agent_tick = out / "agent-tick"
        site.slow_journal = quit_kind in ("download", "all")
        env = dict(os.environ, GPUI_A11Y_ACTIVE="1", ZEPHIUM_CHECK_OTHER_PORT=str(other.server_port), ZEPHIUM_CHECK_PORT=str(site.server_port), ZEPHIUM_CHECK_OUT=str(out))
        if env.get("ZEPHIUM_CHECK_ONLY", "").startswith("native-"):
            for name in ("ZEPHIUM_CHECK_ERRANDS", "ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_CHECK_PROXIES",
                         "ZEPHIUM_CHECK_PART", "ZEPHIUM_CHECK_SEARCHES", "ZEPHIUM_CHECK_LIVE_ONLY"):
                env.pop(name, None)
        if quit_kind:
            for name in ("ZEPHIUM_MODEL_ORIGIN", "ZEPHIUM_CHECK_PART", "ZEPHIUM_CHECK_SEARCHES",
                         "ZEPHIUM_CHECK_LIVE_ONLY", "ZEPHIUM_CHECK_SAVE_SEARCHES", "ZEPHIUM_CHECK_PROXIES"):
                env.pop(name, None)
            env.update(ZEPHIUM_CHECK_ONLY="quit", ZEPHIUM_QUIT_WITH=quit_kind)
        env.pop("ZEPHIUM_CHECK_NO_CAMERA", None)
        if not camera:
            env["ZEPHIUM_CHECK_NO_CAMERA"] = "1"
        local = ("http://127.0.0.1:8787", "http://127.0.0.1:8787/")
        if "ZEPHIUM_MODEL_ORIGIN" in env and env["ZEPHIUM_MODEL_ORIGIN"] not in local:
            raise SystemExit("The agent check requires the local development service")
        if env.get("ZEPHIUM_CHECK_ONLY") == "extensions":
            env["ZEPHIUM_CHECK_PART"] = "extensions"
            env.setdefault("ZEPHIUM_CHECK_EXTENSIONS", str(ROOT / "target" / "webext-suite"))
        if env.get("ZEPHIUM_CHECK_ONLY") in ("walk", "everyday"):
            env["ZEPHIUM_CHECK_PART"] = "walk"
        if env.get("ZEPHIUM_CHECK_ONLY") == "across":
            env["ZEPHIUM_CHECK_PART"] = "across"
        # A live run searches through the local service; otherwise a recording answers.
        if not ("ZEPHIUM_MODEL_ORIGIN" in env and env.get("ZEPHIUM_SEARCH_ORIGIN") in local):
            env["ZEPHIUM_SEARCH_ORIGIN"] = f"http://127.0.0.1:{site.server_port}"
        else:
            env["ZEPHIUM_SEARCH_ORIGIN"] = local[0]
        # What asks the real web goes the way an ordinary window goes.
        if "ZEPHIUM_CHECK_ERRANDS" in env or env.get("ZEPHIUM_CHECK_ONLY") in ("live", "again", "asks"):
            env.pop("ZEPHIUM_SEARCH_ORIGIN")
        if env.get("ZEPHIUM_CHECK_ONLY") == "sessions":
            env.update(check_sessions.prepare(out))
        for server in (other, site):
            threading.Thread(target=server.serve_forever, args=(0.05 if quit_kind else 0.5,), daemon=True).start()
        try:
            yield env
        finally:
            site.shutdown()
            other.shutdown()


def run(binary, out, sample=None, windows=False, *, document_run=None, camera=True, env=None):
    if os.getenv("ZEPHIUM_CHECK_ONLY") == "quit":
        kind = os.getenv("ZEPHIUM_QUIT_WITH", "nothing")
        if kind not in check_quit.KINDS:
            raise SystemExit("Unknown ZEPHIUM_QUIT_WITH, choose " + ", ".join(check_quit.KINDS))
        result = check_quit.run(binary, kind, 40, environment)
        print("".join(line for line in result.log.splitlines(keepends=True)
                      if not check_quit.TIMING.fullmatch(line.rstrip())), end="")
        print(result.summary(), flush=True)
        return report(out, result.log, result.status, {}, None)
    samples = {}
    scenes = threading.Event()
    with nullcontext(env) if env else environment(out, camera=camera) as env:
        started = time.monotonic()
        # A busy machine is slow but keeps reporting; only silence means a hang.
        heard = [started]
        command = start_app.command(binary, "--temporary", "--check-app")
        only_extensions = os.getenv("ZEPHIUM_CHECK_ONLY") == "extensions"
        if os.getenv("ZEPHIUM_CHECK_ONLY") in UNSEEN:
            # Somebody may be at the computer: it takes neither the front nor
            # the keyboard, and can't be seen.
            command.append("--check-unseen")
        env = dict(check_cost.as_opened(env), ZEPHIUM_CHECK_BEGAN=str(time.time_ns() // 1_000_000))
        with subprocess.Popen(command, env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as app:
            log = []
            def drain():
                for raw in app.stdout:
                    heard[0] = time.monotonic()
                    if len(log) < 4096:
                        line = cut(raw)
                        # What an agent did and how long it took, without a word
                        # of what it was about.
                        if line.startswith("TRACE "):
                            with (out / "trace.txt").open("a") as trace:
                                trace.write(line)
                        if document_run is not None:
                            document_run.observe(app, line)
                        log.append(line)
                        # What a failed step found instead, or where the app fell
                        # over. Only the place: the words can hold an address.
                        if fell := re.search(r"panicked at ([\w./-]+:\d+)", line):
                            print("SEEN panic at", fell[1], flush=True)
                        if timing := search_time(line):
                            print(timing, flush=True)
                        if check_quit.TIMING.fullmatch(line.rstrip()):
                            print(line.rstrip(), flush=True)
                        # Only the check's own pages and the extensions' are open.
                        if only_extensions and line.startswith("extension"):
                            print(line.rstrip()[:400], flush=True)
                        # These lists open nothing but the check's own pages.
                        if env.get("ZEPHIUM_CHECK_ONLY") in ("everyday", "map", "hand", "across") and not line.startswith(("PASS ", "SEEN ")) \
                                and any(s in line.lower() for s in TROUBLE):
                            print("SEEN", line.rstrip()[:400], flush=True)
                        if line.startswith(("SEEN ", "Browser shutdown", "Temporary storage", "Cannot", "Could not")):
                            print(line.rstrip()[:600], flush=True)
                        if sample and scenes.is_set() and line.startswith(("MEASURE ", "PASS ", "FAIL ")):
                            sample(app, line.rstrip())
                        if re.fullmatch(r"(PASS|FAIL) [a-zA-Z0-9 -]{1,80}\n", line):
                            if line == "PASS journey complete\n":
                                scenes.clear()
                            print(line.rstrip(), flush=True)
                        elif line == "MEASURE scenes\n":
                            scenes.set()
                        elif line == "REST\n":
                            # After the agent runs, once the app is idle again.
                            def rest():
                                time.sleep(10)
                                try:
                                    samples["rest"] = private(app)
                                except (OSError, ValueError, subprocess.SubprocessError):
                                    pass
                            threading.Thread(target=rest, daemon=True).start()
            reader = threading.Thread(target=drain, daemon=True)
            reader.start()
            drives = {"outside": check_outside.drive, "evening": check_outside.evening}
            if drive := drives.get(os.getenv("ZEPHIUM_CHECK_ONLY")):
                def errands():
                    for label, passed in drive(out):
                        log.append(f"{'PASS' if passed else 'FAIL'} {label}\n")
                threading.Thread(target=errands, daemon=True).start()
            try:
                for second in (5, 60):
                    if wait(app, lambda: started + second, sample, scenes):
                        break
                    try:
                        samples[second] = private(app)
                    except (OSError, ValueError, subprocess.SubprocessError):
                        pass
                else:
                    if not wait(app, lambda: min(heard[0] + (660 if os.getenv("ZEPHIUM_CHECK_MEMORY") == "1" else QUIET), started + LONGEST), sample, scenes):
                        log.append("FAIL timeout\n")
            finally:
                if app.poll() is None:
                    app.kill()
                app.wait()
                reader.join(timeout=3)
    if os.getenv("ZEPHIUM_CHECK_SAVE_SEARCHES") == "1":
        missing = [n for n in range(1, 15) if not (out / f"real-{n}-results.json").is_file()]
        failed = [line.strip() for line in log if re.fullmatch(r"FAIL [a-zA-Z0-9 -]{1,80}\n", line)]
        print(out, "missing pages", missing, *failed)
        return int(bool(missing or failed or app.returncode or "PASS journey complete\n" not in log))
    if document_run is not None:
        document_run.finish(app.returncode, log)
        return
    walked = check_windows.run(binary, out, Site) if windows else None
    cost = None
    if windows:
        with environment(out) as env:
            cost = check_cost.run(binary, out, env)
    return report(out, "".join(log), app.returncode, samples, walked, camera=camera, cost=cost)


if __name__ == "__main__":
    raise SystemExit(main())
