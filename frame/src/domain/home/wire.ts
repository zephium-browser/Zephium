import {
  commands,
  type HomeReadingV1,
  type HomeSearchV1_Serialize,
  type MapChange_Serialize,
  type MapFailure,
  type MapTarget,
} from "$shared/ipc/bindings";

/* Map search v2 (stage 2 spec D.12.8) on the generated contract. */

export type {
  HomeReadingV1,
  MapBlock,
  MapDestination,
  MapFact,
  MapGlance,
  MapKind,
  MapReading,
  MapRun,
} from "$shared/ipc/bindings";

export type MapFailureV2 = MapFailure;
export type MapChangeWire = MapChange_Serialize;
export type MapTargetV2 = MapTarget;
/** A search as v2 names its destinations' marks: by destination id, as `places` by slot. */
export type HomeSearchV2 = HomeSearchV1_Serialize;

const READING_EVENT = "zephium:home-map-reading";

export const mapWire = {
  open: (search: string, target: MapTarget, background: boolean) =>
    background
      ? commands.homeOpenTargetBehind(search, 0, target)
      : commands.homeOpenTarget(search, 0, target),
  read: (search: string, id: string) => commands.homeMapRead(search, id),
  image: (search: string, id: string, index: number) =>
    commands.homeMapReadingImage(search, id, index),
  link: (search: string, id: string, link: number, background: boolean) =>
    commands.homeMapReadingLink(search, id, link, background),
  keep: (search: string, id: string) => commands.homeKeepDestination(search, id),
  onReading(listener: (reading: HomeReadingV1) => void): () => void {
    const handler = (event: Event) => listener((event as CustomEvent<HomeReadingV1>).detail);
    window.addEventListener(READING_EVENT, handler);
    return () => window.removeEventListener(READING_EVENT, handler);
  },
};
