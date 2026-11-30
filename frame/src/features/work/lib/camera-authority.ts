import { validRevision } from "$shared/ipc/work-identity";

const QUIET_MS = 240;
type Gesture = "pan" | "drag" | "pinch" | "resize" | "marquee";

export function cameraAuthority(initial: string | undefined, settled: () => void) {
  let revision = validRevision(initial) ? BigInt(initial) : 0n;
  let local = false;
  let disposed = false;
  const held = new Set<Gesture>();
  let deadline = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function finish() {
    timer = undefined;
    if (held.size) return;
    const left = deadline - performance.now();
    if (left > 0) timer = setTimeout(finish, left);
    else {
      local = false;
      settled();
    }
  }

  function moved() {
    if (disposed) return;
    local = true;
    deadline = performance.now() + QUIET_MS;
    if (!held.size && timer === undefined) timer = setTimeout(finish, QUIET_MS);
  }

  function newer(next: string | undefined) {
    if (!validRevision(next) || BigInt(next) <= revision) return false;
    revision = BigInt(next);
    return true;
  }

  return {
    get disposed() {
      return disposed;
    },
    get local() {
      return local;
    },
    moved,
    take(basis: string | undefined) {
      newer(basis);
      moved();
    },
    hold(gesture: Gesture) {
      held.add(gesture);
      moved();
    },
    release(gesture: Gesture) {
      if (!held.delete(gesture)) return;
      moved();
    },
    admit(next: string) {
      return !disposed && newer(next) && !local;
    },
    blur() {
      if (held.size) {
        held.clear();
        moved();
      }
    },
    destroy() {
      disposed = true;
      clearTimeout(timer);
    },
  };
}
