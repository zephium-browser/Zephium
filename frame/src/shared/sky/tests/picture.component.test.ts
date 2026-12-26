import { afterEach, expect, test, vi } from "vitest";
import { loadPicture } from "../picture";
import { PICTURE } from "../place";

afterEach(() => {
  vi.restoreAllMocks();
});

test("a failed sky can retry and share the fallback for the requested scene", async () => {
  const failed = vi
    .spyOn(HTMLImageElement.prototype, "decode")
    .mockRejectedValue(new Error("decode"));
  await expect(loadPicture("day")).rejects.toThrow("decode");
  expect(failed).toHaveBeenCalledTimes(2);
  failed.mockRestore();

  const sources: string[] = [];
  const decode = HTMLImageElement.prototype.decode;
  vi.spyOn(HTMLImageElement.prototype, "decode").mockImplementation(function (
    this: HTMLImageElement,
  ) {
    sources.push(new URL(this.src).pathname.split("/").at(-1)!);
    if (this.src.includes(".avif"))
      return Promise.reject(new DOMException("AVIF", "EncodingError"));
    return decode.call(this);
  });

  for (const scene of ["day", "night"] as const) {
    const current = loadPicture(scene);
    expect(loadPicture(scene)).toBe(current);
    const picture = await current;
    expect([picture.width, picture.height]).toEqual([PICTURE.width, PICTURE.height]);
    expect(picture.data).toHaveLength(PICTURE.width * PICTURE.height * 3);
    expect(await loadPicture(scene)).toBe(picture);
  }
  expect(sources).toEqual(["sky-day.avif", "sky-day.webp", "sky-night.avif", "sky-night.webp"]);
});
