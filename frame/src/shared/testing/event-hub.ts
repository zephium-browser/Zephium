/**
 * Native events for unit tests that run without a DOM: `events.<name>.listen` as the
 * transport offers it, and `emit` to deliver a payload to every listener of that name.
 */
export function eventHub<Name extends string>(...names: Name[]) {
  const listeners = new Map<string, Set<(event: { payload: unknown }) => void>>();
  const events = Object.fromEntries(
    names.map((name) => [
      name,
      {
        listen: (listener: (event: { payload: unknown }) => void) => {
          const set = listeners.get(name) ?? new Set();
          set.add(listener);
          listeners.set(name, set);
          return Promise.resolve(() => void set.delete(listener));
        },
      },
    ]),
  ) as Record<
    Name,
    { listen: (listener: (event: { payload: never }) => void) => Promise<() => void> }
  >;
  return {
    events,
    emit(name: Name, payload: unknown) {
      for (const listener of listeners.get(name) ?? []) listener({ payload });
    },
    listening: (name: Name) => listeners.get(name)?.size ?? 0,
  };
}
