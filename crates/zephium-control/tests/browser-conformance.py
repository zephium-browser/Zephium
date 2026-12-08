"""Run each browser journey against an isolated development app over CLI and MCP.

Serve both fixture HTML files from the same directory on a test HTTPS origin
that native Control admits. Open browser.html?fixture_session=1 in a regular
fixture Space to seed the synthetic sign-in. Use its tab ID for --personal-tab.
The development app must already be running with browser access granted to the
paired CLI and MCP fixture client. Allow the local edits and exact-origin Space
read requests when Zephium asks. For the personal-tab grant, keep the same page
open, approve the request, then take over when the runner prompts.
"""
import argparse
import base64
import json
import subprocess
from urllib.parse import urljoin, urlparse


def run_cli(executable, command, arguments):
    process = subprocess.run(
        [executable, "--channel", "dev", command, "--stdin", "--json"],
        input=json.dumps(arguments), text=True, capture_output=True, timeout=160,
    )
    if process.returncode:
        return json.loads(process.stderr.splitlines()[-1])
    return json.loads(process.stdout)


class Mcp:
    def __init__(self, executable):
        self.process = subprocess.Popen(
            [executable, "--channel", "dev", "mcp"], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, text=True, encoding="utf-8",
        )
        self.count = 0

    def send(self, method, params, call=True):
        self.count += 1
        request = {"jsonrpc": "2.0", "method": method, "params": params}
        if call:
            request["id"] = self.count
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        if not call:
            return None
        for line in self.process.stdout:
            response = json.loads(line)
            if response.get("id") != self.count:
                continue
            if "error" in response:
                raise RuntimeError(response["error"].get("message", "MCP request failed"))
            return response["result"]
        raise RuntimeError("The MCP process closed during a request")

    def initialize(self):
        self.send("initialize", {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "Browser conformance", "version": "1"},
        })
        self.send("notifications/initialized", {}, call=False)

    def call(self, tool, arguments):
        result = self.send("tools/call", {"name": tool, "arguments": arguments})
        return result["structuredContent"]

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()


def need(condition, description):
    if not condition:
        raise AssertionError(description)


def exercise(call, fixture_url, require_http_status):
    result = call("session", "browser_session", {"request": {"op": "start", "local_edits": True}})
    lease = result["sessions"][0]["id"]
    try:
        def tabs(op, **fields):
            return call("tab", "browser_tab", {
                "session": lease, "request": {"op": op, **fields},
            })["tabs"]

        tab = tabs("new")[0]["id"]
        second = next(row["id"] for row in tabs("new") if row["active"])
        need(second != tab, "Activate the new tab")
        focused = tabs("focus", tab=tab)
        need(any(row["id"] == tab and row["active"] for row in focused), "Focus an owned tab")
        need([row["id"] for row in tabs("close", tab=second)] == [tab], "Close an owned tab")
        need([row["id"] for row in tabs("list")] == [tab], "List only remaining tabs")
        target = {"session": lease, "tab": tab}
        invalid = call("go", "browser_navigate", {**target, "url": "http://127.0.0.1/"})
        need(invalid["action"]["reason"] == "blocked_origin", "Refuse a loopback destination")
        redirect = urljoin(fixture_url, "redirect.html")
        denied = call("go", "browser_navigate", {**target, "url": redirect + "?foreign"})
        need(denied["action"]["reason"] == "blocked_origin", "Refuse a cross-origin redirect")
        nav = call("go", "browser_navigate", {**target, "url": redirect})
        need(nav["action"]["verdict"] == "verified" and nav["document"], "Verify the committed page")
        need(nav["url"] == fixture_url, "Return the final same-origin redirect URL")
        available_statuses = (200,) if require_http_status else (None, 200)
        need(nav["status"] in available_statuses, "Report the fixture response status when available")
        read = call("read", "browser_read", target)
        need(read["untrusted"] and "Harbor Ferry Timetable" in read["text"], "Read rendered text")
        need("Fixture account itinerary" not in read["text"], "Signed-out lease does not use personal cookies")
        need(any(table["headers"] == ["Departure", "Destination"] for table in read["tables"]), "Read table headers")
        waiting = call("wait", "browser_wait", {
            **target, "condition": {"kind": "text", "text": "Timetable ready"},
        })
        need(waiting["status"] == "satisfied", "Wait for rendered status")
        waiting = call("wait", "browser_wait", {
            **target, "condition": {"kind": "text", "text": "No ferry runs at midnight"},
            "timeout_ms": 1500,
        })
        need(
            waiting["status"] == "timed_out" and waiting["observation"],
            "Retain the last timed-out observation",
        )

        def act(look, name, expect=None):
            node = next(node for node in look["nodes"] if node.get("name") == name)
            return call("act", "browser_act", {
                **target, "revision": look["revision"],
                "actions": [{"input": {"op": "click", "reference": node["reference"]}, "expect": expect}],
            })["actions"][0]

        look = call("snapshot", "browser_snapshot", target)
        fresh = call("snapshot", "browser_snapshot", target)
        need(act(look, "Departure options")["reason"] == "stale_reference", "Refuse a retired reference")
        need(act(fresh, "Winter timetable")["reason"] == "disabled", "Refuse a disabled control")
        fresh = call("snapshot", "browser_snapshot", target)
        need(act(fresh, "Group fares")["reason"] == "obscured", "Refuse an obscured control")
        fresh = call("snapshot", "browser_snapshot", target)
        need(act(fresh, "Request a reservation")["verdict"] == "blocked", "Refuse an unapproved submit")
        for operation, targets in [
            ("hover", {"reference": "@e1"}),
            ("drag", {"from": "@e1", "to": "@e2"}),
        ]:
            look = call("snapshot", "browser_snapshot", target)
            unsupported = call("act", "browser_act", {
                **target,
                "revision": look["revision"],
                "actions": [{"input": {"op": operation, **targets}}],
            })
            need(unsupported["actions"][0]["reason"] == "unsupported", f"Report unsupported {operation}")
        fresh = call("snapshot", "browser_snapshot", target)
        need(act(fresh, "Departure options")["verdict"] == "verified", "Verify disclosure state")
        fresh = call("snapshot", "browser_snapshot", target)
        unconfirmed = act(fresh, "Departure options", {"kind": "text", "text": "All departures cancelled"})
        need(
            unconfirmed["verdict"] == "effect_unconfirmed"
            and unconfirmed["reason"] == "expectation_not_met",
            "An unmet expectation yields an unconfirmed verdict",
        )
        shot = call("shot", "browser_screenshot", {**target, "marks": True})
        need(shot["action"]["verdict"] == "verified", "Verify a marked public viewport")
        need(
            base64.b64decode(shot["png_base64"], validate=True).startswith(b"\x89PNG\r\n\x1a\n"),
            "Capture a valid PNG signature",
        )
        unrelated = call("download", "browser_download", {**target, "action": lease})
        need(unrelated["reason"] == "not_found", "Refuse an unrelated download action")
        bound = call("download", "browser_download", {**target, "action": nav["action"]["id"]})
        need(bound["file"] is None and bound["action"]["reason"] == "no_download", "No file without a bound download")
    finally:
        call("session", "browser_session", {"request": {"op": "end", "session": lease}})


