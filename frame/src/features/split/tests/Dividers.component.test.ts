import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { layout } from "$domain/layout";
import { emitNativeEvent } from "$shared/testing/native-events";
import Dividers from "../components/Dividers.svelte";

const native = vi.hoisted(() => ({
  grab: vi.fn(async (_x: number | null, _y: number | null) => {}),
  drag: vi.fn(async (_x: number | null, _y: number | null) => {}),
  release: vi.fn(async (_x: number | null, _y: number | null) => ({
    accepted: true,
    operation_id: null,
  })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    dividerGrab: native.grab,
    dividerDrag: native.drag,
    dividerRelease: native.release,
  });
});

afterEach(async () => {
  await cleanup();
  layout.dispose();
  document.body.style.cursor = "";
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

function showDivider(visible: boolean) {
  emitNativeEvent("layoutChanged", {
    dividers: visible ? [{ x: 500, y: 8, width: 8, height: 600, vertical: true }] : [],
    work_pane: null,
  });
}

async function divider() {
  await layout.init();
  showDivider(true);
  const screen = await render(Dividers);
  const handle = screen.getByRole("slider", { name: "Split position" }).element();
  vi.spyOn(handle, "setPointerCapture").mockImplementation(() => {});
  vi.spyOn(handle, "hasPointerCapture").mockReturnValue(true);
  vi.spyOn(handle, "releasePointerCapture").mockImplementation((pointerId) => {
    handle.dispatchEvent(new PointerEvent("lostpointercapture", { bubbles: true, pointerId }));
  });
  document.body.style.cursor = "crosshair";
  const pointer = (type: string, pointerId = 1, clientX = 504) =>
    handle.dispatchEvent(
      new PointerEvent(type, { bubbles: true, pointerId, button: 0, clientX, clientY: 100 }),
    );
  const key = (key = "ArrowRight", shiftKey = false) =>
    handle.dispatchEvent(
      new KeyboardEvent("keydown", { key, shiftKey, bubbles: true, cancelable: true }),
    );
  return { screen, handle, pointer, key };
}

function holdGrab() {
  let resume!: () => void;
  let reject!: (e: Error) => void;
  native.grab.mockReturnValueOnce(
    new Promise((resolve, fail) => {
      resume = resolve;
      reject = fail;
    }),
  );
  return { resume: () => resume(), fail: () => reject(new Error("grab failed")) };
}

test("a browser press captures and releases the actual range input", async () => {
  const { screen } = await divider();
  vi.restoreAllMocks();
  await screen.getByRole("slider").click();
  expect(native.grab).toHaveBeenCalledTimes(1);
  expect(native.release.mock.calls).toEqual(native.grab.mock.calls);
  expect(document.body.style.cursor).toBe("crosshair");
});

test("after blur a late keyboard grab cannot release the next pointer", async () => {
  const { key, pointer } = await divider();
  const grab = holdGrab();
  key();
  window.dispatchEvent(new Event("blur"));
  pointer("pointerdown");
  grab.resume();
  await Promise.resolve();
  expect(document.body.style.cursor).toBe("col-resize");
  pointer("pointerup", 1, 620);
  expect(native.release.mock.calls).toEqual([
    [null, null],
    [620, 100],
  ]);
});

test("an arrow key cannot take a split away from a pointer", async () => {
  const { pointer, key } = await divider();
  pointer("pointerdown");
  expect(key()).toBe(false);
  await Promise.resolve();
  expect(native.grab).toHaveBeenCalledTimes(1);
  expect(native.release).not.toHaveBeenCalled();
  pointer("pointerup", 1, 680);
  expect(native.release).toHaveBeenCalledExactlyOnceWith(680, 100);
});

test("a keyboard step owns the split until its release", async () => {
  const { pointer, key } = await divider();
  const grab = holdGrab();
  expect(key("ArrowUp")).toBe(true);
  expect(key("ArrowLeft", true)).toBe(false);
  pointer("pointerdown");
  pointer("pointerup", 1, 630);
  const ignored = key();
  grab.resume();
  await expect.poll(() => native.release.mock.calls.length).toBe(1);
  expect(ignored).toBe(false);
  expect(native.grab).toHaveBeenCalledExactlyOnceWith(504, 308);
  expect(native.release).toHaveBeenCalledExactlyOnceWith(468, 308);
  pointer("pointerdown", 2);
  pointer("pointerup", 2, 650);
  expect(native.release).toHaveBeenLastCalledWith(650, 100);
});

test.each(["blur", "unmount", "removed"])("%s cancels a pending keyboard step", async (event) => {
  const { key, screen } = await divider();
  const grab = holdGrab();
  key();
  if (event === "blur") window.dispatchEvent(new Event("blur"));
  else if (event === "removed") {
    showDivider(false);
    await expect.element(screen.getByRole("slider")).not.toBeInTheDocument();
  } else screen.unmount();
  grab.resume();
  await expect.poll(() => native.release.mock.calls).toEqual([[null, null]]);
});

test.each(["missing", "interrupted"])(
  "%s pointer capture leaves the next gesture free",
  async (failure) => {
    const { handle, pointer } = await divider();
    if (failure === "missing") vi.mocked(handle.hasPointerCapture).mockReturnValueOnce(false);
    else
      vi.mocked(handle.setPointerCapture).mockImplementationOnce(() => {
        throw new DOMException("pointer ended", "NotFoundError");
      });
    pointer("pointerdown");
    expect(native.grab).not.toHaveBeenCalled();
    expect(document.body.style.cursor).toBe("crosshair");
    pointer("pointerdown", 2);
    pointer("pointerup", 2, 650);
    expect(native.release).toHaveBeenCalledExactlyOnceWith(650, 100);
  },
);

test("a late failed grab cannot cancel a later drag with the same pointer ID", async () => {
  const { pointer } = await divider();
  const grab = holdGrab();
  pointer("pointerdown");
  pointer("pointerup", 1, 610);
  pointer("pointerdown");
  grab.fail();
  await Promise.resolve();
  expect(document.body.style.cursor).toBe("col-resize");
  pointer("pointerup", 1, 670);
  expect(native.release.mock.calls).toEqual([
    [610, 100],
    [670, 100],
  ]);
});

test("a failed pointer grab restores the cursor and lets the keyboard take over", async () => {
  const { pointer, key } = await divider();
  native.grab.mockRejectedValueOnce(new Error("transport closed"));
  pointer("pointerdown");
  await expect.poll(() => document.body.style.cursor).toBe("crosshair");
  key();
  await expect.poll(() => native.release.mock.calls.at(-1)).toEqual([516, 308]);
});

test("a failed drag or release leaves no captured pointer behind", async () => {
  const { pointer } = await divider();
  native.drag.mockRejectedValueOnce(new Error("drag failed"));
  native.release.mockRejectedValueOnce(new Error("release failed"));
  pointer("pointerdown");
  pointer("pointermove", 1, 610);
  await expect.poll(() => document.body.style.cursor).toBe("crosshair");
  pointer("pointerdown", 2);
  pointer("pointerup", 2, 650);
  expect(native.release.mock.calls).toEqual([
    [null, null],
    [650, 100],
  ]);
});

test.each(["lostpointercapture", "blur"])(
  "%s settles the split and permits another drag",
  async (interruption) => {
    const { screen, pointer } = await divider();
    vi.spyOn(window, "requestAnimationFrame").mockReturnValue(71);
    const cancel = vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {});
    pointer("pointerdown");
    pointer("pointermove", 1, 650);
    expect(document.body.style.cursor).toBe("col-resize");

    if (interruption === "blur") window.dispatchEvent(new Event("blur"));
    else pointer("lostpointercapture");
    expect(native.release).toHaveBeenCalledExactlyOnceWith(null, null);
    expect(cancel).toHaveBeenCalledExactlyOnceWith(71);
    expect(native.drag).not.toHaveBeenCalled();
    expect(document.body.style.cursor).toBe("crosshair");
    // A late event from the interrupted pointer cannot end the new gesture.
    pointer("pointerdown", 2);
    pointer("pointerup", 1, 650);
    expect(native.release).toHaveBeenCalledTimes(1);
    pointer("pointerup", 2, 700);
    expect(native.grab).toHaveBeenCalledTimes(2);
    expect(native.release.mock.calls).toEqual([
      [null, null],
      [700, 100],
    ]);
    screen.unmount();
    expect(native.release).toHaveBeenCalledTimes(2);
  },
);

test("unmount settles a captured split once and restores the previous cursor", async () => {
  const { screen, pointer } = await divider();
  pointer("pointerdown");
  screen.unmount();
  window.dispatchEvent(new Event("blur"));
  expect(native.release).toHaveBeenCalledExactlyOnceWith(null, null);
  expect(document.body.style.cursor).toBe("crosshair");
});

test("pointerup sends the final coordinates once when releasing capture emits another event", async () => {
  const { pointer } = await divider();
  pointer("pointerdown");
  pointer("pointerup", 1, 720);
  expect(native.release).toHaveBeenCalledExactlyOnceWith(720, 100);
  expect(document.body.style.cursor).toBe("crosshair");
});
