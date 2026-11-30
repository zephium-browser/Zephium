import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (name) => readFileSync(new URL(name, import.meta.url), "utf8");
const AsyncFunction = (async () => {}).constructor;
const heap = new AsyncFunction("globalThis", source("heap.js"));
const scenario = new AsyncFunction(
  "step",
  "window",
  "location",
  "document",
  "setTimeout",
  "KeyboardEvent",
  "innerWidth",
  "innerHeight",
  "devicePixelRatio",
  source("scenario.js"),
);

test("the heap census counts shallow bytes by engine class and omits page-defined names", async () => {
  const snapshot = {
    version: 3,
    type: "Inspector",
    nodeClassNames: ["root", "Array", "PrivateName"],
    nodes: [0, 0, 0, 0, 11, 64, 1, 0, 14, 12, 2, 0],
  };
  let enabled = false;
  const globals = {
    WI: {
      heapManager: {
        enable() {
          enabled = true;
        },
      },
      assumingMainTarget: () => ({
        HeapAgent: {
          snapshot: async () => ({ snapshotData: JSON.stringify(snapshot) }),
        },
      }),
    },
  };
  const measured = JSON.parse(await heap(globals));
  assert.equal(enabled, true);
  assert.equal(measured.objects, 2);
  assert.equal(measured.bytes, 76);
  assert.deepEqual(measured.classes.Array, [1, 64]);
  assert.ok(!JSON.stringify(measured).includes("PrivateName"));
  snapshot.nodes.pop();
  assert.equal(await heap(globals), "null");
  assert.equal(await heap({}), "null");
});

test("commands require the bundled frame before accessing any desk or IPC", async () => {
  for (const href of ["https://example.com", "tauri://localhost/panel.html"]) {
    assert.equal(await scenario(0, null, { href }, null), "null");
  }
});

test("a second completed execution on the same objective counts as the second run", async () => {
  let submitted = false;
  const input = {
    focus() {},
    dispatchEvent(e) {
      if (e.type === "keydown" && e.metaKey) submitted = true;
    },
  };
  const desk = { querySelector: () => input, querySelectorAll: () => [] };
  const document = {
    querySelector: () => desk,
    querySelectorAll: () => [],
    getElementsByTagName: () => [],
    images: [],
  };
  const window = {
    __frameMemoryDesk: { profile: "p", id: "desk" },
    __TAURI_INTERNALS__: {
      async invoke(_command, { call }) {
        if (call.kind === "environment")
          return {
            reply: {
              reply: {
                snapshot: {
                  id: "desk",
                  elements: [
                    { reference: { kind: "objective", objective: "work" } },
                  ],
                },
              },
            },
          };
        return {
          reply: {
            projection: {
              executions: (submitted ? ["first", "second"] : ["first"]).map(
                (id) => ({ id, status: "completed" }),
              ),
            },
          },
        };
      },
    },
  };
  class Key {
    constructor(type, options) {
      this.type = type;
      Object.assign(this, options);
    }
  }
  const counts = JSON.parse(
    await scenario(
      22,
      window,
      { href: "tauri://localhost/browser.html" },
      document,
      queueMicrotask,
      Key,
      1440,
      900,
      2,
    ),
  );
  assert.equal(submitted, true);
  assert.equal(counts.step, 22);
});
