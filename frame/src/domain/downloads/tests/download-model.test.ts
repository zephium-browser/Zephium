import { describe, expect, it } from "vitest";
import {
  displayDirectory,
  downloadKind,
  downloadProgress,
  formatDownloadBytes,
} from "../download-model";
import type { DownloadView } from "$shared/ipc/bindings";

const entry: DownloadView = {
  id: "download",
  revision: "00000001",
  created_at: "1",
  filename: "file",
  source: "https://example.com",
  source_is_context: false,
  state: "receiving",
  received: "512",
  total: null,
  error: null,
  insecure: false,
};
describe("native download progress", () => {
  it("keeps an unknown transfer length indeterminate", () => {
    expect(downloadProgress(entry)).toBeUndefined();
    expect(downloadProgress({ ...entry, total: "0" })).toBeUndefined();
    expect(downloadProgress({ ...entry, total: "1024" })).toBe(0.5);
  });
  it("bounds progress when native byte counts differ from response length", () => {
    expect(downloadProgress({ ...entry, total: "100" })).toBe(1);
    expect(formatDownloadBytes("1024")).toContain("KB");
    expect(formatDownloadBytes("invalid")).toBe("—");
  });
});
describe("download kind", () => {
  it("reads an inherited object key as a plain file", () => {
    expect(downloadKind("build.constructor")).toBe("file");
    expect(downloadKind("snapshot.__proto__")).toBe("file");
  });
});
describe("download size", () => {
  it("steps a size that rounds to a full unit into the next unit", () => {
    expect(formatDownloadBytes(String(1024 ** 2 - 1))).toBe("1 MB");
    expect(formatDownloadBytes(String(1024 ** 3 - 1))).toBe("1 GB");
    expect(formatDownloadBytes(String(1024 ** 4 - 1))).toBe("1 TB");
  });
});
describe("download folder", () => {
  it("shows a Windows folder without the verbatim prefix", () => {
    expect(displayDirectory("\\\\?\\C:\\Users\\qa\\Saved")).toBe("C:\\Users\\qa\\Saved");
    expect(displayDirectory("\\\\?\\UNC\\server\\share\\in")).toBe("\\\\server\\share\\in");
    expect(displayDirectory("/Users/qa/Downloads")).toBe("/Users/qa/Downloads");
  });
});
