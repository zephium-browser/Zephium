// Bake both sky formats after changing assets/sky (ffmpeg with libsvtav1 and
// libwebp). Pass avif or webp to refresh just one. Dithering happens on the
// display grid in src/shared/sky/dither.ts.
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const formats = {
  avif: ["-c:v", "libsvtav1", "-crf", "20"],
  webp: ["-c:v", "libwebp", "-quality", "82", "-compression_level", "6"],
};
const format = process.argv[2];
if (format && !Object.hasOwn(formats, format)) throw new Error("Expected avif or webp");

for (const name of ["day", "night"]) {
  const source = fileURLToPath(new URL(`../../assets/sky/${name}-source.png`, import.meta.url));
  for (const [extension, options] of Object.entries(formats)) {
    if (format && extension !== format) continue;
    const out = new URL(`../src/shared/sky/assets/sky-${name}.${extension}`, import.meta.url);
    execFileSync("ffmpeg", [
      "-v",
      "error",
      "-y",
      "-i",
      source,
      "-pix_fmt",
      "yuv420p",
      "-frames:v",
      "1",
      ...options,
      fileURLToPath(out),
    ]);
  }
}
