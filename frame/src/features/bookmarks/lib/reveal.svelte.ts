/** A one-shot destination for the Bookmarks panel, including while it loads. */
type Destination = { bookmark: string } | { profile: string; folder: string };
let pending = $state.raw<Destination | null>(null);

export const requested = () => pending;

export function request(id: string) {
  pending = { bookmark: id };
}

export function requestFolder(profile: string, folder: string | null) {
  const target = folder === null ? null : { profile, folder };
  pending = target;
  return () => {
    if (pending === target) pending = null;
  };
}

export function take() {
  const request = pending;
  pending = null;
  return request;
}
