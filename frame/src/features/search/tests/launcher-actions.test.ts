import { expect, test, vi } from "vitest";
import { isComposing } from "$shared/lib/keyboard";
import { callback, callbackSource } from "$shared/testing/svelte-handlers";

/** The sheet's own keydown, read from the component and run with its scope. */
function sheet(actions: number, index = 0) {
  const source = callbackSource(
    new URL("../components/LauncherActions.svelte", import.meta.url),
    "function",
    "keydown",
  );
  expect(source).not.toBeNull();
  const scope = {
    actions: Array.from({ length: actions }, (_, at) => ({ id: `action-${at}` })),
    index,
    onrun: vi.fn(),
    isComposing,
  };
  const run = callback<(event: object) => void>(source!, scope);
  return { run, scope };
}

function key(name: string, held: object = {}) {
  return {
    key: name,
    isComposing: false,
    keyCode: 0,
    defaultPrevented: false,
    preventDefault: vi.fn(),
    ...held,
  };
}

test("leaves a composing key to the input method", () => {
  const { run, scope } = sheet(3, 0);
  // Chromium reports a composition in progress; WebKit commits it first and
  // leaves its legacy 229 on the key.
  run(key("Enter", { isComposing: true }));
  run(key("Enter", { keyCode: 229 }));
  run(key("ArrowDown", { isComposing: true }));
  expect(scope.onrun).not.toHaveBeenCalled();
  expect(scope.index).toBe(0);
});

test("keeps the sheet usable for keys the input method does not own", () => {
  const { run, scope } = sheet(3, 0);
  run(key("ArrowDown"));
  expect(scope.index).toBe(1);
  run(key("Enter"));
  expect(scope.onrun).toHaveBeenCalledWith(scope.actions[1]);
});
