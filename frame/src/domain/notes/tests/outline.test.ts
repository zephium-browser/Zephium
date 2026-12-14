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

test("an underscore inside a word stays text", () => {
  expect(outline("# user_id and MAX_SIZE").heading).toBe("user_id and MAX_SIZE");
  expect(outline("# _emphasis_ and __strong__").heading).toBe("emphasis and strong");
});

test("heading emphasis preserves identifiers, long link labels and literal runs", () => {
  expect(outline("# café_id_été").heading).toBe("café_id_été");
  expect(outline("# ___").heading).toBe("___");
  expect(outline("# ____strong____").heading).toBe("strong");
  expect(outline("# _outer _inner_ tail_").heading).toBe("outer inner tail");
  expect(outline("# [Guide](https://example.test/" + "a".repeat(800) + ")").heading).toBe("Guide");
});

test("live titles and previews keep the words after inline pictures", () => {
  const png = "data:image/png;base64," + "A".repeat(32_768);
  expect(outline(`# ![](${png})Trip\n\nSee ![map](${png}) and ![key](${png}) _here_.`)).toEqual({
    heading: "Trip",
    preview: "See map and key here.",
  });
});

test("a complete image near the preview limit leaves room for the rest of the line", () => {
  const image = "![](data:image/png;base64," + "A".repeat(684) + ")";
  expect(outline(`# ${image}Trip planning\n\nBefore ${image}after`)).toEqual({
    heading: "Trip planning",
    preview: "Before after",
  });
});

test("escaped brackets stay inside the labels of links and images", () => {
  const url = "https://example.test/" + "x".repeat(900);
  expect(outline(`# [a\\[b](${url})\n\n![c\\]d](${url}) after`)).toEqual({
    heading: "a[b",
    preview: "c]d after",
  });
  expect(outline("[a\\[b](short) and ![c\\]d](pic.png)").preview).toBe("a[b and c]d");
});

test("a missing closing parenthesis leaves the Markdown as text", () => {
  expect(outline("![photo](unfinished" + "a".repeat(800)).preview).toMatch(
    /^!\[photo\]\(unfinished/u,
  );
});

test("the preview can close emphasis beyond its cleanup limit", () => {
  const body = "a".repeat(719);
  const preview = (text: string) => outline("# Title\n\n" + text).preview;
  expect(preview("_" + body + "_")).toBe("a".repeat(180) + "…");
  expect(preview("__" + body + "__")).toBe("a".repeat(180) + "…");
  expect(preview("_" + body)).toBe("_" + "a".repeat(179) + "…");
  expect(preview("_" + body + "_id")).toBe("_" + "a".repeat(179) + "…");
});

test("an empty heading stays out of the preview and a literal hash stays in the title", () => {
  expect(outline("#\n\nCaption")).toEqual({ heading: null, preview: "Caption" });
  expect(outline("######\r\n\r\nCaption").preview).toBe("Caption");
  expect(outline("# Notes on C#\n\nCode").heading).toBe("Notes on C#");
  expect(outline("# Notes on C# ###\n\nCode").heading).toBe("Notes on C#");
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
