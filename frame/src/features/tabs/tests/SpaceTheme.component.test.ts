import { expect, test, vi } from "vitest";
import { theme } from "$domain/appearance";
import { applySpaceTheme } from "../lib/space-theme";

vi.mock("$shared/lib/motion", () => ({ reducedMotion: () => false }));

test("a skipped space transition cannot undo a newer Appearance setting", async ({
  onTestFinished,
}) => {
  const start = vi.spyOn(document, "startViewTransition");
  const size = (space: string, value: string) =>
    applySpaceTheme(space, value, () => theme.customize("ui.font-size", value));
  onTestFinished(() => {
    start.mockRestore();
    theme.customize("ui.font-size", "13");
  });
  size("a", "13");
  size("b", "14");
  expect(start).toHaveBeenCalledOnce();
  const transition = start.mock.results[0]!.value as ViewTransition;
  size("b", "15");
  expect(document.documentElement.dataset.fontSize).toBe("15");
  transition.skipTransition();
  await transition.finished;
  size("c", "15");
  expect(start).toHaveBeenCalledOnce();
  expect(document.documentElement.dataset.fontSize).toBe("15");
});
