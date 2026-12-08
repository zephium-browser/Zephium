import { afterEach, expect, test, vi } from "vitest";
import { loadPicture, releasePicture } from "../picture";
import { printed } from "../print.svelte";
import { skySurface } from "../release";

afterEach(releasePicture);

function reader(height = 129) {
  const decode = vi.fn(async () => {});
  const remove = vi.fn();
  vi.stubGlobal(
    "Image",
    class {
      naturalWidth = 2;
      naturalHeight = height;
      decode = decode;
      removeAttribute = remove;
    },
  );
  let top = 0;
  const drawImage = vi.fn((_image: unknown, _x: number, y: number) => {
    top = y;
  });
  const canvas = { width: 0, height: 0, getContext: () => ({ drawImage, getImageData }) };
  const getImageData = vi.fn((_x: number, _y: number, width: number, rows: number) => {
    expect(canvas.height).toBeLessThanOrEqual(64);
    const data = new Uint8ClampedArray(width * rows * 4);
    for (let y = 0; y < rows; y++)
      for (let x = 0; x < width; x++) data.set([y + top, x, 42, 255], (y * width + x) * 4);
    return { data };
  });
  vi.stubGlobal("document", { createElement: () => canvas });
  return { canvas, decode, drawImage, getImageData, remove };
}

test("decodes bounded strips, including the final short row, into one packed picture", async () => {
  const { canvas, getImageData, remove } = reader();
  const picture = await loadPicture("day");
  expect(getImageData.mock.calls.map((call) => call[3])).toEqual([64, 64, 1]);
  const expected = Uint8Array.from(
    Array.from({ length: 129 }, (_, y) => [y, 0, 42, y, 1, 42]).flat(),
  );
  expect(picture).toEqual({ width: 2, height: 129, data: expected });
  expect([canvas.width, canvas.height]).toEqual([0, 0]);
  expect(remove).toHaveBeenCalledWith("src");
});

test("cleans up an unreadable strip and allows another request for the scene", async () => {
  const { canvas, getImageData, remove } = reader();
  getImageData.mockImplementationOnce(() => {
    throw new Error("read failed");
  });
  await expect(loadPicture("night")).rejects.toThrow("read failed");
  expect([canvas.width, canvas.height]).toEqual([0, 0]);
  expect(remove).toHaveBeenCalledWith("src");
  await expect(loadPicture("night")).resolves.toMatchObject({ height: 129 });
});

test("rejects a decoded image with no rows before trying to draw it", async () => {
  const { drawImage, remove } = reader(0);
  await expect(loadPicture("day")).rejects.toThrow("unreadable picture");
  expect(drawImage).not.toHaveBeenCalled();
  expect(remove).toHaveBeenCalledWith("src");
});

test("a decode finishing after the last surface left cannot read pixels or evict the next picture", async () => {
  const { decode, drawImage } = reader();
  let finish!: () => void;
  decode.mockReturnValueOnce(
    new Promise<void>((done) => {
      finish = done;
    }),
  );
  const old = loadPicture("day");
  releasePicture();
  const next = loadPicture("day");
  await next;
  drawImage.mockClear();
  finish();
  await expect(old).rejects.toThrow();
  expect(drawImage).not.toHaveBeenCalled();
  expect(loadPicture("day")).toBe(next);
});

test("each surface releases its backing store and only the last clears the shared source", async () => {
  const { decode } = reader();
  const first = { width: 60, height: 40 } as HTMLCanvasElement;
  const second = { width: 100, height: 80 } as HTMLCanvasElement;
  const leaveFirst = skySurface(first);
  const leaveSecond = skySurface(second);
  vi.stubGlobal(
    "ImageData",
    class {
      data = new Uint8ClampedArray(4);
    },
  );
  const frame = {
    columns: 1,
    rows: 1,
    dot: 2,
    density: 1,
    horizon: 1,
    pictureHorizon: 0.5,
    sky: { x: 0, y: 0, w: 1, h: 1 },
  };
  const picture = loadPicture("day");
  const source = await picture;
  const pixels = printed("day", source, frame);
  leaveFirst();
  expect([first.width, first.height, second.width, second.height]).toEqual([0, 0, 100, 80]);
  expect(loadPicture("day")).toBe(picture);
  expect(printed("day", source, frame)).toBe(pixels);
  leaveSecond();
  expect([second.width, second.height]).toEqual([0, 0]);
  expect(printed("day", await loadPicture("day"), frame)).not.toBe(pixels);
  expect(decode).toHaveBeenCalledTimes(2);
});
