import type { WorkExecutionFact } from "$shared/ipc/bindings";
import type { EndingView } from "$features/objects";
import { siteName } from "./site";
import * as m from "$shared/i18n/messages";

const hostOf = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./u, "");
  } catch {
    return "";
  }
};

/**
 * How a run that stopped short ends, in plain words from what it recorded:
 * the site that kept it from finishing and the one step that helps, else why
 * it stopped. Null for a run that answered.
 */
export function partialEnding(execution: WorkExecutionFact): EndingView | null {
  const finish = (execution.steps ?? []).findLast((step) => step.kind.kind === "finish");
  if (!finish || finish.kind.kind !== "finish" || finish.kind.answered !== false) return null;
  const needs = (execution.parts ?? []).flatMap((part) => (part.need ? [part.need] : []));
  const walled = needs.find(
    (need) =>
      (need.kind === "check" || need.kind === "sign_in" || need.kind === "retry") && need.host,
  );
  const failed = (execution.steps ?? []).flatMap((step) =>
    step.kind.kind === "read" && step.status === "failed" ? [hostOf(step.kind.url)] : [],
  );
  const often = (candidate: string) => failed.filter((entry) => entry === candidate).length;
  const host =
    (walled && "host" in walled ? walled.host : null) ||
    [...failed].filter(Boolean).sort((a, b) => often(b) - often(a))[0] ||
    null;
  if (host) {
    // The site as its own pages title themselves: "Allegro", never "allegro.pl".
    const titles = (execution.steps ?? []).flatMap((step) =>
      step.kind.kind === "read" && hostOf(step.kind.url) === host && step.local?.page_title
        ? [step.local.page_title]
        : [],
    );
    const site = siteName(host, titles);
    return {
      said:
        walled?.kind === "sign_in"
          ? m.work_ending_sign_in({ site })
          : m.work_ending_blocked({ site }),
      offer: { kind: "open", label: m.work_ending_open({ site }), url: `https://${host}`, host },
    };
  }
  return { said: finish.kind.budget_ended ? m.work_ending_budget() : m.work_ending_short() };
}
