import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { snapshot } from "$shared/testing/home-wire";
import { HOME_TABS, NOW, raycast, stripe } from "$shared/testing/home-scenes";
import { fromSnapshot, threads } from "$domain/home";
import { uiCommands } from "$domain/ui-commands";
import Stage from "./DeskCommandsStage.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

beforeAll(() => uiCommands.init());
afterEach(() => cleanup());

const settle = () => new Promise((done) => setTimeout(done, 50));

async function mount() {
  const home = fromSnapshot(snapshot([stripe(), raycast()]), { tabs: HOME_TABS }, NOW);
  const all = threads.deskThreads(home, null).threads;
  const order = all.flatMap((thread) => thread.moments).toSorted((a, b) => a.at - b.at);
  const opened: (string | null)[] = [];
  const onoverview = vi.fn();
  const screen = await render(Stage, {
    home,
    threads: all,
    onflow: (open: string | null) => {
      if (opened.at(-1) !== open) opened.push(open);
    },
    onoverview,
  });
  await settle();
  const [older, newer] = [order[0]!.id, order.at(-1)!.id];
  const seen = {
    get open() {
      return opened.at(-1) ?? null;
    },
    opened,
  };
  return { screen, seen, onoverview, older, newer };
}

test("native's desk commands open the run before and after, and the overview, the field's focus included", async () => {
  const { screen, seen, onoverview, older, newer } = await mount();
  expect(seen.open).toBe(newer);
  (document.activeElement as HTMLElement | null)?.blur();
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await expect.poll(() => seen.open).toBe(older);
  emitNativeEvent("uiCommand", "desk.nextMoment");
  await expect.poll(() => seen.open).toBe(newer);
  emitNativeEvent("uiCommand", "desk.overview");
  await expect.poll(() => onoverview.mock.calls).toEqual([[true]]);

  emitNativeEvent("uiCommand", "nav.back");
  const field = document.body.appendChild(document.createElement("textarea"));
  field.setAttribute("role", "combobox");
  field.focus();
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await expect.poll(() => seen.open).toBe(older);
  emitNativeEvent("uiCommand", "desk.overview");
  await expect.poll(() => onoverview.mock.calls).toEqual([[true], [true]]);
  expect(document.activeElement).toBe(field);
  field.remove();

  const editor = document.body.appendChild(document.createElement("div"));
  editor.contentEditable = "true";
  editor.focus();
  emitNativeEvent("uiCommand", "desk.nextMoment");
  emitNativeEvent("uiCommand", "desk.overview");
  await settle();
  editor.remove();
  expect(seen.open).toBe(older);
  expect(onoverview).toHaveBeenCalledTimes(2);

  (screen.container.querySelector(".stage") as HTMLElement).style.display = "none";
  emitNativeEvent("uiCommand", "desk.nextMoment");
  await settle();
  expect(seen.open).toBe(older);
});

test("a command sent before the desk was drawn is not replayed when it appears", async () => {
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await settle();
  const { seen, newer } = await mount();
  await settle();
  expect(seen.opened).toEqual([newer]);
});
