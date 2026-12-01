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
  const onstep = vi.fn();
  const onoverview = vi.fn();
  const screen = await render(Stage, {
    home,
    threads: threads.deskThreads(home, null).threads,
    onstep,
    onoverview,
  });
  await settle();
  return { screen, onstep, onoverview };
}

test("native's desk commands step the moments and open the overview, the field's focus included", async () => {
  const { screen, onstep, onoverview } = await mount();
  (document.activeElement as HTMLElement | null)?.blur();
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await expect.poll(() => onstep.mock.calls).toEqual([[-1]]);
  emitNativeEvent("uiCommand", "desk.nextMoment");
  await expect.poll(() => onstep.mock.calls).toEqual([[-1], [1]]);
  emitNativeEvent("uiCommand", "desk.overview");
  await expect.poll(() => onoverview.mock.calls).toEqual([[true]]);

  emitNativeEvent("uiCommand", "nav.back");
  const field = document.body.appendChild(document.createElement("textarea"));
  field.setAttribute("role", "combobox");
  field.focus();
  emitNativeEvent("uiCommand", "desk.nextMoment");
  await expect.poll(() => onstep.mock.calls).toEqual([[-1], [1], [1]]);
  emitNativeEvent("uiCommand", "desk.overview");
  await expect.poll(() => onoverview.mock.calls).toEqual([[true], [true]]);
  expect(document.activeElement).toBe(field);
  field.remove();

  const editor = document.body.appendChild(document.createElement("div"));
  editor.contentEditable = "true";
  editor.focus();
  emitNativeEvent("uiCommand", "desk.previousMoment");
  emitNativeEvent("uiCommand", "desk.overview");
  await settle();
  editor.remove();
  expect(onstep).toHaveBeenCalledTimes(3);
  expect(onoverview).toHaveBeenCalledTimes(2);

  (screen.container.querySelector(".stage") as HTMLElement).style.display = "none";
  emitNativeEvent("uiCommand", "desk.nextMoment");
  await settle();
  expect(onstep).toHaveBeenCalledTimes(3);
});

test("a command sent before the desk was drawn is not replayed when it appears", async () => {
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await settle();
  const { onstep } = await mount();
  await settle();
  expect(onstep).not.toHaveBeenCalled();
});
