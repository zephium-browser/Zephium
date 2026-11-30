import { expect, it, vi } from "vitest";
import { resultsPicture } from "./home-pictures";

it("keys a results thumbnail by its engine and labels it with that engine", () => {
  const fillText = vi.fn();
  const context = {
    beginPath: vi.fn(),
    roundRect: vi.fn(),
    stroke: vi.fn(),
    fillRect: vi.fn(),
    fillText,
  };
  const toDataURL = vi.fn().mockReturnValueOnce("google-thumb").mockReturnValueOnce("bing-thumb");
  vi.stubGlobal("document", {
    createElement: () => ({ getContext: () => context, toDataURL }),
  });
  const google = resultsPicture("same", "google", "hello world", []);
  const bing = resultsPicture("same", "bing", "hello world", []);
  expect([google, bing]).toEqual(["google-thumb", "bing-thumb"]);
  expect(fillText).toHaveBeenCalledWith("G", 28, 44);
  expect(fillText).toHaveBeenCalledWith("B", 28, 44);
  expect(resultsPicture("same", "bing", "hello world", [])).toBe(bing);
  expect(toDataURL).toHaveBeenCalledTimes(2);
});
