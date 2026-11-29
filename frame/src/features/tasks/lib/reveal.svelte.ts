/** A task another surface asked the Tasks tool to open, for the next tool of that profile to take. */
let asked = $state.raw<{ profile: string; id: string } | null>(null);

export function revealTask(profile: string, id: string) {
  asked = { profile, id };
}

/** The task asked for this profile, read once. */
export function takeReveal(profile: string): string | null {
  const ask = asked;
  if (!ask || ask.profile !== profile) return null;
  asked = null;
  return ask.id;
}

export const revealAsked = (profile: string) => asked?.profile === profile;
