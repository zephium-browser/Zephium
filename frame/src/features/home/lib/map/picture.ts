/** How a picture sits in a fixed slot: it fills it, shows its top, or stands whole on the wash. */
export type PictureFit = "fill" | "tall" | "whole";

/** Below this a picture would blur when stretched to a card's slot. */
const LEAST = { width: 160, height: 90 };
/** Wider than this it is a banner or a logo strip, which cropping would cut apart. */
const BANNER = 3;

export function pictureFit(image: { naturalWidth: number; naturalHeight: number }): PictureFit {
  const { naturalWidth: width, naturalHeight: height } = image;
  if (!width || !height) return "fill";
  if (width < LEAST.width || height < LEAST.height || width / height > BANNER) return "whole";
  return height > width ? "tall" : "fill";
}
