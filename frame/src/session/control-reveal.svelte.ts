type SessionReveal = { profile: string; space: string; session: string; area: string };
let pending = $state.raw<SessionReveal | null>(null);

export const controlReveal = {
  session: () => pending,
  set: (value: SessionReveal | null) => {
    pending = value;
  },
};
