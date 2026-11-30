import { afterEach, expect, test, vi } from "vitest";
import { cameraAuthority } from "../lib/camera-authority";

afterEach(() => vi.useRealTimers());

test("a held pan, inertia and the quiet window consume remote revisions without replay", () => {
  vi.useFakeTimers();
  const save = vi.fn();
  const camera = cameraAuthority("10", save);
  expect(camera.admit("9")).toBe(false);
  camera.hold("pan");
  vi.advanceTimersByTime(800);
  expect(camera.admit("11")).toBe(false);
  camera.release("pan");
  vi.advanceTimersByTime(200);
  camera.moved();
  expect(camera.admit("12")).toBe(false);
  vi.advanceTimersByTime(239);
  expect(save).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1);
  expect(save).toHaveBeenCalledOnce();
  expect(camera.admit("12")).toBe(false);
  expect(camera.admit("11")).toBe(false);
  expect(camera.admit("13")).toBe(true);
  expect(vi.getTimerCount()).toBe(0);
});

test("only newer native revisions can restore, including beyond numeric precision", () => {
  const camera = cameraAuthority("9007199254740991", vi.fn());
  for (const revision of ["", "0", "1.5", "-1", "9223372036854775808"])
    expect(camera.admit(revision)).toBe(false);
  expect(camera.admit("9007199254740992")).toBe(true);
  expect(camera.admit("9007199254740993")).toBe(true);
  expect(camera.admit("9007199254740992")).toBe(false);
});

test("switching desks cancels the old settle and starts with the new desk's revision", () => {
  vi.useFakeTimers();
  const save = vi.fn();
  const old = cameraAuthority("82", save);
  old.moved();
  old.destroy();
  old.moved();
  expect(old.admit("83")).toBe(false);
  const next = cameraAuthority("1", save);
  expect(next.admit("2")).toBe(true);
  vi.runAllTimers();
  expect(save).not.toHaveBeenCalled();
});

test("an older save receipt and a pinch ending during a drag cannot release the local view", () => {
  vi.useFakeTimers();
  const save = vi.fn();
  const camera = cameraAuthority("1", save);
  camera.take("5");
  camera.hold("drag");
  camera.hold("pinch");
  camera.release("pinch");
  vi.advanceTimersByTime(600);
  expect(save).not.toHaveBeenCalled();
  camera.blur();
  vi.runAllTimers();
  expect(save).toHaveBeenCalledOnce();
  expect(camera.admit("5")).toBe(false);
  expect(camera.admit("4")).toBe(false);
  expect(camera.admit("6")).toBe(true);
});
