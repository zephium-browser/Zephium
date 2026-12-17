import { afterEach, describe, expect, it, vi } from "vitest";
import type { FaviconsView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => {
  let listener: ((event: { payload: FaviconsView }) => void) | undefined;
  const stop = vi.fn();
  const listen = vi.fn((next: (event: { payload: FaviconsView }) => void) => {
    listener = next;
    return Promise.resolve(stop);
  });
  return {
    listen,
    stop,
    deliver(view: FaviconsView) {
      listener?.({ payload: view });
    },
  };
});

vi.mock("$shared/ipc/native-events", () => ({
  events: { favicons: { listen: native.listen } },
}));

// Node has no ImageData; the surface only ever reads its pixels back.
class Raster {
  readonly width: number;
  readonly height: number;
  constructor(
    readonly data: Uint8ClampedArray,
    width: number,
    height: number,
  ) {
    this.width = width;
    this.height = height;
  }
}
Object.defineProperty(globalThis, "ImageData", { value: Raster, configurable: true });

const { favicons } = await import("..");

const SIDE = 32;

function raster(fill: number): string {
  let binary = "";
  for (let index = 0; index < SIDE * SIDE * 4; index += 1) binary += String.fromCharCode(fill);
  return btoa(binary);
}

function deliver(entries: { origin: string; revision: string; rgba: string }[], profile = "p") {
  native.deliver({ surface: "chrome", profile_id: profile, entries });
}

afterEach(() => favicons.dispose());

describe("a stored page's site", () => {
  it("keys an IPv6 page by the origin native holds its icon under", async () => {
    await favicons.init();
    deliver([{ origin: "http://[::1]:3000", revision: "a", rgba: raster(7) }]);

    expect(favicons.forPage("http://[::1]:3000/page")?.image.data[0]).toBe(7);
  });

  it("reads an international host the way the URL parser serializes it", async () => {
    await favicons.init();
    deliver([{ origin: "https://xn--bcher-kva.example", revision: "a", rgba: raster(9) }]);

    expect(favicons.forPage("https://bücher.example/books")?.image.data[0]).toBe(9);
  });

  it("normalizes case, credentials and a default port away", async () => {
    await favicons.init();
    deliver([{ origin: "https://github.com", revision: "a", rgba: raster(5) }]);

    expect(favicons.forPage("HTTPS://user@GitHub.com:443/zephium/browser")?.image.data[0]).toBe(5);
    expect(favicons.forPage("https://github.com:8443/")).toBeNull();
  });

  it("has no site for an address that is not a web page", async () => {
    await favicons.init();
    deliver([{ origin: "https://example.com", revision: "a", rgba: raster(5) }]);

    for (const url of ["about:blank", "file:///tmp/a.html", "zephium://settings", "nonsense", ""])
      expect(favicons.forPage(url)).toBeNull();
  });
});
