import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { DeskCard } from "$domain/desks";
import DeskDay from "../components/DeskDay.svelte";

const state = vi.hoisted(() => ({
  ready: true,
  all: [] as DeskCard[],
  open: vi.fn(),
  native: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ blockerStats: state.native, timeCall: state.native });
});
vi.mock("$domain/desks", async (original) => ({
  ...(await original<typeof import("$domain/desks")>()),
  desks: {
    get ready() {
      return state.ready;
    },
    get all() {
      return state.all;
    },
    get current() {
      return state.all.find((one) => one.front) ?? null;
    },
    open: state.open,
  },
}));

const DAY = 86_400_000;
const NOW = new Date(2026, 10, 29, 20, 0).getTime();
function desk(id: string, extra: Partial<DeskCard> = {}): DeskCard {
  return {
    id,
    revision: "1",
    name: `Desk ${id}`,
    titled: true,
    requests: [],
    searches: 1,
    pages: 4,
    unreadable: 0,
    empty: false,
    used: NOW - DAY,
    front: false,
    ...extra,
  };
}
const stacks = () => [...document.querySelectorAll<HTMLButtonElement>(".stack")];
const names = () => stacks().map((one) => one.querySelector(".name")?.textContent);

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(NOW);
  await page.viewport(1280, 800);
  state.ready = true;
  state.all = [];
  state.open.mockReset().mockResolvedValue({ ok: true });
  state.native.mockReset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("an empty desk with nowhere to go back to shows nothing at all", async () => {
  state.all = [desk("here", { front: true, empty: true, pages: 0, searches: 0 })];
  const screen = await render(DeskDay);
  expect(stacks()).toEqual([]);
  expect(screen.container.querySelector(".line")).toBeNull();
  await expect.element(screen.getByRole("img", { name: "Zephium" })).not.toBeInTheDocument();
  expect(screen.container.querySelector(".figure")).toBeNull();
  expect(state.native).not.toHaveBeenCalled();
});

test("one other desk stands as a stack with its name, what is on it and when", async () => {
  state.all = [desk("here", { front: true, empty: true }), desk("a")];
  await render(DeskDay);
  expect(names()).toEqual(["Desk a"]);
  expect(stacks()[0]!.querySelector(".meta")?.textContent).toBe("4 pages · yesterday");
});

test("up to three others, most recent first, leaving out empty and archived desks", async () => {
  state.all = [
    desk("here", { front: true, empty: true }),
    desk("a"),
    desk("blank", { empty: true }),
    desk("b", { pages: 0, searches: 1 }),
    desk("kept", { archived: true }),
    desk("c", { pages: 1 }),
    desk("d"),
  ];
  await render(DeskDay);
  expect(names()).toEqual(["Desk a", "Desk b", "Desk c"]);
  expect(stacks().map((one) => one.querySelector(".meta")?.textContent?.split(" · ")[0])).toEqual([
    "4 pages",
    "1 search",
    "1 page",
  ]);
  const box = document.querySelector<HTMLElement>(".stacks")!.getBoundingClientRect();
  expect(Math.abs(box.top + box.height / 2 - 800 * 0.42)).toBeLessThanOrEqual(2);
  expect(Math.abs(box.left + box.width / 2 - 640)).toBeLessThanOrEqual(2);
});

test("a narrow desk keeps only the stacks that fit", async () => {
  await page.viewport(600, 800);
  state.all = [desk("a"), desk("b"), desk("c")];
  await render(DeskDay);
  expect(names()).toEqual(["Desk a", "Desk b"]);
});

test("a desk with things on it, or a list not yet read, offers nothing to continue", async () => {
  state.all = [desk("here", { front: true }), desk("a")];
  const busy = await render(DeskDay);
  expect(stacks()).toEqual([]);
  busy.unmount();
  state.all = [desk("a")];
  state.ready = false;
  await render(DeskDay);
  expect(stacks()).toEqual([]);
});

test("arrows walk the stacks and Enter opens one", async () => {
  state.all = [desk("a"), desk("b"), desk("c")];
  await render(DeskDay);
  const [first, second, third] = stacks();
  first!.focus();
  await userEvent.keyboard("{ArrowRight}");
  expect(document.activeElement).toBe(second);
  await userEvent.keyboard("{ArrowRight}");
  await userEvent.keyboard("{ArrowRight}");
  expect(document.activeElement).toBe(third);
  await userEvent.keyboard("{ArrowLeft}");
  expect(document.activeElement).toBe(second);
  await userEvent.keyboard("{Enter}");
  expect(state.open).toHaveBeenCalledWith("b");
});

test("a refused open says why and leaves the stacks where they are", async () => {
  state.all = [desk("a")];
  state.open.mockResolvedValueOnce({ ok: false, refusal: "busy" });
  const screen = await render(DeskDay);
  await userEvent.click(stacks()[0]!);
  await expect.element(screen.getByRole("status")).toBeVisible();
  expect(names()).toEqual(["Desk a"]);
});

test("a desk without a picture is its own plate; a picture shows on the top plate only", async () => {
  state.all = [desk("a"), desk("b")];
  const broken = "data:image/png;base64,AAAA";
  const pixel =
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
  await render(DeskDay, { picture: (id: string) => (id === "a" ? pixel : broken) });
  const [a, b] = stacks();
  await expect.poll(() => a!.querySelector(".top")?.getAttribute("data-picture")).toBe("shown");
  expect(a!.querySelectorAll("img")).toHaveLength(1);
  expect(a!.querySelector(".middle img, .back img")).toBeNull();
  expect(a!.querySelector(".name")?.closest(".top")).toBeNull();
  await expect.poll(() => b!.querySelector(".top")?.getAttribute("data-picture")).toBe("none");
  expect(b!.querySelector(".top svg")).not.toBeNull();
});

test("the day's line stays silent without facts, and each fact it states opens its place", async () => {
  const onfact = vi.fn();
  const quiet = await render(DeskDay, { facts: { decisions: 0 } });
  expect(quiet.container.querySelector(".line")).toBeNull();
  quiet.unmount();

  const screen = await render(DeskDay, { facts: { decisions: 2, merged: 4 }, onfact });
  const line = screen.container.querySelector(".line")!;
  expect(line.textContent?.replace(/\s+/gu, " ").trim()).toBe("2 decisions, 4 PRs merged");
  await screen.getByRole("button", { name: "4 PRs merged" }).click();
  expect(onfact).toHaveBeenCalledWith("merged");
});
