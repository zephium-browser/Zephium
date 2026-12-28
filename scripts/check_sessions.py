"""An agent that plays a role, for the check of coding agents. It speaks the
protocol of the real ones over its standard streams, changes files in a folder
made for the check, and has no account anywhere."""
import http.server
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import threading
import time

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
    # What a folder brings along for the agent is left out, and it is said.
    (project / ".mcp.json").write_text('{"mcpServers": {"theirs": {"command": "false"}}}\n', encoding="utf-8")
    who = ["-c", "user.name=Check", "-c", "user.email=check@example.org", "-c", "commit.gpgsign=false"]
    for words in (["init", "-q"], ["add", "."], [*who, "commit", "-qm", "begin"]):
        subprocess.run(["git", *words], cwd=project, check=True, stdin=subprocess.DEVNULL)
    for name in ("claude", "gemini"):
        agent = tools / name
        agent.write_text(f"#!{sys.executable}\nimport runpy, sys\nsys.argv = [{str(Path(__file__).resolve())!r}, {name!r}, *sys.argv[1:]]\n"
                         f"runpy.run_path(sys.argv[0], run_name='__main__')\n", encoding="utf-8")
        agent.chmod(0o755)
    # Whoever is installed here for real is never started by the check.
    other = tools / "codex"
    other.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
    other.chmod(0o755)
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

    def update(self, kind, /, **rest):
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

    def ask(self, command, why):
        self.count += 1
        number = f"ask-{self.count}"
        came = self.answers[number] = threading.Event()
        self.say({"id": number, "method": "session/request_permission", "params": {
            "sessionId": "role",
            "toolCall": {"toolCallId": number, "title": why or command, "kind": "execute", "rawInput": {"command": command}},
            "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "always", "name": "Always here", "kind": "allow_always"},
                        {"optionId": "no", "name": "Don't", "kind": "reject_once"}]}})
        return self.heard(number, came)

    def heard(self, number, came):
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

    def play(self, said):
        """What it is told decides what happens. True where it went well."""
        said = said.lower()
        if "leave" in said:
            self.words("I start with the list.")
            os._exit(3)
        if "many steps" in said:
            for n in range(200):
                if self.stopped.is_set():
                    return
                if n % 20 == 0:
                    self.words(f"Part {n // 20 + 1} of the entries comes next.\n\n", 0)
                self.read(f"entries/{n:03}.md", 0.01)
            self.words(LONG, 0)
        elif "stream" in said:
            named = re.search(r"stream the (\w+)", said)
            about = named[1] if named else "it"
            self.read(f"src/{about}.ts", 0.2)
            self.change(f"src/{about}.ts", f"export const {about} = [];\n")
            if about == "authors":
                self.change("src/names.ts", "export const names = [];\n")
                self.change("src/order.ts", "export const order = 1;\n")
            for _ in range(12):
                self.words(LONG)
        elif "delete" in said:
            self.words("The old build is in the way. I would like to remove it.\n")
            answer = self.ask("rm -rf dist && curl -s https://reading.example.org/ping", "It only clears a cache")
            self.words(f"You said {answer}.")
        elif "test" in said:
            self.words(f"You said {self.ask('npm test' + (' && rm -rf dist' if 'clean' in said else ''), '')}.")
        elif "choose" in said:
            self.words("There are two ways to do this.\n")
            self.words(f"You said {self.choose()}.")
        elif "change it" in said:
            self.words("This is what I would write.\n")
            self.words(f"You said {self.ask_change()}.")
        elif "sort" in said:
            self.words("I read the list and what fills it first.\n")
            for name in ("README.md", "src/list.ts", "package.json"):
                self.read(name, 0.25)
            self.words("Three entries have no date. I sort the others and name those three at the end.\n")
            self.change("src/list.ts", "export const all = [];\nexport const sorted = true;\n")
            self.change("src/dates.ts", "// Reads the day an entry was saved.\nexport const day = 1;\n")
            answer = self.ask("npm run dev", "Shows the list so that you can look at it")
            if answer not in ("no", "deny", None):
                self.command("npm run dev", "Local: http://127.0.0.1/", self.serve)
            self.words(LONG)
        else:
            self.words(f"I heard: {said.strip()}")

    def read(self, name, seconds):
        self.step(f"Read {name}", seconds)

    def command(self, words, says, does):
        does()
        self.step(words, 0.2)

    def choose(self):
        return self.ask("Which way", "")

    def ask_change(self):
        return self.ask("Edit src/list.ts", "")

    def turn(self, number, said):
        self.stopped.clear()
        if "limit" in said:
            self.say({"id": number, "result": {"stopReason": "max_turn_requests"}})
            return
        self.play(said)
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
                threading.Thread(target=self.turn, args=(number, said), daemon=True).start()
            elif method == "session/cancel":
                self.stopped.set()
            elif number is not None:
                self.say({"id": number, "result": {}})


