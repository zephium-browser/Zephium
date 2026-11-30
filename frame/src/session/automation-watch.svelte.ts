/** A "Watch this" asked from a map or a result, for the Automations page to review. */
export type WatchRequest = { serial: number; url: string; title: string; instruction: string };

let asked = $state.raw<WatchRequest | null>(null);
let serial = 0;

export const automationWatch = {
  get asked(): WatchRequest | null {
    return asked;
  },
  ask(url: string, title: string, instruction: string) {
    asked = { serial: ++serial, url, title, instruction };
  },
  /** Takes the request once; a second taker gets nothing. */
  take(): WatchRequest | null {
    const one = asked;
    asked = null;
    return one;
  },
};
