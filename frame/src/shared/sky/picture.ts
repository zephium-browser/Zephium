import day from "./assets/sky-day.avif";
import night from "./assets/sky-night.avif";
import type { Picture } from "./dither";
import type { Scene } from "./scenes";

const SOURCES: Record<Scene, string> = { day, night };

let generation = 0;
let kept: { scene: Scene; picture: Promise<Picture> } | null = null;

/** Lets the decoded picture go; the next sky decodes it again. */
export function releasePicture() {
  generation++;
  kept = null;
}

// A 1586-pixel sky needs less than 400 KiB of scratch canvas per strip.
const STRIP_ROWS = 64;

async function decode(scene: Scene): Promise<Picture> {
  const current = generation;
  const image = new Image();
  const canvas = document.createElement("canvas");
  try {
    image.src = SOURCES[scene];
    await image.decode();
    if (current !== generation) throw new Error("sky: surface left");
    const { naturalWidth: width, naturalHeight: height } = image;
    canvas.width = width;
    canvas.height = Math.min(height, STRIP_ROWS);
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context || !width || !height) throw new Error("sky: unreadable picture");
    context.globalCompositeOperation = "copy";
    const data = new Uint8Array(width * height * 3);
    let at = 0;
    for (let top = 0; top < height; top += STRIP_ROWS) {
      const rows = Math.min(STRIP_ROWS, height - top);
      context.drawImage(image, 0, top, width, rows, 0, 0, width, rows);
      const rgba = context.getImageData(0, 0, width, rows).data;
      for (let i = 0; i < rgba.length; i += 4) {
        data[at++] = rgba[i]!;
        data[at++] = rgba[i + 1]!;
        data[at++] = rgba[i + 2]!;
      }
    }
    return { data, width, height };
  } finally {
    canvas.width = 0;
    canvas.height = 0;
    image.removeAttribute("src");
  }
}

export function loadPicture(scene: Scene): Promise<Picture> {
  if (kept?.scene === scene) return kept.picture;
  const picture = decode(scene);
  const entry = { scene, picture };
  picture.catch(() => {
    if (kept === entry) kept = null;
  });
  kept = entry;
  return picture;
}