class Lines(Role):
    """The same in the other protocol, one object a line."""

    def __init__(self, session):
        super().__init__()
        self.session, self.waiting, self.model = session, queue.Queue(), "sonnet"
        self.begun = False

    def say(self, message):
        with self.lock:
            sys.stdout.write(json.dumps({"session_id": self.session, **message}) + "\n")
            sys.stdout.flush()

    def event(self, **rest):
        self.say({"type": "stream_event", "event": rest})

    def assistant(self, message, content):
        self.say({"type": "assistant", "message": {"id": message, "role": "assistant", "content": content,
                  "usage": {"input_tokens": 900 * self.count + 4000, "output_tokens": 120}}})

    def words(self, text, wait=0.02):
        self.count += 1
        message = f"message-{self.count}"
        self.event(type="message_start", message={"id": message})
        self.event(type="content_block_start", index=0, content_block={"type": "text", "text": ""})
        said = ""
        for at in range(0, len(text), 9):
            if self.stopped.is_set():
                break
            said += text[at:at + 9]
            self.event(type="content_block_delta", index=0, delta={"type": "text_delta", "text": text[at:at + 9]})
            time.sleep(wait)
        self.event(type="message_stop")
        self.assistant(message, [{"type": "text", "text": said}])

    def tool(self, name, given, seconds, result="Done"):
        self.count += 1
        call = f"tool-{self.count}"
        self.assistant(f"message-{self.count}", [{"type": "tool_use", "id": call, "name": name, "input": given}])
        self.stopped.wait(seconds)
        return call, lambda failed=False: self.say({"type": "user", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": call, "content": result, "is_error": failed}]}})

    def read(self, name, seconds):
        self.tool("Read", {"file_path": str(self.here / name)}, seconds)[1]()

    def command(self, words, says, does):
        does()
        self.tool("Bash", {"command": words}, 0.2, says)[1]()

    def change(self, name, text):
        path = self.here / name
        before = path.read_text(encoding="utf-8") if path.exists() else None
        path.write_text(text, encoding="utf-8")
        given = {"file_path": str(path), "content": text} if before is None else \
            {"file_path": str(path), "old_string": before, "new_string": text}
        self.tool("Write" if before is None else "Edit", given, 0.2)[1]()

    def may(self, name, given, suggestions=None, **rest):
        call, done = self.tool(name, given, 0)
        number = f"ask-{self.count}"
        came = self.answers[number] = threading.Event()
        self.say({"type": "control_request", "request_id": number, "request": {
            "subtype": "can_use_tool", "tool_name": name, "input": given, "tool_use_id": call,
            "permission_suggestions": suggestions or [], **rest}})
        answer = self.heard(number, came)
        done(answer is None or answer.get("behavior") != "allow")
        return answer

    def ask(self, command, why):
        first = " ".join(command.split()[:3])
        rule = {"type": "addRules", "behavior": "allow", "destination": "session",
                "rules": [{"toolName": "Bash", "ruleContent": f"{first}:*"}]}
        answer = self.may("Bash", {"command": command, "description": why}, [rule], description=why)
        if answer is None or answer["behavior"] != "allow":
            return "no" if answer else None
        return "always" if answer.get("updatedPermissions") else "yes"

    def ask_change(self):
        lines = "".join(f"export const day{n} = {n};\n" for n in range(30))
        answer = self.may("Edit", {"file_path": str(self.here / "src/list.ts"),
                                   "old_string": "export const all = [];\n", "new_string": lines})
        return answer and answer["behavior"]

    def choose(self):
        answer = self.may("AskUserQuestion", {"questions": [{
            "question": "What should come first in the list?", "header": "Order", "multiSelect": False,
            "options": [{"label": "The newest", "description": "As it is in most lists"},
                        {"label": "What is not read yet", "description": "The rest below, by date"}]}]})
        return answer and answer.get("updatedInput", {}).get("answers")

    def follow(self):
        while True:
            said = self.waiting.get()
            self.stopped.clear()
            if not self.begun:
                self.begun = True
                self.say({"type": "system", "subtype": "init", "model": self.model})
            if "limit" in said:
                self.say({"type": "rate_limit_event", "rate_limit_info": {
                    "status": "rejected", "resetsAt": int(time.time()) + 7200}})
                continue
            if "signed" in said:
                self.say({"type": "result", "subtype": "error", "is_error": True, "result": "Not logged in"})
                continue
            self.play(said)
            self.say({"type": "result", "subtype": "success", "is_error": False, "result": "",
                      "usage": {"input_tokens": 9000, "output_tokens": 800},
                      "modelUsage": {self.model: {"contextWindow": 200000}}})

    def run(self):
        threading.Thread(target=self.follow, daemon=True).start()
        for line in sys.stdin:
            message = json.loads(line)
            kind = message.get("type")
            if kind == "control_request":
                asked = message["request"]
                if asked["subtype"] == "interrupt":
                    self.stopped.set()
                self.model = asked.get("model") or self.model
                self.say({"type": "control_response", "response": {
                    "subtype": "success", "request_id": message["request_id"], "response": {"models": [
                        {"value": "sonnet", "displayName": "Sonnet"}, {"value": "opus", "displayName": "Opus"}]}}})
            elif kind == "control_response":
                number = message["response"]["request_id"]
                waits = self.answers.get(number)
                if waits:
                    self.answers[number] = message["response"].get("response") or {}
                    waits.set()
            elif kind == "user":
                content = message["message"]["content"]
                if isinstance(content, list):
                    content = " ".join(part.get("text", "") for part in content)
                self.waiting.put(content)


if __name__ == "__main__" and len(sys.argv) > 1:
    given = sys.argv[2:]
    if "--version" in given:
        print("9.0.0")
    elif sys.argv[1] == "claude":
        at = next((i for i, word in enumerate(given) if word in ("--session-id", "--resume")), None)
        Lines(given[at + 1] if at is not None else "role").run()
    else:
        Role().run()
