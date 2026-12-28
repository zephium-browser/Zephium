import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

function documentWith(secure, topFrame = true) {
    const sent = [];
    const document = new EventTarget();
    const env = {
        location: {protocol: "https:"}, isSecureContext: secure,
        document, navigator: {userActivation: {isActive: false}},
        Event, EventTarget, CustomEvent, queueMicrotask, setTimeout() {},
        webkit: {messageHandlers: {zephiumNotice: {postMessage(data) {
            sent.push(JSON.parse(data));
        }}}}
    };
    env.top = topFrame ? env : {};
    env.window = env.self = env;
    for (const name of ["relay", "page"]) {
        const path = new URL("../crates/zephium-engine/src/host/notices/" + name + ".js", import.meta.url);
        vm.runInNewContext(readFileSync(path, "utf8"), env);
    }
    return {env, sent};
}

assert.equal(documentWith(false).env.Notification, undefined);
assert.equal(documentWith(true, false).env.Notification, undefined);
const {env, sent} = documentWith(true);
const Notice = env.Notification;
assert.equal(await Notice.requestPermission(), "default");
assert.deepEqual(sent, []);
env.navigator.userActivation.isActive = true;
const grant = Notice.requestPermission();
assert.deepEqual(sent, [["ask"]]);
env.__zephiumNoticeResult(0,"granted");
assert.equal(await grant,"granted");
const burst = Array.from({length:100}, (_,i) => new Notice("Page " + i,
    {body:"<a>plain</a>", icon:"https://elsewhere.test/unused"}));
await Promise.resolve();
assert.equal(sent.length, 2);
assert.deepEqual(sent.filter(row => row[0] === "show"), [["show",100,"Page 99","<a>plain</a>"]]);
const actions = [];
burst[99].onclick = () => actions.push("click");
burst[99].onclose = () => actions.push("close");
env.__zephiumNoticeResult(99, "click");
env.__zephiumNoticeResult(100, "click");
env.__zephiumNoticeResult(100, "close");
env.__zephiumNoticeResult(100, "click");
await Promise.resolve();
assert.deepEqual(actions, ["click","close"]);
const another = new Notice("more");
await Promise.resolve();
another.close();
assert.deepEqual(sent.at(-1), ["close",101]);

// The event handler attribute and addEventListener are independent registrations.
const notice = new Notice("Updates");
await Promise.resolve();
const clicks = [];
function shared(event) {
    clicks.push([this, event.type]);
}
notice.addEventListener("click", shared);
notice.onclick = shared;
assert.equal(notice.onclick, shared);
notice.dispatchEvent(new Event("click"));
assert.deepEqual(clicks, [[notice, "click"], [notice, "click"]]);
notice.onclick = null;
assert.equal(notice.onclick, null);
notice.dispatchEvent(new Event("click"));
assert.equal(clicks.length, 3);

// Replacing the handler keeps its original position in the listener list.
const order = [];
notice.onshow = () => order.push("old");
notice.addEventListener("show", () => order.push("listener"));
notice.onshow = () => order.push("new");
notice.dispatchEvent(new Event("show"));
assert.deepEqual(order, ["new", "listener"]);

// Only a literal false from the attribute cancels a cancelable event.
notice.onclick = () => false;
assert.equal(notice.dispatchEvent(new Event("click", {cancelable: true})), false);
assert.equal(notice.dispatchEvent(new Event("click")), true);
notice.onclick = () => 0;
assert.equal(notice.dispatchEvent(new Event("click", {cancelable: true})), true);

// Clicks delivered through the native bridge are cancelable, unlike show events.
const bridge = documentWith(true).env;
bridge.__zephiumNoticeResult(0, "granted");
const delivered = new bridge.Notification("Delivery");
await Promise.resolve();
const received = [];
for (const kind of ["show", "click"]) {
    delivered["on" + kind] = () => false;
    delivered.addEventListener(kind, event => received.push([event.type, event.defaultPrevented]));
    bridge.__zephiumNoticeResult(1, kind);
}
assert.deepEqual(received, [["show", false], ["click", true]]);
