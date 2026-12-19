import { expect, test } from "vitest";
import { fileFolder, homePath } from "../lib/work-files";

test("the home folder shortens to ~ on every supported platform", () => {
  expect(homePath("/Users/me/Documents")).toBe("~/Documents");
  expect(homePath("/home/me/Documents")).toBe("~/Documents");
  expect(homePath(String.raw`C:\Users\me\Documents`)).toBe(String.raw`~\Documents`);
});

test("a file's folder shortens after its separators are normalized", () => {
  expect(fileFolder("/Users/me/Documents/file.txt")).toBe("~/Documents");
  expect(fileFolder(String.raw`C:\Users\me\Documents\file.txt`)).toBe("~/Documents");
});

test("a path without a home user segment is left whole", () => {
  expect(homePath("/Users")).toBe("/Users");
  expect(homePath(String.raw`C:\Users`)).toBe(String.raw`C:\Users`);
  expect(homePath("/home")).toBe("/home");
});
