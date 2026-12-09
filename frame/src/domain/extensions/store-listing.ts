const EXTENSION_ID = /^[a-p]{32}$/u;

/** Presentation-only store URL recognition. Rust revalidates the foreground
 * tab, origin and package before preparing an installation. A listing's own
 * sub-pages and trailing slash still name the extension, as native reads
 * them: the id is the first of the two segments after `detail`. */
export function chromeStoreListingId(value: string): string | null {
  try {
    const url = new URL(value);
    if (url.protocol !== "https:" || url.username !== "" || url.password !== "" || url.port !== "")
      return null;
    const segments = url.pathname.split("/").slice(1);
    if (url.hostname === "chrome.google.com") {
      if (segments.shift() !== "webstore") return null;
    } else if (url.hostname !== "chromewebstore.google.com") return null;
    if (segments.shift() !== "detail") return null;
    return segments.slice(0, 2).find((segment) => EXTENSION_ID.test(segment)) ?? null;
  } catch {
    return null;
  }
}

export const isChromeStoreListing = (value: string): boolean =>
  chromeStoreListingId(value) !== null;
