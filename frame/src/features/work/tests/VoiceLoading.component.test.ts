import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { uiCommands } from "$domain/ui-commands";
import { emitNativeEvent } from "$shared/testing/native-events";
import VoiceStage from "./VoiceStage.svelte";

const native = vi.hoisted(() => {
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  return { wait, release, start: vi.fn() };
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ voiceStart: native.start, voiceCancel: async () => true });
});
vi.mock("../components/bar/VoiceView.svelte", async (original) => {
  await native.wait;
  return original<typeof import("../components/bar/VoiceView.svelte")>();
});

test("Escape before the voice view loads keeps the draft and prevents a late start", async () => {
  await uiCommands.init();
  native.start.mockResolvedValue({ take: 7, engine: "on_device", fault: null });
  const screen = await render(VoiceStage, { value: "Leave this here" });
  const field = screen.getByRole("textbox");
  try {
    await field.click();
    emitNativeEvent("uiCommand", "work.dictate");
    const cancel = screen.getByRole("button", { name: "Cancel dictation" });
    await expect.element(cancel).toBeVisible();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", isComposing: true }));
    await expect.element(cancel).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(field).toHaveFocus();
    native.release();
    await import("../components/bar/VoiceView.svelte");
    await new Promise(requestAnimationFrame);
    expect(native.start).not.toHaveBeenCalled();
    await expect.element(field).toHaveValue("Leave this here");

    emitNativeEvent("uiCommand", "work.dictate");
    await expect.element(screen.getByRole("button", { name: "Stop and insert" })).toBeVisible();
    await expect.poll(() => native.start.mock.calls.length).toBe(1);
  } finally {
    native.release();
    await screen.unmount();
  }
});
