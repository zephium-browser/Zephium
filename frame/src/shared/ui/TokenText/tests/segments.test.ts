import { expect, test } from "vitest";
import { liveSpans, segments } from "../segments";

const span = (start: number, end: number, kind = "date") => ({
  start_utf16: start,
  end_utf16: end,
  kind,
});

test("the line is cut at its tokens, and a malformed reading draws nothing", () => {
  expect(segments("call Ana tomorrow", [span(9, 17)])).toEqual([
    { text: "call Ana ", kind: null, start: 0, end: 9 },
    { text: "tomorrow", kind: "date", start: 9, end: 17 },
  ]);
  expect(segments("call", [span(2, 9), span(1, 1)])).toEqual([
    { text: "call", kind: null, start: 0, end: 4 },
  ]);
});

test("a reading of older words keeps only the tokens the words still share", () => {
  const spans = [span(0, 4, "priority"), span(9, 17)];
  expect(liveSpans("!top Ana tomorrow", "!top Ana tomorrow", spans)).toEqual(spans);
  expect(liveSpans("!top Ana tomorr", "!top Ana tomorrow", spans)).toEqual([spans[0]]);
  expect(liveSpans("top Ana tomorrow", "!top Ana tomorrow", spans)).toEqual([]);
});
