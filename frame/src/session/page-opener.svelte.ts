import { settle } from "$domain/operations";
import { commands } from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";
import { notice, show } from "./notice.svelte";

// The tools share one notice. A newer click retires the previous observation,
// even if it came from a different panel. It never cancels a native navigation.
let latest: AbortController | undefined;

export function createPageOpener(scope: () => unknown) {
  let request: AbortController | undefined;
  $effect(() => {
    scope();
    return () => request?.abort();
  });

  return (url: string, newTab = false) => {
    latest?.abort();
    request = new AbortController();
    latest = request;
    void openPage(url, newTab, request.signal);
  };
}

async function openPage(url: string, newTab: boolean, signal: AbortSignal) {
  const previous = notice();
  const fail = () => {
    const current = notice();
    if (!signal.aborted && (!current || current === previous)) show(m.browser_nav_failed());
  };
  try {
    const { outcome } = await settle(commands.browserOpenUrl(url, newTab), undefined, signal);
    if (outcome === "failed" || outcome === "rejected") fail();
  } catch {
    fail();
  }
}
