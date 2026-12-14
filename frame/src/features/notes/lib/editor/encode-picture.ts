export const IMAGE_BYTES = 512 * 1024;
export const LONG_EDGE = 1024;

export type EncodedPicture = Blob | "size" | null;

export async function encodePicture(
  bitmap: ImageBitmap,
  canvas: HTMLCanvasElement | OffscreenCanvas,
  limit: number,
  current: () => boolean = () => true,
): Promise<EncodedPicture> {
  try {
    const context = canvas.getContext("2d");
    if (!context || !("drawImage" in context)) return null;
    const longest = Math.max(bitmap.width, bitmap.height);
    for (const edge of [LONG_EDGE, 768, 512, 320]) {
      if (edge < LONG_EDGE && edge >= longest) continue;
      if (!current()) return null;
      const scale = Math.min(1, edge / longest);
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const blob =
        "convertToBlob" in canvas
          ? await canvas.convertToBlob({ type: "image/png" })
          : await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
      if (!blob?.size || blob.type !== "image/png") return null;
      if (blob.size <= limit) return blob;
    }
    return "size";
  } finally {
    canvas.width = canvas.height = 1;
  }
}
