import { describe, expect, it } from "vitest";
import type { DocumentNodeView } from "$shared/ui/data/Artifact";
import { plain } from "../lib/board/text";

const text = (value: string): DocumentNodeView => ({ type: "text", text: value });
const paragraph = (...content: DocumentNodeView[]): DocumentNodeView => ({
  type: "paragraph",
  content,
});
const item = (title: string, ...nested: DocumentNodeView[]): DocumentNodeView => ({
  type: "listItem",
  content: [paragraph(text(title)), ...nested],
});
const list = (type: string, ...items: DocumentNodeView[]): DocumentNodeView => ({
  type,
  content: items,
});

describe("plain", () => {
  it("keeps a list's items apart, nested ones too", () => {
    expect(plain(list("bulletList", item("one"), item("two")))).toBe("one two");
    expect(plain(list("orderedList", item("first"), item("second")))).toBe("first second");
    // A bullet that holds a nested list says its items as words, not run together.
    expect(plain(item("Steps:", list("bulletList", item("one"), item("two"))))).toBe(
      "Steps: one two",
    );
  });

  it("keeps a blockquote's paragraphs apart", () => {
    expect(
      plain({ type: "blockquote", content: [paragraph(text("first")), paragraph(text("second"))] }),
    ).toBe("first second");
  });

  it("still joins inline nodes without adding whitespace", () => {
    expect(plain(paragraph(text("Hello "), { type: "text", text: "world" }))).toBe("Hello world");
    expect(plain(paragraph(text("one"), { type: "hardBreak" }, text("two")))).toBe("one two");
  });
});
