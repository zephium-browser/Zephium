import type { SessionSource, SessionTile } from "./model";

const empty: readonly SessionTile[] = Object.freeze([]);
let active = $state.raw<{ source: SessionSource } | null>(null);

export function provideSessionSource(source: SessionSource): () => void {
  const registration = { source };
  active = registration;
  return () => {
    if (active === registration) active = null;
  };
}

export const sessions = {
  get source(): SessionSource | null {
    return active?.source ?? null;
  },
  tiles(profile: string, desk: string): readonly SessionTile[] {
    return active?.source.tiles(profile, desk) ?? empty;
  },
};
