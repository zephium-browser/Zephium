// Fixed steps evaluated only in the bundled QA main frame.
if (location.href !== "tauri://localhost/browser.html") return "null";
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const deadline = performance.now() + 118_000;
const until = async (test, seconds = 90) => {
  const end = Math.min(deadline, performance.now() + seconds * 1000);
  do {
    const result = await test();
    if (result) return result;
    await pause(250);
  } while (performance.now() < end);
  throw new Error("step did not settle");
};
const desk = await until(() => document.querySelector("main[data-desk]"), 10);
const field = () => desk.querySelector(".field textarea");
const invoke = window.__TAURI_INTERNALS__.invoke;
const type = async (words, agent) => {
  const input = await until(field, 5);
  input.focus();
  input.value = words;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await pause(0);
  input.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
      metaKey: agent,
    }),
  );
};
if (step === 0) {
  await until(() => field() && desk.querySelector(".ground canvas")?.width > 0);
  const scope = await invoke("home_snapshot");
  if (
    !scope?.desk ||
    scope.desk.summary?.empty === false ||
    scope.desk.pages.length ||
    scope.desk.assets.length ||
    scope.searches.length ||
    desk.querySelector("[data-work-request]")
  )
    throw new Error("select an empty QA desk");
  window.__frameMemoryDesk = { profile: scope.profile, id: scope.desk.id };
} else if (step === 21 || step === 22) {
  const { profile, id } = window.__frameMemoryDesk;
  const call = async (call) =>
    (await invoke("work_call", { expectedProfile: profile, call })).reply;
  const objects = async () => {
    const result = await call({
      kind: "environment",
      version: 1,
      request: { kind: "read_selected", id },
    });
    if (result.reply?.snapshot?.id !== id) throw new Error("desk changed");
    return result.reply.snapshot.elements.filter(
      (e) => e.reference.kind === "objective",
    );
  };
  const runs = async (work) => {
    const reply = await call({
      kind: "query",
      request: { version: 1, query: { kind: "projection", work } },
    });
    return reply.projection?.executions ?? [];
  };
  const existing = new Set();
  for (const { reference } of await objects())
    for (const run of await runs(reference.objective)) existing.add(run.id);
  await type(
    "Create a checklist with two items titled Memory sample " +
      (step - 20) +
      ".",
    true,
  );
  await until(async () => {
    for (const { reference } of await objects()) {
      const run = (await runs(reference.objective)).find(
        (candidate) => !existing.has(candidate.id),
      );
      if (!run) continue;
      if (
        ["failed", "cancelled", "interrupted", "needs_review"].includes(
          run.status,
        )
      )
        throw new Error("agent failed");
      if (run.status === "completed") return true;
    }
    await pause(1250);
  });
} else if (step === 23) {
  const pane = await until(() => desk.querySelector(".svelte-flow__pane"));
  const viewport = desk.querySelector(".svelte-flow__viewport");
  const box = pane.getBoundingClientRect();
  for (const [deltaX, deltaY, ctrlKey] of [
    [48, 36, false],
    [-48, -36, false],
    [0, -50, true],
    [0, 50, true],
  ]) {
    const before = getComputedStyle(viewport).transform;
    pane.dispatchEvent(
      new WheelEvent("wheel", {
        bubbles: true,
        cancelable: true,
        deltaX,
        deltaY,
        ctrlKey,
        clientX: box.x + box.width / 2,
        clientY: box.y + box.height / 2,
      }),
    );
    await until(() => getComputedStyle(viewport).transform !== before, 2);
    await pause(300);
  }
} else {
  const hosts = [
    "apple.com",
    "wikipedia.org",
    "nasa.gov",
    "mozilla.org",
    "microsoft.com",
    "github.com",
    "bbc.com",
    "adobe.com",
    "nytimes.com",
    "nationalgeographic.com",
  ];
  const index = step < 21 ? step - 1 : step - 24;
  const words =
    "site:" + hosts[index % 10] + (step <= 10 ? " news" : " articles");
  const radio = desk.querySelector("[data-field-dock] [role=radio]");
  if (radio?.getAttribute("aria-checked") === "false") radio.click();
  await pause(0);
  const plates = () => [...desk.querySelectorAll(".map .root .plate")];
  const searchNode = (plate) => plate.closest(".svelte-flow__node")?.dataset.id;
  const previous = new Set(plates().map(searchNode));
  await type(words, false);
  await until(() =>
    plates().some((plate) => {
      if (
        !searchNode(plate) ||
        previous.has(searchNode(plate)) ||
        plate.querySelector(".query .text")?.textContent !== words ||
        plate.getAttribute("aria-busy") === "true"
      )
        return false;
      if (plate.querySelector(".failure")) throw new Error("search failed");
      const map = plate.closest(".map");
      return (
        !!map?.querySelector("[data-piece]") &&
        !!map.querySelector("[aria-live]")?.textContent.trim()
      );
    }),
  );
}
await pause(1500);
let canvasBytes = 0;
for (const c of document.querySelectorAll("canvas"))
  canvasBytes += c.width * c.height * 4;
return JSON.stringify({
  step,
  width: innerWidth,
  height: innerHeight,
  dpr: devicePixelRatio,
  nodes: document.getElementsByTagName("*").length,
  images: document.images.length,
  canvases: document.getElementsByTagName("canvas").length,
  canvasBytes,
  maps: desk.querySelectorAll(".map").length,
  pieces: desk.querySelectorAll("[data-piece]").length,
  tabElements: document.querySelectorAll("[data-zephium-tab-id]").length,
});
