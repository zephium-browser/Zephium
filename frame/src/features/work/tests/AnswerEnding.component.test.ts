import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import ObjectHost from "../components/run/ObjectHost.svelte";
import { canvasBoard, type BoardActions } from "../lib/canvas-context";
import type { CanvasItem } from "../lib/canvas-model";
import type { ReplyView } from "../lib/board/types";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ faviconProbe: async () => true });
});

const BLOCKED = "https://allegro.pl/kategoria/dyski-zewnetrzne-ssd-257398";
const reply = (ending?: ReplyView["ending"]): ReplyView => ({
  id: "answer",
  kind: "reply",
  headline: "WD My Passport SSD 500GB looks like the best buy so far",
  text: "Ceneo lists it from 349 zł with twice the SC610's read speed.",
  figures: [],
  points: [],
  ...(ending ? { ending } : {}),
});
const item = (view: ReplyView): CanvasItem =>
  ({
    id: "answer",
    title: "",
    kind: "object",
    detail: "",
    status: "",
    object: { view, live: false },
    size: { width: 560, height: 320 },
  }) as CanvasItem;

function board(useSession: () => Promise<boolean>, page = vi.fn()) {
  return {
    page,
    measure: vi.fn(),
    siteContinuation: () => ({ site: "allegro.pl", reason: "challenge", useSession, url: BLOCKED }),
  } as unknown as BoardActions;
}

test("a blocked site ends the answer in one block: the sentence, Continue, then Open", async () => {
  const opened = vi.fn();
  const useSession = vi.fn(async () => false);
  const screen = await render(ObjectHost, {
    props: {
      id: "answer",
      item: item(
        reply({
          said: "Allegro blocks automated reading, so I couldn't check everything there. What's here is what I could verify.",
          replace: true,
          site: "Allegro",
          offer: { label: "Open on Allegro", url: BLOCKED, host: "allegro.pl" },
        }),
      ),
    },
    context: new Map([[canvasBoard, board(useSession, opened)]]),
  });
  const buttons = [...screen.container.querySelectorAll("button")].map((button) =>
    button.textContent?.trim(),
  );
  // One of each, the session first: the separate offer block is gone.
  expect(buttons).toEqual(["Continue on Allegro with your session", "Open on Allegro"]);
  await expect.element(screen.getByText(/Allegro blocks automated reading/u)).toBeVisible();

  await screen.getByRole("button", { name: "Open on Allegro" }).click();
  expect(opened).toHaveBeenCalledExactlyOnceWith(BLOCKED);
  expect(useSession).not.toHaveBeenCalled();

  await screen.getByRole("button", { name: "Continue on Allegro with your session" }).click();
  expect(useSession).toHaveBeenCalledOnce();
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Open the site to continue there.");
  await screen.unmount();
});

test("a session offer on an answer with no ending of its own says why once", async () => {
  const screen = await render(ObjectHost, {
    props: { id: "answer", item: item(reply()) },
    context: new Map([[canvasBoard, board(async () => true)]]),
  });
  screen.container.style.width = "560px";
  await expect.element(screen.getByText("allegro.pl asks for a human check.")).toBeVisible();
  await expect.element(screen.getByText(/Ceneo lists it/u)).toBeVisible();
  expect(screen.container.querySelectorAll("button")).toHaveLength(2);
  for (const [width, height] of [
    [1200, 800],
    [1680, 1000],
  ] as const) {
    await page.viewport(width, height);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await expect
        .element(screen.getByRole("button", { name: "Continue on allegro.pl with your session" }))
        .toBeVisible();
      expect(screen.container.scrollWidth).toBeLessThanOrEqual(560);
    }
  }
  delete document.documentElement.dataset.theme;
  await screen.unmount();
});
