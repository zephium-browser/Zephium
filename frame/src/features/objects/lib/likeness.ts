import { registrableSite } from "./site";

/** Shops that serve their product photos from a host of their own. */
const SHOP_IMAGES: Record<string, string> = {
  "allegroimg.com": "allegro.pl",
  "media-amazon.com": "amazon",
  "ssl-images-amazon.com": "amazon",
  "bbystatic.com": "bestbuy.com",
  "ebayimg.com": "ebay",
  "walmartimages.com": "walmart.com",
  "neweggimages.com": "newegg.com",
  "cdn-apple.com": "apple.com",
  "ceneostatic.pl": "ceneo.pl",
  "alicdn.com": "aliexpress.com",
  "muscache.com": "airbnb.com",
};

/** An icon, a logo or a sprite is never a photo of the thing. */
const ICONISH =
  /favicon|apple-touch-icon|\/logo[s]?[/._-]|sprite|placeholder|\.ico(\?|$)|\.svg(\?|$)/iu;

function siteOf(address: string): string | null {
  try {
    const host = new URL(address).hostname.toLowerCase().replace(/^www\./u, "");
    const site = registrableSite(host);
    const shop = SHOP_IMAGES[site];
    if (shop) return shop;
    // amazon.de and amazon.com are one shop; so are ebay.co.uk and ebay.com.
    const brand = site.split(".")[0]!;
    return brand === "amazon" || brand === "ebay" ? brand : site;
  } catch {
    return null;
  }
}

/**
 * Whether a picture may stand for a thing: never an icon, and when the thing
 * names the pages it was read from, an address on one of their sites (a
 * shop's own image host counts as the shop). A picture from anywhere else may
 * show something else on that page, and no picture beats a wrong one.
 */
export function ownPicture(
  picture: string,
  pages: readonly (string | null | undefined)[],
): boolean {
  if (ICONISH.test(picture)) return false;
  const site = siteOf(picture);
  if (!site) return false;
  const known = pages.filter((page): page is string => !!page);
  return !known.length || known.some((page) => siteOf(page) === site);
}

/** Pictures two different things claim: a page's banner or an ad, never either thing's own. */
export function sharedPictures(claims: readonly { name: string; pictures: readonly string[] }[]) {
  const owners = new Map<string, Set<string>>();
  for (const claim of claims)
    for (const picture of claim.pictures) {
      const names = owners.get(picture) ?? new Set();
      names.add(claim.name.trim().toLowerCase());
      owners.set(picture, names);
    }
  return new Set([...owners].flatMap(([picture, names]) => (names.size > 1 ? [picture] : [])));
}
