import { describe, expect, test } from "vitest";
import { fileFolder, fileName, homePath } from "../lib/work-files";

describe("work file paths", () => {
  test("names the last segment of a path on either separator", () => {
    expect(fileName("/Users/ann/Notes/todo.md")).toBe("todo.md");
    expect(fileName("C:\\Users\\ann\\Notes\\todo.md")).toBe("todo.md");
  });

  test("keeps the home folder short on every supported host", () => {
    expect(homePath("/Users/ann/Notes")).toBe("~/Notes");
    expect(homePath("/home/ann/Notes")).toBe("~/Notes");
    expect(homePath("C:\\Users\\ann\\Notes")).toBe("~\\Notes");
    // The folder join normalizes to forward slashes, so the drive form must match too.
    expect(homePath("C:/Users/ann/Notes")).toBe("~/Notes");
  });

  test("a file's folder keeps the home shortcut on Windows", () => {
    expect(fileFolder("/Users/ann/Notes/todo.md")).toBe("~/Notes");
    expect(fileFolder("C:\\Users\\ann\\Notes\\todo.md")).toBe("~/Notes");
  });
});
