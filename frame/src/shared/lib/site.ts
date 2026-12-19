/** Second-level suffixes a registrable name sits under: `airbnb.co.uk` is Airbnb's, not `co.uk`'s. */
const SUFFIXES = new Set([
  "co.uk",
  "org.uk",
  "ac.uk",
  "gov.uk",
  "me.uk",
  "com.au",
  "net.au",
  "org.au",
  "co.nz",
  "co.jp",
  "ne.jp",
  "or.jp",
  "co.kr",
  "com.br",
  "com.mx",
  "com.ar",
  "com.tr",
  "com.cn",
  "com.hk",
  "com.sg",
  "com.tw",
  "co.in",
  "co.za",
  "co.il",
  "com.pl",
  "com.ua",
  "github.io",
  "gitlab.io",
  "vercel.app",
  "netlify.app",
  "pages.dev",
  "workers.dev",
  "herokuapp.com",
  "blogspot.com",
]);

/** A host's registrable site: `jobs.paessler.com` → `paessler.com`, `www.airbnb.co.uk` → `airbnb.co.uk`. */
export function registrableSite(host: string): string {
  const labels = host
    .replace(/^www\./u, "")
    .toLowerCase()
    .split(".")
    .filter(Boolean);
  if (labels.length <= 2) return labels.join(".");
  if (/^\d+$/u.test(labels.at(-1)!)) return labels.join(".");
  const two = labels.slice(-2).join(".");
  return SUFFIXES.has(two) ? labels.slice(-3).join(".") : two;
}
