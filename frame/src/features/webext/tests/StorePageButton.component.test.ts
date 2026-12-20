import { afterEach, expect, inject, test } from "vitest";
import { cdp } from "vitest/browser";

declare module "vitest" {
  export interface ProvidedContext {
    storePageRuntime: string;
  }
}

const LISTING_ID = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
const OTHER_ID = "nngceckbapebfimnlniiiahkandclblb";

let frames: HTMLIFrameElement[] = [];

afterEach(() => {
  for (const frame of frames) frame.remove();
  frames = [];
});

async function mount(html: string) {
  const frame = document.createElement("iframe");
  frame.style.cssText =
    "position:fixed;left:0;top:0;width:800px;height:600px;border:0;background:white";
  frame.srcdoc = `<!doctype html><html><head><style>body{margin:0;font-family:sans-serif}</style></head><body>${html}</body></html>`;
  const loaded = new Promise<void>((resolve) => {
    frame.addEventListener("load", () => resolve(), { once: true });
  });
  document.body.append(frame);
  frames.push(frame);
  await loaded;
  const win = frame.contentWindow!;
  const fakeWindow: Record<string, unknown> = {};
  const loc = {
    protocol: "https:",
    hostname: "chromewebstore.google.com",
    port: "",
    pathname: `/detail/dark-reader/${LISTING_ID}`,
  };
  const realm = win as unknown as { Function: FunctionConstructor };
  const run = new realm.Function(
    "window",
    "top",
    "location",
    "document",
    inject("storePageRuntime"),
  );
  run(fakeWindow, fakeWindow, loc, win.document);
  const api = fakeWindow.__zephium_store_v1__ as {
    show: (state: { id: string; kind: string; label: string }) => void;
    poll: () => string;
  };
  return { win, doc: win.document, loc, api };
}

test("an English Add to Chrome beside the title becomes the in-place Zephium action", async () => {
  const { doc, api } = await mount(
    `<main><header><h1>Dark Reader</h1><button id="native" aria-label="Add to Chrome">Add to Chrome</button></header><div jscontroller="o2G9me">banner</div></main>`,
  );
  api.show({ id: LISTING_ID, kind: "add", label: "Add to Zephium" });
  const native = doc.getElementById("native")!;
  expect(native.hasAttribute("data-zephium-native")).toBe(true);
  expect(getComputedStyle(native).display).toBe("none");
  expect(getComputedStyle(doc.querySelector('[jscontroller="o2G9me"]')!).display).toBe("none");
  const host = doc.querySelector<HTMLElement>("[data-zephium-store]")!;
  expect(host).not.toBeNull();
  expect(host.hasAttribute("data-fallback")).toBe(false);
  expect(host.hidden).toBe(false);
  expect(host.parentElement).toBe(native.parentElement);
  expect(host.previousElementSibling).toBe(native);
  const rect = host.getBoundingClientRect();
  expect(rect.width).toBeGreaterThan(40);
  expect(rect.width).toBeLessThan(260);

  // The replacement holds after the listing's delayed re-checks too.
  await new Promise((done) => setTimeout(done, 250));
  expect(native.hasAttribute("data-zephium-native")).toBe(true);
  expect(getComputedStyle(native).display).toBe("none");
  expect(host.previousElementSibling).toBe(native);

  // A synthetic click is ignored; a real trusted click reports the listing.
  host.click();
  expect(api.poll()).toBe("");
  const frame = window.frameElement!.getBoundingClientRect();
  const box = host.getBoundingClientRect();
  const sx = frame.width / window.innerWidth;
  const sy = frame.height / window.innerHeight;
  const x = frame.left + (box.left + box.width / 2) * sx;
  const y = frame.top + (box.top + box.height / 2) * sy;
  // Vitest leaves CDPSession's shape untyped; the real browser session has send.
  const session = cdp() as unknown as {
    send(method: string, params: Record<string, unknown>): Promise<unknown>;
  };
  await session.send("Input.dispatchMouseEvent", {
    type: "mousePressed",
    x,
    y,
    button: "left",
    clickCount: 1,
  });
  await session.send("Input.dispatchMouseEvent", {
    type: "mouseReleased",
    x,
    y,
    button: "left",
    clickCount: 1,
  });
  await expect.poll(() => api.poll()).toBe(LISTING_ID);
  expect(api.poll()).toBe("");
});

test("the Indonesian Tambahkan ke Chrome and Hapus dari Chrome labels are matched", async () => {
  const add = await mount(
    `<main><div><h1>Dark Reader</h1><button id="native">Tambahkan ke Chrome</button></div></main>`,
  );
  add.api.show({ id: LISTING_ID, kind: "add", label: "Add to Zephium" });
  const addNative = add.doc.getElementById("native")!;
  expect(addNative.hasAttribute("data-zephium-native")).toBe(true);
  expect(getComputedStyle(addNative).display).toBe("none");
  expect(add.doc.querySelector<HTMLElement>("[data-zephium-store]")!.previousElementSibling).toBe(
    addNative,
  );

  const remove = await mount(
    `<main><div><h1>Dark Reader</h1><button id="native">Hapus dari Chrome</button></div></main>`,
  );
  remove.api.show({ id: LISTING_ID, kind: "remove", label: "Remove from Zephium" });
  const removeNative = remove.doc.getElementById("native")!;
  expect(removeNative.hasAttribute("data-zephium-native")).toBe(true);
  expect(getComputedStyle(removeNative).display).toBe("none");
  expect(
    remove.doc.querySelector<HTMLElement>("[data-zephium-store]")!.previousElementSibling,
  ).toBe(removeNative);
});

test("without a header action the button is a compact pill inside the page viewport", async () => {
  const { win, doc, loc, api } = await mount(`<main><p>No store action here</p></main>`);
  api.show({ id: LISTING_ID, kind: "add", label: "Add to Zephium" });
  const host = doc.querySelector<HTMLElement>("[data-zephium-store]")!;
  expect(host.hasAttribute("data-fallback")).toBe(true);
  expect(host.parentElement).toBe(doc.body);
  expect(getComputedStyle(host).position).toBe("fixed");
  const rect = host.getBoundingClientRect();
  expect(rect.left).toBeGreaterThanOrEqual(0);
  expect(rect.top).toBeGreaterThan(0);
  expect(rect.right).toBeLessThanOrEqual(win.innerWidth - 16 + 0.5);
  expect(rect.right).toBeGreaterThan(win.innerWidth - 16 - 4);
  expect(rect.bottom).toBeLessThanOrEqual(win.innerHeight - 16 + 0.5);
  expect(rect.width).toBeLessThan(320);
  expect(rect.width).toBeLessThan(win.innerWidth / 2);

  loc.pathname = `/detail/other/${OTHER_ID}`;
  api.show({ id: OTHER_ID, kind: "add", label: "Add to Zephium" });
  expect(host.hidden).toBe(false);

  loc.pathname = "/";
  doc.body.append(doc.createElement("span"));
  await expect.poll(() => host.hidden).toBe(true);
});
