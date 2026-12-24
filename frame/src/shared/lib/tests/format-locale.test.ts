import { afterEach, describe, expect, it, vi } from "vitest";

let language = "en";
vi.mock("$shared/i18n/runtime", () => ({ getLocale: () => language }));

import { formatLocale } from "../format-locale";

afterEach(() => {
  language = "en";
  vi.unstubAllGlobals();
});

describe("formatLocale", () => {
  it("keeps the region when the system language matches the interface one", () => {
    language = "en";
    vi.stubGlobal("navigator", { language: "en-GB" });
    expect(formatLocale()).toBe("en-GB");
  });

  it("matches the region case-insensitively", () => {
    language = "pt";
    vi.stubGlobal("navigator", { language: "PT-BR" });
    expect(formatLocale()).toBe("PT-BR");
  });

  it("falls back to the interface language when the system uses another", () => {
    language = "it";
    vi.stubGlobal("navigator", { language: "en-US" });
    expect(formatLocale()).toBe("it");
  });

  it("falls back when there is no system language to read", () => {
    language = "de";
    vi.stubGlobal("navigator", undefined);
    expect(formatLocale()).toBe("de");
  });
});