def exercise_space(call, fixture_url, space):
    origin = urljoin(fixture_url, "/")
    started = call("session", "browser_session", {"request": {
        "op": "start", "space": space, "origin": origin,
    }})
    row = started["sessions"][0]
    need(row["storage"] == "signed_in" and not row["local_edits"], "Grant an exact-origin read-only Space lease")
    lease = row["id"]
    try:
        tabs = call("tab", "browser_tab", {"session": lease, "request": {"op": "new"}})
        target = {"session": lease, "tab": tabs["tabs"][0]["id"]}
        nav = call("go", "browser_navigate", {**target, "url": fixture_url})
        need(nav["action"]["verdict"] == "verified", "Open the granted origin")
        read = call("read", "browser_read", target)
        need("Fixture account itinerary" in read["text"], "Read the granted fixture Space's sign-in")
        shot = call("shot", "browser_screenshot", target)
        need(shot["action"]["reason"] == "screenshot_protected", "Protect signed-in pixels")
        denied = call("go", "browser_navigate", {**target, "url": "https://example.org/"})
        need(denied["action"]["reason"] == "blocked_origin", "Limit the Space lease to the exact origin")
    finally:
        call("session", "browser_session", {"request": {"op": "end", "session": lease}})


def exercise_takeover(call, tab):
    started = call("session", "browser_session", {"request": {"op": "start"}})
    lease = started["sessions"][0]["id"]
    target = {"session": lease, "tab": tab}
    try:
        need(call("read", "browser_read", target)["reason"] == "not_found", "Refuse an ungranted personal tab")
        granted = call("tab", "browser_tab", {"session": lease, "request": {"op": "grant", "tab": tab}})
        need(any(row["id"] == tab and row["document"] for row in granted["tabs"]), "Bind the exact personal document")
        read = call("read", "browser_read", target)
        need("Fixture account itinerary" in read["text"], "Read the person's already open fixture")
        input("Check the client marker, choose Take over on the personal tab, then press Enter. ")
        after = call("read", "browser_read", target)
        need(after["reason"] == "taken_over", "Takeover withdraws personal-tab reads")
        after = call("act", "browser_act", {
            **target, "revision": read["document"],
            "actions": [{"input": {"op": "click", "reference": "@e2"}}],
        })
        need(
            (after["actions"][0]["verdict"], after["actions"][0]["reason"]) == ("blocked", "taken_over"),
            "Takeover pauses the client and retires its references",
        )
    finally:
        call("session", "browser_session", {"request": {"op": "end", "session": lease}})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", required=True)
    parser.add_argument("--fixture-url", required=True)
    parser.add_argument("--space", help="Fixture Space ID")
    parser.add_argument("--personal-tab", help="ID of the fixture tab already open in that Space")
    parser.add_argument("--require-http-status", action="store_true")
    args = parser.parse_args()
    if urlparse(args.fixture_url).scheme != "https":
        parser.error("Use an HTTPS test fixture.")
    def run(call):
        exercise(call, args.fixture_url, args.require_http_status)
        if args.space:
            exercise_space(call, args.fixture_url, args.space)
        if args.personal_tab:
            exercise_takeover(call, args.personal_tab)

    run(lambda command, _tool, payload: run_cli(args.cli, command, payload))
    print("CLI fixture passed")
    mcp = Mcp(args.cli)
    try:
        mcp.initialize()
        run(lambda _command, tool, payload: mcp.call(tool, payload))
        print("MCP fixture passed")
    finally:
        mcp.close()


if __name__ == "__main__":
    main()
