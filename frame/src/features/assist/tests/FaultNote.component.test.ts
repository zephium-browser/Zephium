import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import FaultNote from "../components/FaultNote.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ runCommand: vi.fn(async () => ({ accepted: true, operation_id: null })) });
});

afterEach(() => vi.useRealTimers());

test("a rate limit counts down to an enabled retry", async () => {
  vi.useFakeTimers();
  const onretry = vi.fn();
  const screen = await render(FaultNote, {
    props: {
      fault: { reason: "model", fault: "rate_limited", retry_after_ms: 3000 },
      onretry,
    },
  });
  const retry = () =>
    screen.getByRole("button", { name: /Try again/u }).element() as HTMLButtonElement;
  expect(retry().textContent?.trim()).toBe("Try again in 3s");
  expect(retry().disabled).toBe(true);
  await vi.advanceTimersByTimeAsync(1000);
  expect(retry().textContent?.trim()).toBe("Try again in 2s");
  await vi.advanceTimersByTimeAsync(1000);
  expect(retry().textContent?.trim()).toBe("Try again in 1s");
  await vi.advanceTimersByTimeAsync(1000);
  expect(retry().textContent?.trim()).toBe("Try again");
  expect(retry().disabled).toBe(false);
  retry().click();
  expect(onretry).toHaveBeenCalledOnce();
});
