import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { VoiceChanged, VoiceStartV1 } from "$shared/ipc/bindings";
import { uiCommands } from "$domain/ui-commands";
import { voiceIslandShown } from "$session/voice-island.svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import Host from "./VoiceIslandHost.svelte";

// Native owns the microphone; no take here ever reaches a real one.
const native = vi.hoisted(() => ({
  start: vi.fn<(request: string) => Promise<VoiceStartV1>>(),
  stop: vi.fn(async (_take: number) => true),
  cancel: vi.fn(async () => true),
  raise: vi.fn(async () => true),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    voiceStart: native.start,
    voiceStop: native.stop,
    voiceCancel: native.cancel,
    chromeRaise: native.raise,
  });
});

beforeAll(async () => {
  await uiCommands.init();
});
afterEach(() => {
  vi.clearAllMocks();
  document.body.replaceChildren();
});

const request = () => native.start.mock.calls.at(-1)?.[0] ?? "";
const change = (rest: Partial<VoiceChanged>): VoiceChanged => ({
  take: 4,
  request: request(),
  phase: "listening",
  engine: "on_device",
  partial: null,
  text: null,
  fault: null,
  ...rest,
});
const island = () => page.getByRole("status", { name: "Voice" });

async function press() {
  native.start.mockResolvedValue({ take: 4, engine: "on_device", fault: null });
  emitNativeEvent("uiCommand", "work.dictate");
  await expect.poll(() => native.start.mock.calls.length).toBeGreaterThan(0);
  emitNativeEvent("voiceChanged", change({}));
}

test("a tap listens until the key comes again, and the words land in the address field", async () => {
  const screen = await render(Host);
  await press();
  await expect.element(island()).toHaveTextContent("Listening");
  expect(voiceIslandShown()).toBe(true);
  // Lifted at once: a tap, so it keeps listening.
  document.dispatchEvent(new KeyboardEvent("keyup", { key: "Shift", bubbles: true }));
  await expect.element(island()).toHaveTextContent("Press again to insert");
  expect(native.stop).not.toHaveBeenCalled();

  emitNativeEvent("uiCommand", "work.dictate");
  await expect.poll(() => native.stop.mock.calls).toEqual([[4]]);
  emitNativeEvent("voiceChanged", change({ phase: "transcribing" }));
  await expect.element(island()).toHaveTextContent("Transcribing");
  emitNativeEvent("voiceChanged", change({ phase: "done", text: "flights to lisbon" }));
  await expect.element(screen.getByTestId("value")).toHaveTextContent("flights to lisbon");
  await expect.poll(() => document.querySelector(".voice-island")).toBeNull();
  expect(voiceIslandShown()).toBe(false);
  expect(native.raise).toHaveBeenLastCalledWith(null, "tool_panel");
});

test("held past a tap, letting go of the key ends the take", async () => {
  await render(Host);
  await press();
  await expect.element(island()).toHaveTextContent("Release to insert");
  await new Promise((resolve) => setTimeout(resolve, 320));
  document.dispatchEvent(new KeyboardEvent("keyup", { key: "Meta", bubbles: true }));
  expect(native.stop).toHaveBeenCalledWith(4);
});

test("a password field never takes the words; they wait in the island to copy", async () => {
  const screen = await render(Host, { field: "password" });
  (screen.getByLabelText("Password").element() as HTMLInputElement).focus();
  await press();
  await expect.element(island()).toHaveTextContent("Listening");
  emitNativeEvent("voiceChanged", change({ phase: "done", text: "secret words" }));
  await expect.element(island()).toHaveTextContent("secret words");
  expect((screen.getByLabelText("Password").element() as HTMLInputElement).value).toBe("");
  await expect.element(page.getByRole("button", { name: "Copy" })).toBeVisible();
});

test("Escape drops the take, and a problem reads as one calm line", async () => {
  await render(Host);
  await press();
  await expect.element(island()).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(native.cancel).toHaveBeenCalled();
  await expect.poll(() => document.querySelector(".voice-island")).toBeNull();

  native.start.mockResolvedValue({ take: null, engine: null, fault: "microphone_denied" });
  emitNativeEvent("uiCommand", "work.dictate");
  await expect.element(island()).toHaveTextContent("Allow it in Privacy settings");
});

test("while the desk's composer takes the key, the island stays down", async () => {
  await render(Host, { elsewhere: true });
  emitNativeEvent("uiCommand", "work.dictate");
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(native.start).not.toHaveBeenCalled();
  expect(document.querySelector(".voice-island")).toBeNull();
});

test("once the take is over the island says it is done, so nothing stays listening", async () => {
  const ondone = vi.fn();
  await render(Host, { ondone });
  ondone.mockClear();
  await press();
  await expect.element(island()).toBeVisible();
  expect(ondone).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => ondone.mock.calls.length).toBe(1);
});
