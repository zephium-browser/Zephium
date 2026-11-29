import { expect, it } from "vitest";
import { BEATS, END, frameAt, timeline } from "../lib/scene";

it("changes the scene on the authored beat boundaries", () => {
  expect(BEATS.map((time) => frameAt(time).beat)).toEqual([0, 1, 2, 3]);
  expect(frameAt(399).typing).toBe(false);
  expect(frameAt(445)).toMatchObject({ typing: true, letters: 1 });
  expect(frameAt(1600)).toMatchObject({ typing: false, map: true });
  expect(frameAt(3599).map).toBe(true);
  expect(frameAt(3600).map).toBe(false);
});

it("asks, shows acceptance, and passes work to the reviewer", () => {
  expect([3600, 7200, 9400, 10750, 11400].map((time) => frameAt(time).task)).toEqual([
    "todo",
    "running",
    "needs_you",
    "running",
    "done",
  ]);
  expect(frameAt(10600)).toMatchObject({ allow: true, task: "needs_you" });
  expect(frameAt(11400)).toMatchObject({ reviewer: true, lines: 4 });
});

it("stops scheduling at 16.4 seconds and holds the last frame", () => {
  const events = timeline(21);
  expect(events.every((time, index) => index === 0 || time > events[index - 1]!)).toBe(true);
  expect(events.at(-1)).toBe(END);
  expect(frameAt(END - 1).held).toBe(false);
  expect(frameAt(END + 100)).toEqual(frameAt(END));
  expect(frameAt(END)).toMatchObject({ beat: 3, held: true });
});
