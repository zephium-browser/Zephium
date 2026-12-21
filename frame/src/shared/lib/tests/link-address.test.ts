import { describe, expect, it } from "vitest";
import { parseLinkAddress } from "../link-address";

describe("parseLinkAddress", () => {
  it("adds https to a bare host and keeps the spelling typed", () => {
    const address = parseLinkAddress("  example.com/path?q=1  ");
    expect(address?.href).toBe("https://example.com/path?q=1");
    expect(address?.url.hostname).toBe("example.com");
  });

  it("keeps an explicit scheme as typed", () => {
    expect(parseLinkAddress("http://example.com")?.href).toBe("http://example.com");
    expect(parseLinkAddress("mailto:someone@example.com")?.url.protocol).toBe("mailto:");
  });

  it("reads host:port as an address, not as a scheme named after the host", () => {
    expect(parseLinkAddress("localhost:3000")?.href).toBe("https://localhost:3000");
    expect(parseLinkAddress("example.com:8080/path")?.url.port).toBe("8080");
  });

  it("rejects empty input and hosts with a space in them", () => {
    expect(parseLinkAddress("")).toBeNull();
    expect(parseLinkAddress("   ")).toBeNull();
    expect(parseLinkAddress("exa mple.com")).toBeNull();
  });
});
