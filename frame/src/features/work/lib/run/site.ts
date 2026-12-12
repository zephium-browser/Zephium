import { registrableSite } from "$shared/lib/site";

export { registrableSite };

/** The host without `www.`, or empty for an address that is not one. */
export function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./u, "").toLowerCase();
  } catch {
    return "";
  }
}

/** The name a site goes by across its countries: `airbnb.com` and `airbnb.co.uk` are both `airbnb`. */
export function siteKey(host: string): string {
  const site = registrableSite(host);
  return site.split(".")[0] ?? site;
}

const KNOWN: Record<string, string> = {
  ycombinator: "Y Combinator",
  linkedin: "LinkedIn",
  github: "GitHub",
  gitlab: "GitLab",
  youtube: "YouTube",
  openai: "OpenAI",
  paypal: "PayPal",
  tripadvisor: "Tripadvisor",
  booking: "Booking.com",
  airbnb: "Airbnb",
  stackoverflow: "Stack Overflow",
  duckduckgo: "DuckDuckGo",
  wikipedia: "Wikipedia",
  greenhouse: "Greenhouse",
  ashbyhq: "Ashby",
  lever: "Lever",
  google: "Google",
  reddit: "Reddit",
  lot: "LOT",
  lufthansa: "Lufthansa",
  amazon: "Amazon",
  apple: "Apple",
  microsoft: "Microsoft",
  notion: "Notion",
  slack: "Slack",
  figma: "Figma",
  stripe: "Stripe",
  cloudflare: "Cloudflare",
  vercel: "Vercel",
  hetzner: "Hetzner",
  skyscanner: "Skyscanner",
  kayak: "Kayak",
  expedia: "Expedia",
  lego: "LEGO",
  epam: "EPAM",
  mit: "MIT",
  stanford: "Stanford",
  cmu: "Carnegie Mellon",
  berkeley: "UC Berkeley",
  harvard: "Harvard",
  coursera: "Coursera",
  edx: "edX",
  udemy: "Udemy",
  medium: "Medium",
  substack: "Substack",
};

/** Products that live on a subdomain of a larger site, by the host they answer on. */
const PRODUCTS: Record<string, string> = {
  "mail.google.com": "Gmail",
  "calendar.google.com": "Google Calendar",
  "docs.google.com": "Google Docs",
  "drive.google.com": "Google Drive",
  "meet.google.com": "Google Meet",
  "maps.google.com": "Google Maps",
  "outlook.live.com": "Outlook",
  "outlook.office.com": "Outlook",
  "teams.microsoft.com": "Teams",
  "aws.amazon.com": "AWS",
  "console.aws.amazon.com": "AWS",
};

const squash = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/**
 * The name a person calls a site by: a well-known name, or the site's own
 * name as its page titles set it ("Apply to YC | Y Combinator", "Remote Work
 * With EPAM"). Failing both, the site's address as written: a name is never
 * made up from a fragment of a host.
 */
export function siteName(host: string, titles: readonly string[] = []): string {
  const product = PRODUCTS[host.replace(/^www\./u, "").toLowerCase()];
  if (product) return product;
  const site = registrableSite(host);
  const key = siteKey(host);
  if (!key) return host;
  if (KNOWN[key]) return KNOWN[key];
  const whole = squash(site);
  for (const title of titles)
    for (const segment of title.split(/\s+[|·•–—-]\s+|\s*[|·•]\s*/u)) {
      const part = segment.trim();
      if (part && part.length <= 32 && (squash(part) === key || squash(part) === whole))
        return part;
    }
  const word = new RegExp(
    `(?:^|[^\\p{L}\\p{N}])(${key.replace(/[^a-z0-9]/gu, "")})(?![\\p{L}\\p{N}])`,
    "iu",
  );
  for (const title of titles) {
    const found = word.exec(title)?.[1];
    if (found && found !== found.toLowerCase()) return found;
  }
  return site;
}
