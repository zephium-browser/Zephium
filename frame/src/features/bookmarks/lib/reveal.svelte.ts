/** A one-shot destination for the Bookmarks panel, including while it loads. */
type Destination = { bookmark: string } | { profile: string; folder: string };
let pending = $state.raw<Destination | null>(null);

export const requested = () => pending;

export function request(id: string) {
  pending = { bookmark: id };
}

export function requestFolder(profile: string, folder: string | null) {
  pending = folder === null ? null : { profile, folder };
}

export function dismissFolder() {
  if (pending && "folder" in pending) pending = null;
}

export function take() {
  const request = pending;
  pending = null;
  return request;
}
