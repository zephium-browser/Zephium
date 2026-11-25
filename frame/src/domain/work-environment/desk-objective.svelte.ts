type Target = { profile: string; space: string; desk: string; objective: string };

let target = $state.raw<Target | null>(null);

export const deskObjective = {
  request(next: Target) {
    target = next;
  },
  current(profile: string, space: string, desk: string) {
    return target?.profile === profile && target.space === space && target.desk === desk
      ? target
      : null;
  },
  taken(seen: Target) {
    if (target === seen) target = null;
  },
};
