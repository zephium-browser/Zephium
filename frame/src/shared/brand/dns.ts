import type { BrandArt } from "$shared/ui/BrandMark";
import adguard from "./marks/dns/adguard.svg";
import cleanbrowsing from "./marks/dns/cleanbrowsing.svg";
import cloudflare from "./marks/dns/cloudflare.svg";
import controld from "./marks/dns/controld.png";
import google from "./marks/dns/google.svg";
import mullvad from "./marks/dns/mullvad.svg";
import mullvadDark from "./marks/dns/mullvad-dark.svg";
import nextdns from "./marks/dns/nextdns.svg";
import opendns from "./marks/dns/opendns.png";
import quad9 from "./marks/dns/quad9.svg";

const CLOUDFLARE: BrandArt = { light: cloudflare };
const ADGUARD: BrandArt = { light: adguard };
const MULLVAD: BrandArt = { light: mullvad, dark: mullvadDark };
const CONTROL_D: BrandArt = { light: controld };

/** Built-in DoH preset id to its provider's own mark. Variants of one
 *  provider (security, family, ad-blocking) share that provider's mark. */
const MARKS: Readonly<Record<string, BrandArt>> = {
  cloudflare: CLOUDFLARE,
  cloudflare_security: CLOUDFLARE,
  cloudflare_family: CLOUDFLARE,
  quad9: { light: quad9 },
  google: { light: google },
  adguard_default: ADGUARD,
  adguard_unfiltered: ADGUARD,
  adguard_family: ADGUARD,
  nextdns: { light: nextdns },
  mullvad_base: MULLVAD,
  mullvad_adblock: MULLVAD,
  opendns: { light: opendns },
  controld_unfiltered: CONTROL_D,
  controld_malware: CONTROL_D,
  controld_ads: CONTROL_D,
  cleanbrowsing_security: { light: cleanbrowsing },
};

/** A DNS provider's own mark, by preset id. A preset this build has no
 *  artwork for gets none, never another provider's. */
export function dnsMark(id: string): BrandArt | null {
  return Object.hasOwn(MARKS, id) ? (MARKS[id] ?? null) : null;
}
