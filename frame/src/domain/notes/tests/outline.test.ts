import { expect, test } from "vitest";
import { blank, outline } from "../outline";

test("the leading heading is the title and the text after it the preview", () => {
  expect(outline("# Trip *planning*\n\nBook the [train](https://x).\n- [ ] pack")).toEqual({
    heading: "Trip planning",
    preview: "Book the train. pack",
  });
  expect(outline("\n\nNo heading here\n## Later")).toEqual({
    heading: null,
    preview: "No heading here Later",
  });
  expect(outline("---\ntags: a\n---\n# Front\nbody").heading).toBe("Front");
  expect(outline("---\r\ntags: a\r\n---\r\n# Front\r\nbody")).toEqual({
    heading: "Front",
    preview: "body",
  });
});

test.each([
  ["LF", "\n"],
  ["CRLF", "\r\n"],
])("keeps the heading and preview after empty %s front matter", (_name, newline) => {
  const markdown = ["---", "---", "# Front", "", "body", "", "---", "", "more"].join(newline);
  expect(outline(markdown)).toEqual({ heading: "Front", preview: "body more" });
});

test("previews stop reading once they are long enough", () => {
  const long = `# T\n\n${"word ".repeat(100_000)}`;
  const started = performance.now();
  const { preview } = outline(long);
  expect(performance.now() - started).toBeLessThan(20);
  expect([...preview].length).toBeLessThanOrEqual(181);
  expect(preview.endsWith("…")).toBe(true);
});

test("a title with nothing under it is still blank", () => {
  expect(blank("#\n\n  ")).toBe(true);
  expect(blank("# A")).toBe(false);
});

test("a setext heading underlines the title too", () => {
  expect(outline("Trip\n=====\n\nBook the train.")).toEqual({
    heading: "Trip",
    preview: "Book the train.",
  });
  expect(outline("Trip *planning*\r\n---\r\n\r\nBook the train.")).toEqual({
    heading: "Trip planning",
    preview: "Book the train.",
  });
});

test("an underline after another block does not make it a title", () => {
  expect(outline("- item\n---\n").heading).toBeNull();
  expect(outline("> quote\n===\n").heading).toBeNull();
  expect(outline("<div>\n---\n").heading).toBeNull();
});

test("setext indentation uses spaces and inline links can open a title", () => {
  expect(outline("Trip\n\t===\n").heading).toBeNull();
  expect(outline("Trip\n\u00a0===\n").heading).toBeNull();
  expect(outline("<https://example.com>\n===\n").heading).not.toBeNull();
  expect(outline("a".repeat(4000) + "\n===\n").heading).toHaveLength(720);
});
