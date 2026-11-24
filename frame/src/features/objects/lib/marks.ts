import { favicons } from "$domain/favicons";
import type { SiteMark } from "$shared/ui/data/Artifact/site-marks";
import { registrableSite } from "./site";
/** The mark the favicon cache already holds for an address or a bare host; it asks native for nothing. */
export function siteMark(address: string): SiteMark | null {
  const value = address.trim();
  if (!value) return null;
  let host = value;
  if (/^https?:\/\//iu.test(value)) {
    const exact = favicons.forPage(value);
    if (exact) return exact;
    try {
      host = new URL(value).host;
    } catch {
      return null;
    }
  }
  const bare = host.replace(/^www\./iu, "");
  const of = (name: string) =>
    favicons.forPage(`https://${name}`) ??
    favicons.forPage(`https://www.${name}`) ??
    favicons.forPage(`http://${name}`);
  // A subdomain with no icon of its own wears its site's: docs.hetzner.com is Hetzner's.
  const site = registrableSite(bare);
  return of(bare) ?? (site !== bare ? of(site) : null);
}
/** The HTTPS origin native may probe for an address or a bare host. */
export function siteOrigin(address: string): string | null {
  const value = address.trim();
  if (!value) return null;
  try {
    const url = new URL(/^https?:\/\//iu.test(value) ? value : `https://${value}`);
    return url.protocol === "https:" && url.hostname.includes(".") ? url.origin : null;
  } catch {
    return null;
  }
}
