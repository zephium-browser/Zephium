import { expect, test } from "vitest";
import { pictureFit } from "../lib/map/picture";

const of = (naturalWidth: number, naturalHeight: number) =>
  pictureFit({ naturalWidth, naturalHeight });

test("a picture fills its slot, a tall one shows its top, a small one or a banner stands whole", () => {
  expect(of(1200, 630)).toBe("fill");
  expect(of(600, 1200)).toBe("tall");
  expect(of(64, 64)).toBe("whole");
  expect(of(300, 80)).toBe("whole");
  expect(of(1500, 300)).toBe("whole");
  expect(of(0, 0)).toBe("fill");
});
