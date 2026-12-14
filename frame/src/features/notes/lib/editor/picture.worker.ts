import { encodePicture } from "./encode-picture";

self.onmessage = async ({ data }: MessageEvent<ImageBitmap>) => {
  try {
    self.postMessage(await encodePicture(data, new OffscreenCanvas(1, 1)));
  } catch {
    self.postMessage(null);
  } finally {
    data.close();
  }
};
