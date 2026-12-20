/** Thumbnails already fetched natively, by Space and address. Not reactive:
 *  each surface awaits its own promise. Bounded, oldest out first; a miss is
 *  forgotten so it is tried again the next time it is wanted. */
const MAX_THUMBNAILS = 48;
const cache = new Map<string, Promise<string | null>>();

export function cachedThumbnail(
  spaceId: string | null,
  url: string,
  fetch: () => Promise<string | null>,
): Promise<string | null> {
  const key = `${spaceId ?? ""}\n${url}`;
  let pending = cache.get(key);
  if (!pending) {
    if (cache.size >= MAX_THUMBNAILS) {
      const oldest = cache.keys().next().value;
      if (oldest !== undefined) cache.delete(oldest);
    }
    pending = fetch().catch(() => null);
    cache.set(key, pending);
    void pending.then((data) => {
      if (data === null) cache.delete(key);
    });
  }
  return pending;
}
