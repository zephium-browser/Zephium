import { type EncodedPicture, encodePicture } from "./encode-picture";
import { pictureHeaders } from "./picture-header";

function readData(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reader.onabort = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

// On a busy page each main-thread PNG encode can wait a second for an
// idle slot. Transfer the bitmap once for the whole resize loop.
async function background(bitmap: ImageBitmap, limit: number) {
  const worker = new Worker(new URL("./picture.worker.ts", import.meta.url), { type: "module" });
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await new Promise<EncodedPicture>((resolve) => {
      timer = setTimeout(() => resolve(null), 3000);
      worker.onmessage = ({ data }: MessageEvent<EncodedPicture>) => resolve(data);
      worker.onerror = worker.onmessageerror = () => resolve(null);
      worker.postMessage({ bitmap, limit }, [bitmap]);
    });
  } finally {
    clearTimeout(timer);
    worker.terminate();
  }
}

export async function readPicture(file: File, limit: number, current: () => boolean) {
  if (
    !current() ||
    file.size > 8 * 1024 * 1024 ||
    !pictureHeaders.get(file.type)?.(new Uint8Array(await file.arrayBuffer()), 4096) ||
    !current()
  )
    return null;
  let bitmap = await createImageBitmap(file);
  try {
    if (!current()) return null;
    let blob: EncodedPicture = null;
    if (typeof Worker !== "undefined" && typeof OffscreenCanvas !== "undefined") {
      // Some hosts expose the canvas but cannot start a module worker.
      blob = await background(bitmap, limit).catch(() => null);
    }
    if (!blob && current()) {
      if (!bitmap.width) bitmap = await createImageBitmap(file);
      blob = await encodePicture(bitmap, document.createElement("canvas"), limit, current);
    }
    if (blob === "size") return "size";
    return blob && current() ? readData(blob) : null;
  } finally {
    bitmap.close();
  }
}
