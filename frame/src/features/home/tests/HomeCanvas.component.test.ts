import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { Rect, Viewport } from "$shared/canvas";
import type { HomeModel } from "$domain/home";
import { todayWire } from "$shared/testing/home-scenes";
import { entry, first, mapEntries, placed, wirePlace, wireSearch } from "$shared/testing/home-wire";
import CanvasStage from "./CanvasStage.svelte";
import * as fixture from "./fixtures";
import { iconImage, pictured } from "./pictures";
import type { HomeIntent } from "../lib/intent";
import { AXIS, layout } from "../lib/layout";
import { clearOfTop } from "../lib/view";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workReleaseMemory: async () => true });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const nodes = () => document.querySelectorAll(".svelte-flow__node");
const stop = (id: string) =>
  document.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`);
const at = () => document.activeElement?.getAttribute("data-canvas-stop");

async function mount(
  home: HomeModel,
  props: Record<string, unknown> = {},
  height = 900,
  width = 1440,
) {
  await page.viewport(width, height);
  const intents: HomeIntent[] = [];
  let enter: (() => void) | undefined;
  const selections: (readonly string[])[] = [];
  const screen = await render(CanvasStage, {
    home,
    onintent: (intent: HomeIntent) => intents.push(intent),
    onready: (ready: () => void) => (enter = ready),
    ...props,
  });
  await expect.poll(() => nodes().length, { timeout: 10_000 }).toBeGreaterThan(2);
  return { screen, intents, selections, enter: () => enter?.() };
}

const settle = () => new Promise((done) => setTimeout(done, 600));
const running = () =>
  document.getAnimations().filter((motion) => motion.playState === "running").length;
const twice = (element: HTMLElement) =>
  element.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
const docs = new Set(["q-stripe/documentation"]);

test("a click selects, a double click opens, and every intent names ids only", async () => {
  const { intents } = await mount(
    fixture.home([fixture.large(), fixture.grinders()], { unfolded: docs }),
  );
  expect(intents).toEqual([]);
  for (const id of ["p:q-stripe/0/pricing", "p:q-stripe/0", "s:q-stripe", "a:q-stripe/1"])
    stop(id)!.click();
  expect(intents).toEqual([]);
  await expect.poll(() => stop("a:q-stripe/1")!.getAttribute("aria-pressed")).toBe("true");
  expect(stop("p:q-stripe/0")!.getAttribute("aria-pressed")).toBe("false");
  for (const id of [
    "p:q-stripe/0/pricing",
    "p:q-stripe/0",
    "r:q-stripe",
    "a:q-stripe/1",
    "p:q-stripe/0/action:act1",
    "i:q-stripe/documentation/docs3",
  ])
    twice(stop(id)!);
  // "More" is a plain control: one click does what it says.
  stop("i:q-stripe/documentation/more")!.click();
  stop("e:q-stripe/0/git_hub")!.click();
  expect(intents).toEqual([
    { kind: "row", search: "q-stripe", row: "pricing" },
    { kind: "site", search: "q-stripe", place: "0" },
    { kind: "results", search: "q-stripe" },
    { kind: "result", search: "q-stripe", result: "1" },
    { kind: "row", search: "q-stripe", row: "act1" },
    { kind: "row", search: "q-stripe", row: "docs3" },
    { kind: "row", search: "q-stripe", row: "documentation" },
    { kind: "social", search: "q-stripe", place: "0", network: "git_hub" },
  ]);
  expect(JSON.stringify(intents)).not.toMatch(/https?:|\.com/u);
});

test("several things are selected with a key held, light their lines, and Escape lets go first", async () => {
  const selections: (readonly string[])[] = [];
  const { intents } = await mount(fixture.home([fixture.large()]), {
    onselect: (ids: readonly string[]) => selections.push(ids),
  });
  stop("p:q-stripe/0/pricing")!.click();
  stop("a:q-stripe/2")!.dispatchEvent(
    new MouseEvent("click", { bubbles: true, shiftKey: true, detail: 1 }),
  );
  await expect.poll(() => selections.at(-1)).toEqual(["p:q-stripe/0/pricing", "a:q-stripe/2"]);
  const cable = document.querySelector<SVGGElement>(".lines > .cable")!;
  expect(cable.querySelectorAll(":scope > path").length).toBeGreaterThan(1);
  expect(getComputedStyle(cable).opacity).toBe(
    getComputedStyle(cable).getPropertyValue("--home-line-strength").trim(),
  );
  const lit = [...document.querySelectorAll<SVGPathElement>(".lines .lit")];
  expect(lit).toHaveLength(4);
  for (const path of lit) {
    const d = path.getAttribute("d");
    expect(d).toMatch(/^M [-\d.]+,[-\d.]+ [CL] /u);
    const strokes = [...path.parentElement!.querySelectorAll("path:not(.lit)")];
    expect(strokes.filter((stroke) => stroke.getAttribute("d") === d)).toHaveLength(1);
  }
  stop("a:q-stripe/2")!.dispatchEvent(
    new MouseEvent("click", { bubbles: true, metaKey: true, detail: 1 }),
  );
  await expect.poll(() => selections.at(-1)).toEqual(["p:q-stripe/0/pricing"]);
  stop("p:q-stripe/0/pricing")!.focus();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => selections.at(-1)).toEqual([]);
  expect(intents).toEqual([]);
  await userEvent.keyboard("{Escape}");
  expect(intents).toEqual([{ kind: "field" }]);
});

test("the arrows walk the tree: right to children, left to the parent, up and down among siblings", async () => {
  const { intents, enter } = await mount(
    fixture.home([fixture.large(), fixture.raycast()], { unfolded: docs }),
  );
  expect(stop("p:q-stripe/0/pricing")!.tabIndex).toBe(0);
  enter();
  await expect.poll(at).toBe("p:q-stripe/0/pricing");

  await userEvent.keyboard("{ArrowRight}");
  expect(intents.at(-1)).toEqual({ kind: "inside", search: "q-stripe", row: "pricing" });
  // Pricing has an opened page beside it: right goes to it once its inside is asked.
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("p:q-stripe/0/documentation");
  await userEvent.keyboard("{ArrowRight}");
  await expect.poll(at).toBe("i:q-stripe/documentation/docs0");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("i:q-stripe/documentation/docs1");
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(at).toBe("p:q-stripe/0/documentation");
  await userEvent.keyboard("{ArrowLeft}");
  expect(intents.at(-1)).toEqual({ kind: "fold", search: "q-stripe", row: "documentation" });
  await userEvent.keyboard("{Enter}");
  expect(intents.at(-1)).toEqual({ kind: "row", search: "q-stripe", row: "documentation" });

  stop("p:q-stripe/0/payments")!.focus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(at).toBe("p:q-stripe/0");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("e:q-stripe/0/twitter");
  await userEvent.keyboard("{ArrowRight}");
  await expect.poll(at).toBe("e:q-stripe/0/git_hub");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("a:q-stripe/0");
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(at).toBe("r:q-stripe");
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(at).toBe("s:q-stripe");
  // The earlier request is folded below the one in front.
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("s:q-raycast");
  await userEvent.keyboard("{Escape}");
  expect(intents.at(-1)).toEqual({ kind: "field" });
});

test("a menu section shows what the site holds under it, asking for nothing", async () => {
  const { intents } = await mount(fixture.today());
  const developers = stop("p:q-payments/0/developers")!;
  expect(stop("i:q-payments/developers/developers0")).toBeNull();
  expect(developers.getAttribute("aria-expanded")).toBe("false");
  twice(developers);
  await expect.poll(() => stop("i:q-payments/developers/developers6")).not.toBeNull();
  expect(stop("i:q-payments/developers/developers7")).toBeNull();
  expect(developers.getAttribute("aria-expanded")).toBe("true");
  expect(document.querySelector(".lines .reading")).toBeNull();
  stop("i:q-payments/developers/more")!.click();
  await expect.poll(() => stop("i:q-payments/developers/developers7")).not.toBeNull();
  twice(stop("i:q-payments/developers/developers1")!);
  expect(intents).toEqual([{ kind: "row", search: "q-payments", row: "developers1" }]);
  developers.focus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(() => stop("i:q-payments/developers/developers0")).toBeNull();
  await userEvent.keyboard("{ArrowRight}");
  await expect.poll(() => stop("i:q-payments/developers/developers0")).not.toBeNull();
  expect(intents).toHaveLength(1);
});

test("the sections past the main ones show in place, asking for nothing", async () => {
  const { intents } = await mount(fixture.home([fixture.large()]));
  expect(stop("p:q-stripe/0/m0")).toBeNull();
  expect(stop("p:q-stripe/0/more")!.textContent).toContain("20 more");
  stop("p:q-stripe/0/more")!.click();
  await expect.poll(() => stop("p:q-stripe/0/m19")).not.toBeNull();
  expect(stop("p:q-stripe/0/more")!.textContent).toContain("Fewer");
  expect(intents).toEqual([]);
});

test("a section being read shows the one thinking motion, then its children or why it could not be", async () => {
  const unread = mapEntries(fixture.large(), (one) =>
    one.id === "documentation" ? { ...one, read: null } : one,
  );
  const { screen } = await mount(fixture.home([unread], { unfolded: docs, waiting: docs }));
  const section = () => stop("p:q-stripe/0/documentation")!;
  await expect.poll(() => section().getAttribute("aria-busy")).toBe("true");
  expect(section().querySelector(".shimmer")).not.toBeNull();
  expect(document.querySelector(".lines .reading")).not.toBeNull();

  await screen.rerender({
    home: fixture.home([unread], {
      unfolded: docs,
      refused: new Map([["q-stripe/documentation", "blocked"]]),
    }),
  });
  await expect.poll(() => section().getAttribute("aria-busy")).toBe("false");
  const why = document.getElementById(section().getAttribute("aria-describedby")!);
  expect(why?.textContent).toContain("does not allow");
  expect(document.querySelector(".lines .refused")).not.toBeNull();
  section().dispatchEvent(new PointerEvent("pointerenter"));
  await expect
    .poll(() => document.querySelector(".hover")?.textContent ?? "")
    .toContain("does not allow");

  await screen.rerender({ home: fixture.largeOpen() });
  await expect.poll(() => stop("i:q-stripe/documentation/docs11")).not.toBeNull();
  expect(document.querySelector(".lines .reading, .lines .refused")).toBeNull();
});

test("resting on a node says what it is from what is held, and asks for nothing", async () => {
  const { intents } = await mount(fixture.home([fixture.large()]));
  stop("p:q-stripe/0/pricing")!.dispatchEvent(new PointerEvent("pointerenter"));
  await expect
    .poll(() => document.querySelector(".hover")?.textContent ?? "")
    .toContain("Standard");
  stop("p:q-stripe/0/pricing")!.dispatchEvent(new PointerEvent("pointerleave"));
  await expect.poll(() => document.querySelector(".hover")).toBeNull();
  // Moving on while one was just showing shows the next at once.
  stop("a:q-stripe/3")!.dispatchEvent(new PointerEvent("pointerenter"));
  await expect
    .poll(() => document.querySelector(".hover")?.textContent ?? "", { timeout: 100, interval: 10 })
    .toContain("youtube.com");
  expect(intents).toEqual([]);
});

test("never a node with no name: a side with no site is not drawn, its results are", async () => {
  const model = fixture.quietFailures();
  await mount({ ...model, today: { ...model.today, entries: model.today.entries.slice(1, 2) } });
  expect(stop("p:q-browsers/0")).toBeNull();
  expect(stop("p:q-browsers/1")).toBeNull();
  expect(stop("a:q-browsers/2")).not.toBeNull();
  for (const element of document.querySelectorAll("[data-canvas-stop]"))
    expect(
      element.getAttribute("aria-label")?.trim() || element.textContent?.trim(),
      element.getAttribute("data-canvas-stop")!,
    ).toBeTruthy();
});

test("a site that could not be read says so quietly, with why and a way to open it", async () => {
  const { intents } = await mount(fixture.quietFailures());
  const site = stop("p:q-failed/0")!;
  expect(site.textContent).toContain("Could not be read");
  expect(document.getElementById(site.getAttribute("aria-describedby")!)?.textContent).toContain(
    "does not allow",
  );
  site.parentElement!.querySelector<HTMLElement>(".open")!.click();
  expect(intents).toEqual([{ kind: "site", search: "q-failed", place: "0" }]);
  expect(document.querySelector('[role="alert"]')).toBeNull();
});

test("results that could not be read say why on their own node", async () => {
  const model = fixture.quietFailures();
  await mount({ ...model, today: { ...model.today, entries: model.today.entries.slice(2) } });
  const results = stop("r:q-blocked")!;
  expect(results.textContent).toContain("could not be read");
  results.dispatchEvent(new PointerEvent("pointerenter"));
  await expect.poll(() => document.querySelector(".hover")?.textContent ?? "").toContain("person");
});

test("pages opened from a search grow on the branch they came from", async () => {
  await mount(fixture.openedPages());
  const parent = (id: string) => stop(id)!.closest(".svelte-flow__node")!;
  const x = (id: string) => parent(id).getBoundingClientRect().x;
  expect(x("o:q-stripe/1")).toBeGreaterThan(x("p:q-stripe/0"));
  expect(x("o:q-stripe/0")).toBeGreaterThan(x("p:q-stripe/0/pricing"));
  expect(x("o:q-stripe/2")).toBeGreaterThan(x("a:q-stripe/1"));
  expect(x("o:q-stripe/3")).toBeGreaterThan(x("i:q-stripe/documentation/docs8"));
});

test("pictureless results and sites show rows without a drawn page face", async () => {
  await mount(fixture.home([fixture.large()]));
  for (const id of ["r:q-stripe", "p:q-stripe/0"]) {
    const row = stop(id)!;
    expect(row.classList.contains("row")).toBe(true);
    expect(row.querySelector(".sheet")).toBeNull();
    expect(row.querySelector(".caption")?.textContent?.trim()).toBeTruthy();
  }
});

test("a picture that does not load leaves the site's mark, never a broken image", async () => {
  const model = pictured(fixture.home([fixture.large()]));
  const broken: HomeModel = {
    ...model,
    today: {
      ...model.today,
      entries: model.today.entries.map((one) =>
        one.kind === "place"
          ? { ...one, place: { ...one.place, picture: "data:image/png;base64,AAAA" } }
          : one,
      ),
    },
  };
  await mount(broken, { icon: iconImage });
  const site = stop("p:q-stripe/0")!;
  await expect.poll(() => site.querySelector(".sheet .blank")).not.toBeNull();
  expect(site.querySelector("canvas.picture")).toBeNull();
  for (const image of document.querySelectorAll<HTMLImageElement>(".home-canvas img"))
    expect(image.classList.contains("engine-mark")).toBe(true);
});

test("a still tree runs no timer and no animation", async () => {
  await mount(fixture.home([fixture.large(), fixture.raycast()]));
  await settle();
  await expect.poll(running, { timeout: 4000 }).toBe(0);
  const timers = vi.spyOn(window, "setTimeout");
  const intervals = vi.spyOn(window, "setInterval");
  const frames = vi.spyOn(window, "requestAnimationFrame");
  await new Promise((done) => setTimeout(done, 1500));
  expect(timers).toHaveBeenCalledTimes(1);
  expect(intervals).not.toHaveBeenCalled();
  expect(frames).not.toHaveBeenCalled();
});

test("what arrives after the desk is drawn rises in and its line draws once; reduced motion keeps it still", async () => {
  const { screen } = await mount(fixture.home([fixture.arriving(2)]));
  expect(document.querySelector('[role="status"]')?.textContent).toContain("vercel.com");
  expect(document.querySelectorAll(".arrive")).toHaveLength(0);
  await screen.rerender({ home: fixture.home([fixture.arriving(5)]) });
  await expect.poll(() => document.querySelectorAll(".section.arrive").length).toBe(3);
  expect(document.querySelectorAll(".lines .grow").length).toBe(3);
  const arriving = document.querySelector<HTMLElement>(".section.arrive")!;
  const entrance = arriving.getAnimations().find((motion) => motion instanceof CSSAnimation);
  expect(entrance).toBeDefined();
  if (entrance) {
    entrance.pause();
    entrance.currentTime = 0;
    expect(getComputedStyle(arriving).opacity).toBe("1");
    entrance.play();
  }
  const moving = () =>
    document
      .getAnimations()
      .filter(
        (motion) =>
          motion.playState === "running" &&
          !((motion.effect as KeyframeEffect | null)?.target as Element | null)?.closest(
            ".shimmer",
          ),
      ).length;
  await expect.poll(moving, { timeout: 4000 }).toBe(0);
  document.documentElement.dataset.reduceMotion = "true";
  try {
    await screen.rerender({ home: fixture.home([fixture.arriving(7)]) });
    await expect.poll(() => document.querySelectorAll(".section").length).toBe(7);
    await expect.poll(running).toBe(0);
  } finally {
    delete document.documentElement.dataset.reduceMotion;
  }
});

test("only what is near the view is in the page", async () => {
  await mount(fixture.busy());
  await expect.poll(() => stop("s:t-21")).toBeNull();
  const drawn = document.querySelectorAll("[data-canvas-stop]").length;
  expect(drawn).toBeGreaterThan(5);
  expect(drawn).toBeLessThan(150);
  expect(stop("s:q-payments")).not.toBeNull();
});

test("opening a folded search replaces the tree in front, whether it was asked today or earlier", async () => {
  const newest = { ...fixture.grinders(), at_ms: fixture.NOW - 60_000 };
  const { intents } = await mount(fixture.home([newest, fixture.raycast(), fixture.compare()]));
  const raycast = stop("s:q-raycast")!;
  expect(raycast.getAttribute("aria-expanded")).toBe("false");
  expect(stop("r:q-grinders")).not.toBeNull();
  expect(stop("p:q-raycast/0")).toBeNull();
  raycast.click();
  await expect.poll(() => stop("p:q-raycast/0")).not.toBeNull();
  expect(stop("r:q-grinders")).toBeNull();

  await expect.poll(() => stop("s:q-compare")?.getAttribute("aria-expanded")).toBe("false");
  stop("s:q-compare")!.click();
  await expect.poll(() => stop("p:q-compare/0")).not.toBeNull();
  expect(stop("p:q-raycast/0")).toBeNull();
  expect(intents).toEqual([]);
});

test("a folded search stands as a folded map's chip: a mark, its words, then its sites' own marks", async () => {
  const newest = { ...fixture.arriving(2), at_ms: fixture.NOW - 60_000 };
  const grinders = fixture.grinders();
  const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
  const raycast = fixture.raycast();
  await mount(fixture.home([newest, grinders, raycast]));
  for (const [id, wire, marks] of [
    ["s:q-grinders", grinders, 3],
    ["s:q-raycast", raycast, 1],
  ] as const) {
    const chip = stop(id)!;
    expect(chip.firstElementChild?.matches(".engine-mark, .glyph")).toBe(true);
    expect(chip.querySelector(".text")?.textContent).toBe(wire.text);
    // Each site by its own picture or a quiet globe, never a letter.
    const parts = [...chip.querySelectorAll(".marks > *")];
    expect(parts).toHaveLength(marks);
    for (const part of parts) expect(part.textContent?.trim()).toBe("");
    expect(chip.textContent).not.toContain(clock.format(new Date(wire.at_ms!)));
    expect(chip.parentElement!.style.blockSize).toBe("40px");
    expect(getComputedStyle(chip).borderRadius).not.toBe("0px");
  }
});

test("site profiles use 17px icons with the secondary-label colour", async () => {
  await mount(fixture.home([fixture.raycast()]));
  const icon = stop("e:q-raycast/0/twitter")!.querySelector("svg")!;
  expect(icon.getAttribute("width")).toBe("17");
  expect(icon.getAttribute("height")).toBe("17");
  const reference = document.createElement("span");
  reference.style.color = "var(--color-label-secondary)";
  icon.closest(".site")!.append(reference);
  try {
    expect(getComputedStyle(icon).color).toBe(getComputedStyle(reference).color);
  } finally {
    reference.remove();
  }
});

test("a request or an address is removed with Delete, a request also by its quiet control", async () => {
  const { intents } = await mount(fixture.home(todayWire().slice(2, 4)));
  stop("s:q-raycast")!.focus();
  await userEvent.keyboard("{Delete}");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(at).toBe("t:t-gh");
  await userEvent.keyboard("{Backspace}");
  document.querySelector<HTMLElement>('[aria-label="Remove raycast pro from Home"]')!.click();
  expect(intents).toEqual([
    { kind: "forget", search: "q-raycast" },
    { kind: "forget", search: "t-gh" },
    { kind: "forget", search: "q-raycast" },
  ]);
});

test("returning to a search marks the section its page was opened from and starts there", async () => {
  const { enter } = await mount(fixture.today(), {
    marked: { search: "q-payments", entry: "developers" },
  });
  const developers = stop("p:q-payments/0/developers")!;
  expect(developers.getAttribute("aria-current")).toBe("true");
  expect(stop("p:q-payments/0/pricing")!.getAttribute("aria-current")).toBeNull();
  enter();
  await expect.poll(() => document.activeElement).toBe(developers);
});

test("page text is shown as text, never as markup", async () => {
  const hostile = wireSearch({
    id: "q-hostile",
    text: '<img src=x onerror="alert(1)">',
    at: fixture.NOW - 60_000,
    changes: [
      first(1, { title: "<script>alert(1)</script>", host: "raycast.com" }),
      placed(
        2,
        wirePlace({
          title: "<script>alert(1)</script>",
          host: "raycast.com",
          rows: [entry("x", '<a href="https://evil.example">Click</a>‮epyt')],
        }),
      ),
    ],
  });
  await mount(fixture.home([hostile]));
  const canvas = document.querySelector(".home-canvas")!;
  expect(canvas.querySelector("img:not(.engine-mark), script, a[href]")).toBeNull();
  expect(canvas.textContent).toContain("<script>alert(1)</script>");
  expect(canvas.textContent).not.toContain("‮");
});

function lanesOf(model: HomeModel, lead: string) {
  return layout([model.today, ...model.earlier], model.today.key, {
    expanded: new Set(),
    open: [lead],
    lead,
    shown: new Set(),
    marked: null,
  }).lanes;
}

test("the first view ignores rest with a lead and places it 40 percent down the spare room", async () => {
  const model = fixture.home([fixture.raycast()]);
  const { box } = lanesOf(model, "q-raycast")["q-raycast"]!;
  const inset = { top: 72, bottom: 28 };
  const height = 900;
  const views: Viewport[] = [];
  await mount(
    model,
    { inset, rest: 462, onviewport: (view: Viewport) => views.push(view) },
    height,
  );
  const top = inset.top + 24;
  const space = height - inset.bottom - 24 - top;
  await expect.poll(() => views.at(-1)!.zoom).toBe(1);
  await expect.poll(() => views.at(-1)!.y + box.y).toBeCloseTo(top + (space - box.height) * 0.4);
  expect(views.at(-1)!.y + box.y + box.height).toBeLessThanOrEqual(height - inset.bottom);
});

test.each([
  { width: 1440, left: 720 - AXIS },
  { width: 400, left: 48 },
])(
  "the first view puts the folded trail at rest and clamps its left edge at $width px",
  async ({ width, left }) => {
    const rest = 360;
    const height = 600;
    const views: Viewport[] = [];
    const work: (Rect | null)[] = [];
    const { screen } = await mount(
      fixture.home(fixture.earlierWire()),
      {
        rest,
        onviewport: (view: Viewport) => views.push(view),
        onwork: (box: Rect | null) => work.push(box),
      },
      height,
      width,
    );
    await expect.poll(() => (views.at(-1)?.y ?? 0) + (work.at(-1)?.y ?? 0)).toBe(rest);
    expect(views.at(-1)!.zoom).toBe(1);
    expect(views.at(-1)!.x + work.at(-1)!.x).toBe(left);

    const canvas = screen.container.querySelector<HTMLElement>(".home-canvas")!;
    const heading = canvas.querySelector<HTMLElement>(".day h2")!;
    await expect
      .poll(() => {
        const box = heading.getBoundingClientRect();
        return box.x + box.width / 2 - canvas.getBoundingClientRect().x;
      })
      .toBeCloseTo(left + AXIS, 0);
    expect(getComputedStyle(heading).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  },
);

function panCanvas() {
  document
    .querySelector(".svelte-flow__pane")!
    .dispatchEvent(new WheelEvent("wheel", { deltaY: 120, bubbles: true, cancelable: true }));
}

test("resting returns the panned camera to the trail and lets it follow the next lead", async () => {
  const earlier = fixture.earlierWire();
  const rest = 360;
  const views: Viewport[] = [];
  const { screen } = await mount(fixture.home(earlier), {
    rest,
    onviewport: (view: Viewport) => views.push(view),
  });
  const lastView = () => views.at(-1);
  await expect.poll(() => lastView()?.y).toBe(rest);
  const resting = lastView()!;
  panCanvas();
  await expect.poll(() => lastView()?.y).not.toBe(resting.y);

  await screen.rerender({ rested: 1 });
  await expect.poll(lastView).toEqual(resting);

  const home = fixture.home([fixture.stripe(), ...earlier]);
  const { box } = lanesOf(home, "q-payments")["q-payments"]!;
  await screen.rerender({ home });
  await expect.poll(() => lastView()!.x + box.x * lastView()!.zoom).toBeCloseTo(48);
});

test("framing clears a neighbour from the field band when the lead's foot still fits", async () => {
  const model = fixture.quietFailures();
  const before = {
    ...model,
    today: { ...model.today, entries: [model.today.entries[0]!, model.today.entries[2]!] },
  };
  const lanes = lanesOf(before, "q-blocked");
  const { box } = lanes["q-blocked"]!;
  const above = lanes["q-failed"]!.box;
  const inset = { top: 72, bottom: 28 };
  const height = inset.top + inset.bottom + 48 + box.height + 110;
  const views: Viewport[] = [];
  await mount(before, { inset, onviewport: (view: Viewport) => views.push(view) }, height);
  const folded = stop("s:q-blocked")!;
  expect(folded.getAttribute("aria-expanded")).toBe("false");
  folded.click();
  await expect.poll(() => views.at(-1)!.y + above.y).toBeCloseTo(inset.top);
  const view = views.at(-1)!;
  expect(view.zoom).toBe(1);
  expect(view.y + box.y + box.height).toBeLessThanOrEqual(height - inset.bottom);
});

test("framing a tall lead skips tidying a neighbour when the shift would cut off the lead's foot", async () => {
  const stripe = fixture.large();
  const model = fixture.home([{ ...fixture.raycast(), at_ms: stripe.at_ms! + 60_000 }, stripe]);
  const lanes = lanesOf(model, "q-stripe");
  const { box } = lanes["q-stripe"]!;
  const above = lanes["q-raycast"]!.box;
  const inset = { top: 72, bottom: 28 };
  const top = inset.top + 24;
  const space = Math.round(box.height * 0.9);
  const height = top + space + 24 + inset.bottom;
  const zoom = space / box.height;
  const expected = { x: 48, y: top - box.y * zoom, zoom };
  const tidied = clearOfTop(expected, box, [above], inset.top + 12, inset.top);
  expect(tidied.y + (box.y + box.height) * zoom).toBeGreaterThan(height - inset.bottom);

  const views: Viewport[] = [];
  await mount(model, { inset, onviewport: (view: Viewport) => views.push(view) }, height);
  const folded = stop("s:q-stripe")!;
  expect(folded.getAttribute("aria-expanded")).toBe("false");
  folded.click();
  await expect.poll(() => views.at(-1)!.zoom).toBeCloseTo(zoom, 5);
  await expect.poll(() => views.at(-1)!.y).toBeCloseTo(expected.y);
  expect(views.at(-1)!.y + (box.y + box.height) * zoom).toBeLessThanOrEqual(height - inset.bottom);
});

test("the lead's foot fits when the tree at minimum zoom fits between the insets", async () => {
  const inset = { top: 72, bottom: 28 };
  const model = fixture.home([fixture.large()]);
  const { box } = lanesOf(model, "q-stripe")["q-stripe"]!;
  const height = Math.ceil(box.height * 0.8) + inset.top + inset.bottom + 4;
  const views: Viewport[] = [];
  await mount(model, { inset, onviewport: (view: Viewport) => views.push(view) }, height);
  await expect.poll(() => views.at(-1)!.zoom).toBeCloseTo(0.8, 5);
  const view = views.at(-1)!;
  expect(view.y + box.y * view.zoom).toBeGreaterThanOrEqual(inset.top);
  expect(view.y + (box.y + box.height) * view.zoom).toBeLessThanOrEqual(height - inset.bottom);
});

test("the camera stops zooming out at 0.8 when a tree cannot fit at that scale", async () => {
  const inset = { top: 72, bottom: 28 };
  const model = fixture.home([fixture.large()]);
  const { box } = lanesOf(model, "q-stripe")["q-stripe"]!;
  const height = Math.ceil(box.height * 0.7) + inset.top + inset.bottom + 48;
  const views: Viewport[] = [];
  await mount(model, { inset, onviewport: (view: Viewport) => views.push(view) }, height);
  await expect.poll(() => views.at(-1)!.zoom).toBeCloseTo(0.8, 5);
});

test("the stage can follow where the desk is seen from as it pans", async () => {
  const views: { x: number; y: number; zoom: number }[] = [];
  await mount(fixture.home([fixture.large()]), {
    onviewport: (view: Viewport) => views.push(view),
  });
  await expect.poll(() => views.length).toBeGreaterThan(0);
  const before = views.at(-1)!;
  panCanvas();
  await expect.poll(() => views.at(-1)!.y).not.toBe(before.y);
  expect(views.at(-1)!.zoom).toBe(before.zoom);
});
