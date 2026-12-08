import type { WorkExecutionFact } from "$shared/ipc/bindings";
import type { EndingView } from "$features/objects";
import { registrableSite, siteName } from "./site";
import * as m from "$shared/i18n/messages";

const hostOf = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./u, "");
  } catch {
    return "";
  }
};

/** "allegro.pl" or "https://allegro.pl/x" names a host; "Allegro" names none. */
const hostIn = (site: string) => {
  const host = hostOf(/^https?:\/\//iu.test(site) ? site : `https://${site.trim()}`);
  return host.includes(".") ? host : "";
};

/**
 * How a run that stopped short ends, from what it recorded. A run with a
 * recorded continuation names its gaps and the blocked site itself (its finish
 * note is the sentence, and its reply closes with it); the frame adds the way
 * on. An older run's ending is worded here from its failed reads. Null for a
 * run that answered.
 */
export function partialEnding(execution: WorkExecutionFact): EndingView | null {
  const steps = execution.steps ?? [];
  const finish = steps.findLast((step) => step.kind.kind === "finish");
  if (!finish || finish.kind.kind !== "finish" || finish.kind.answered !== false) return null;
  const failed = steps.flatMap((step) =>
    step.kind.kind === "read" && step.status === "failed" ? [step.kind.url] : [],
  );
  /** The site as its own pages title themselves: "Allegro", never "allegro.pl". */
  const named = (host: string) =>
    siteName(
      host,
      steps.flatMap((step) =>
        step.kind.kind === "read" && hostOf(step.kind.url) === host && step.local?.page_title
          ? [step.local.page_title]
          : [],
      ),
    );
  const continuation = finish.local?.continuation;
  if (continuation?.kind === "open_site") {
    const given = hostIn(continuation.site);
    const blocked = given
      ? failed.find((url) => registrableSite(hostOf(url)) === registrableSite(given))
      : failed.find((url) => siteName(hostOf(url)) === continuation.site);
    const host = given || (blocked ? hostOf(blocked) : "");
    const site = host ? named(host) : continuation.site;
    const said = finish.note?.trim();
    return {
      ...(said ? { said } : {}),
      site,
      ...(host
        ? {
            offer: {
              label: m.work_session_open_site({ site }),
              url: blocked ?? `https://${host}`,
              host,
            },
          }
        : {}),
    };
  }
  const needs = (execution.parts ?? []).flatMap((part) => (part.need ? [part.need] : []));
  const walled = needs.find(
    (need) =>
      (need.kind === "check" || need.kind === "sign_in" || need.kind === "retry") && need.host,
  );
  const hosts = failed.map(hostOf).filter(Boolean);
  const often = (candidate: string) => hosts.filter((entry) => entry === candidate).length;
  const host =
    (walled && "host" in walled ? walled.host : null) ||
    [...hosts].sort((a, b) => often(b) - often(a))[0] ||
    null;
  if (host) {
    const site = named(host);
    return {
      said:
        walled?.kind === "sign_in"
          ? m.work_ending_sign_in({ site })
          : m.work_ending_blocked({ site }),
      replace: true,
      site,
      offer: { label: m.work_session_open_site({ site }), url: `https://${host}`, host },
    };
  }
  return {
    said: finish.kind.budget_ended ? m.work_ending_budget() : m.work_ending_short(),
    replace: true,
  };
}
