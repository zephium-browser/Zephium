"""An agent that plays a role, for the check of coding agents. It speaks the
protocol of the real ones over its standard streams, changes files in a folder
made for the check, and has no account anywhere."""
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time

NAME = "gemini"
LONG = ("The list is read. **Three entries** have no date, so they stay where they were and "
        "are named at the end. Everything else is sorted by the day it was saved, the newest "
        "first, and the time of day decides between two of the same day.\n\n"
        "| Entry | Saved |\n| --- | --- |\n| How maps remember a city | today |\n"
        "| The library at the end of the pier | Monday |\n\n"
        "```ts\nexport function sorted(all: Entry[]): Entry[] {\n"
        "  // The newest first, and those without a day last.\n"
        "  return [...all].sort((a, b) => (b.saved ?? 0) - (a.saved ?? 0));\n}\n```\n\n")
PAGE = b"""<!doctype html><meta charset="utf-8"><title>Reading list</title>
<style>body{font:18px system-ui;margin:12vh auto;max-width:32em}li{padding:1em 0;border-bottom:1px solid #ccc}</style>
<h1>Reading list</h1><ul><li>How maps remember a city<li>The library at the end of the pier<li>Notes from the night train</ul>"""


def prepare(out):
    """A folder to work in and the agent, first in the way to programs."""
    project, tools = out / "reading-list", out / "agent-tools"
    for folder in (project / "src", tools):
        folder.mkdir(parents=True)
    (project / "src/list.ts").write_text("export const all = [];\n", encoding="utf-8")
    (project / "README.md").write_text("# Reading list\n", encoding="utf-8")
    who = ["-c", "user.name=Check", "-c", "user.email=check@example.org", "-c", "commit.gpgsign=false"]
    for words in (["init", "-q"], ["add", "."], [*who, "commit", "-qm", "begin"]):
        subprocess.run(["git", *words], cwd=project, check=True, stdin=subprocess.DEVNULL)
    agent = tools / NAME
    agent.write_text(f"#!{sys.executable}\nimport runpy, sys\nsys.argv = [{str(Path(__file__).resolve())!r}, 'play']\n"
                     f"runpy.run_path(sys.argv[0], run_name='__main__')\n", encoding="utf-8")
    agent.chmod(0o755)
    return {"PATH": f"{tools}{os.pathsep}{os.environ.get('PATH', '')}"}


class Role:
    def __init__(self):
        self.lock, self.answers = threading.Lock(), {}
        self.stopped = threading.Event()
        self.model, self.count = "quick", 0
        self.here = Path.cwd()

    def say(self, message):
        with self.lock:
            sys.stdout.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
            sys.stdout.flush()

    def update(self, kind, **rest):
        self.say({"method": "session/update",
                  "params": {"sessionId": "role", "update": {"sessionUpdate": kind, **rest}}})

    def words(self, text, wait=0.02):
        """As they come from a model: a few letters at a time."""
        for at in range(0, len(text), 9):
            if self.stopped.is_set():
                return
            self.update("agent_message_chunk", content={"type": "text", "text": text[at:at + 9]})
            time.sleep(wait)

    def step(self, title, seconds=0.3, **rest):
        self.count += 1
        call = f"step-{self.count}"
        self.update("tool_call", toolCallId=call, title=title, status="in_progress", kind="read")
        self.stopped.wait(seconds)
        self.update("tool_call_update", toolCallId=call, title=title, status="completed", **rest)

    def ask(self, title, command):
        self.count += 1
        number = f"ask-{self.count}"
        came = self.answers[number] = threading.Event()
        self.say({"id": number, "method": "session/request_permission", "params": {
            "sessionId": "role",
            "toolCall": {"toolCallId": number, "title": title, "kind": "execute", "rawInput": {"command": command}},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "always", "name": "Always here", "kind": "allow_always"},
                        {"optionId": "no", "name": "Don't", "kind": "reject_once"}]}})
        while not came.wait(0.1):
            if self.stopped.is_set():
                return None
        return self.answers.pop(number)

    def change(self, name, text):
        path = self.here / name
        before = path.read_text(encoding="utf-8") if path.exists() else None
        path.write_text(text, encoding="utf-8")
        self.step(f"Edit {name}", 0.1, content=[
            {"type": "diff", "path": str(path), "oldText": before, "newText": text}])

    def serve(self):
        class Page(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(PAGE)))
                self.end_headers()
                self.wfile.write(PAGE)

            def log_message(self, *_):
                pass
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page)
        threading.Thread(target=server.serve_forever, daemon=True).start()

    def play(self, number, said):
        self.stopped.clear()
        if "leave" in said:
            self.words("I start with the list.")
            os._exit(3)
        if "limit" in said:
            self.say({"id": number, "result": {"stopReason": "max_turn_requests"}})
            return
        if "long" in said:
            for _ in range(10):
                self.words(LONG)
        elif "build" in said:
            self.words("I read the list first.\n")
            for name in ("README.md", "src/list.ts", "package.json"):
                self.step(f"Read {name}", 0.15)
            self.words("Dates are missing in three places. I ask before I install what reads them.\n")
            answer = self.ask("Install the reader of dates", "npm install dates")
            self.words(f"You said {answer}.\n" if answer else "")
            self.change("src/list.ts", "export const all = [];\nexport const sorted = true;\n")
            self.change("src/dates.ts", "// Reads the day an entry was saved.\nexport const day = 1;\n")
            self.serve()
            self.words(LONG)
        else:
            self.words(f"I heard: {said}")
        reason = "cancelled" if self.stopped.is_set() else "end_turn"
        self.say({"id": number, "result": {"stopReason": reason}})

    def options(self):
        return [{"id": "model", "name": "Model", "category": "model", "currentValue": self.model,
                 "options": [{"value": "quick", "name": "Quick"}, {"value": "deep", "name": "Deep"}]}]

    def run(self):
        for line in sys.stdin:
            message = json.loads(line)
            method, number, given = message.get("method"), message.get("id"), message.get("params", {})
            if method is None:
                waits = self.answers.get(number)
                if waits:
                    self.answers[number] = message.get("result", {}).get("outcome", {}).get("optionId", "nothing")
                    waits.set()
            elif method == "initialize":
                self.say({"id": number, "result": {"protocolVersion": 1, "agentCapabilities": {
                    "sessionCapabilities": {"resume": {}}, "promptCapabilities": {}}}})
            elif method in ("session/new", "session/resume"):
                self.say({"id": number, "result": {"sessionId": "role", "configOptions": self.options()}})
            elif method == "session/set_config_option":
                self.model = given["value"]
                self.say({"id": number, "result": {"configOptions": self.options()}})
            elif method == "session/prompt":
                said = " ".join(part.get("text", "") for part in given["prompt"])
                threading.Thread(target=self.play, args=(number, said), daemon=True).start()
            elif method == "session/cancel":
                self.stopped.set()
            elif number is not None:
                self.say({"id": number, "result": {}})


if __name__ == "__main__" and sys.argv[1:] == ["play"]:
    Role().run()
