import { describe, expect, test } from "vitest";
import { fileFolder, homePath } from "../lib/work-files";

describe("work file paths", () => {
  test("keeps a Windows home folder short in its verbatim form", () => {
    // Rust's canonicalize() and Windows' long-path APIs write the \\?\ prefix.
    expect(homePath("\\\\?\\C:\\Users\\ann\\Notes\\todo.md")).toBe("~\\Notes\\todo.md");
    expect(homePath("\\\\?\\C:\\Users\\ann")).toBe("~");
  });

  test("keeps the home folder short on every supported host", () => {
    expect(homePath("/Users/ann/Notes")).toBe("~/Notes");
    expect(homePath("/home/ann/Notes")).toBe("~/Notes");
    expect(homePath("C:\\Users\\ann\\Notes")).toBe("~\\Notes");
  });

  test("leaves a path outside home alone", () => {
    expect(homePath("/tmp/notes")).toBe("/tmp/notes");
    expect(homePath("D:\\Builds\\out")).toBe("D:\\Builds\\out");
  });

  test("a verbatim file's folder keeps the home shortcut", () => {
    expect(fileFolder("\\\\?\\C:\\Users\\ann\\Notes\\todo.md")).toBe("~\\Notes");
    // Outside home, the prefix and separators are left as they were written.
    expect(fileFolder("\\\\?\\D:\\Builds\\out\\app.exe")).toBe("\\\\?\\D:\\Builds\\out");
  });
});
