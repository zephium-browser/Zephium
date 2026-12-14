import { encodePicture } from "./encode-picture";

self.onmessage = async ({ data }: MessageEvent<{ bitmap: ImageBitmap; limit: number }>) => {
  const { bitmap, limit } = data;
  try {
    self.postMessage(await encodePicture(bitmap, new OffscreenCanvas(1, 1), limit));
  } catch {
    self.postMessage(null);
  } finally {
    bitmap.close();
  }
};
