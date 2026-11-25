type Target = { profile: string; space: string; desk: string; objective: string };
type Scope = Omit<Target, "objective">;

let target = $state.raw<Target | null>(null);
let letGo = $state.raw<(Scope & { serial: number }) | null>(null);
let serial = 0;
const same = (a: Scope | null, b: Scope) =>
  a?.profile === b.profile && a.space === b.space && a.desk === b.desk;

export const deskObjective = {
  request(next: Target) {
    target = next;
  },
  current(profile: string, space: string, desk: string) {
    return same(target, { profile, space, desk }) ? target : null;
  },
  taken(seen: Target) {
    if (target === seen) target = null;
  },
  /** A new agent starts its own run: the request the desk had in hand is let go. */
  release(scope: Scope) {
    if (same(target, scope)) target = null;
    letGo = { ...scope, serial: ++serial };
  },
  released(profile: string, space: string, desk: string) {
    return letGo && same(letGo, { profile, space, desk }) ? letGo.serial : 0;
  },
};
