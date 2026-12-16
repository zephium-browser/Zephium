import { observe } from "./observe";

type Attempt = { key: unknown; state: "pending" | "copied" | "failed" };

/** A write belongs to the displayed result. A new result or another Copy retires its feedback. */
export function copyFeedback(source: () => unknown) {
  let last = $state.raw<Attempt>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: AbortController | undefined;
  function reset() {
    pending?.abort();
    pending = undefined;
    clearTimeout(timer);
    last = undefined;
  }
  $effect(() => {
    source();
    return reset;
  });

  function state(key?: unknown) {
    return last && last.key === key ? last.state : "idle";
  }
  async function write(text: string, key?: unknown) {
    if (state(key) === "pending") return;
    reset();
    const attempt = new AbortController();
    pending = attempt;
    last = { key, state: "pending" };
    let written: boolean;
    try {
      const result = await observe(navigator.clipboard.writeText(text), 10_000, attempt.signal);
      written = result.state === "received";
    } catch {
      // The host may not expose the clipboard API.
      written = false;
    }
    if (attempt.signal.aborted) return;
    pending = undefined;
    last = { key, state: written ? "copied" : "failed" };
    if (written) timer = setTimeout(reset, 1600);
  }
  return { state, write };
}
