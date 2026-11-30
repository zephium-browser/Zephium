import type { IconRef } from "$shared/ipc/bindings";
import type { Day, Entry, HomeModel, Place, Search } from "$domain/home";
import { resultsPicture, sitePicture } from "$shared/testing/home-pictures";

export { iconImage } from "$shared/testing/home-pictures";

/** The results page of a model's search, as its first results would show it. */
const resultsOf = (search: Search) =>
  resultsPicture(search.id, search.engine, search.text, [
    ...(search.kind === "place"
      ? [search.place]
      : search.kind === "compare"
        ? search.places
        : []
    ).map((place: Place) => ({ title: place.title, host: place.host })),
    ...search.also,
  ]);

const ref = (host: string): IconRef => ({ origin: host, revision: "1" });

/**
 * The same desk with every icon native could hold, and with pictures too
 * when asked: what the desk draws once the native side hands them over.
 */
export function pictured(home: HomeModel, withPictures = true): HomeModel {
  const place = (one: Place): Place => ({
    ...one,
    icon: one.host ? ref(one.host) : null,
    picture:
      withPictures && one.host && one.state !== "failed" ? sitePicture(one.host, one.title) : null,
  });
  const entry = (one: Entry): Entry => {
    if (one.kind === "address")
      return {
        ...one,
        icon: ref(one.host),
        picture: withPictures ? sitePicture(one.host, one.title) : null,
      };
    const base = {
      ...one,
      results: {
        ...one.results,
        picture: withPictures && one.results.state === "read" ? resultsOf(one) : null,
      },
      also: one.also.map((also, n) => ({
        ...also,
        icon: ref(also.host),
        picture: withPictures && n % 3 !== 2 ? sitePicture(also.host, also.title) : null,
      })),
      pages: one.pages.map((page) => ({
        ...page,
        icon: ref(page.host),
        picture: withPictures ? sitePicture(page.host, page.title) : null,
      })),
    };
    if (base.kind === "place") return { ...base, place: place(base.place) };
    if (base.kind === "compare")
      return { ...base, places: [place(base.places[0]), place(base.places[1])] as const };
    return base;
  };
  const day = (one: Day): Day => ({ ...one, entries: one.entries.map(entry) });
  return { today: day(home.today), earlier: home.earlier.map(day) };
}
