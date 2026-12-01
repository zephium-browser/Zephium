import { expect, test } from "vitest";
import { keptMiniature } from "../lib/miniature";

test("kept pages draw as cards, the last leading, at most four", () => {
  const pages = ["a", "b", "c", "d", "e"].map((name) => ({
    title: `Page ${name}`,
    url: `https://www.${name}.example/path`,
  }));
  expect(keptMiniature(pages, 5).threads).toEqual(
    ["b", "c", "d", "e"].map((name) => ({
      title: `Page ${name}`,
      at: 0,
      hosts: [`www.${name}.example`],
    })),
  );
});

test("a page with no usable address or title still stands, and none listed says the count", () => {
  expect(
    keptMiniature(
      [
        { title: "  \n ", url: "https://news.example./" },
        { title: "Draft", url: "not an address" },
        { title: "Blank", url: null },
      ],
      3,
    ).threads,
  ).toEqual([
    { title: "news.example", at: 0, hosts: ["news.example"] },
    { title: "Draft", at: 0, hosts: [] },
    { title: "Blank", at: 0, hosts: [] },
  ]);
  expect(keptMiniature([], 2)).toEqual({ threads: [], pages: 2 });
  expect(keptMiniature([], -1)).toEqual({ threads: [], pages: 0 });
});
