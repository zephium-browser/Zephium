export type Session = { start(): Promise<void>; refresh(): Promise<void>; dispose(): void };

/** A surface handing over to the next (the list to an editor) keeps the session listening. */
const LINGER_MS = 1500;

/**
 * One session per profile, shared by every surface showing it and listening only
 * while one does. A released session keeps what it last read, so reopening draws
 * at once and reads again behind it.
 */
export function holder<T extends Session>(make: (profile: string) => T) {
  const held = new Map<
    string,
    { session: T; count: number; live: boolean; idle?: ReturnType<typeof setTimeout> }
  >();
  return (profile: string) => {
    let entry = held.get(profile);
    if (!entry) held.set(profile, (entry = { session: make(profile), count: 0, live: false }));
    const one = entry;
    one.count++;
    clearTimeout(one.idle);
    if (!one.live) {
      one.live = true;
      void one.session.start();
    } else if (one.count === 1) void one.session.refresh();
    let released = false;
    return {
      session: one.session,
      release() {
        if (released) return;
        released = true;
        if (--one.count > 0) return;
        one.idle = setTimeout(() => {
          if (one.count > 0) return;
          one.live = false;
          one.session.dispose();
        }, LINGER_MS);
      },
    };
  };
}
