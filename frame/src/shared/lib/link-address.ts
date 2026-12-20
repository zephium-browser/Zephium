const HOST = /^(?:localhost|[\w-]+(?:\.[\w-]+)+):(?!\/\/)/iu;
const SCHEME = /^[a-z][a-z0-9+.-]*:/iu;

/** Keep the spelling for Markdown and the parsed URL for browser navigation. */
export function parseLinkAddress(raw: string) {
  const text = raw.trim();
  if (!text) return null;
  const host = HOST.exec(text);
  if (host && !/^\d+(?:[/?#]|$)/u.test(text.slice(host[0].length))) return null;
  const href = SCHEME.test(text) && !host ? text : `https://${text}`;
  try {
    const url = new URL(href);
    // Chromium can accept a space in the host and encode it as %20.
    return url.hostname.includes("%20") ? null : { href, url };
  } catch {
    return null;
  }
}
