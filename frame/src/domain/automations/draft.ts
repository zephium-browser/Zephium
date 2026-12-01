import {
  commands,
  type AutomationDraft,
  type AutomationGrant,
  type AutomationRecipe,
  type AutomationRefusal,
  type AutomationTrigger,
} from "$shared/ipc/bindings";

/** What Zephium proposes from a person's words, for them to review before anything runs. */
export type AutomationProposal = {
  name: string;
  trigger: AutomationTrigger;
  recipe: AutomationRecipe;
  grants: AutomationGrant[];
  summary: string;
};

export const NAME_LIMIT = 160;
const INSTRUCTION_LIMIT = 4096;

/** An https page with a host, as native admits for a page watch; null otherwise. */
export function watchable(raw: string): string | null {
  const text = raw.trim();
  if (!text || text.length > 2048 || /[\s\p{Cc}]/u.test(text)) return null;
  try {
    const url = new URL(text);
    if (url.protocol !== "https:" || !url.hostname.includes(".") || url.username || url.password)
      return null;
    url.hash = "";
    return url.href;
  } catch {
    return null;
  }
}

const REFUSALS = new Set<AutomationRefusal>([
  "invalid",
  "private",
  "not_found",
  "capacity",
  "unavailable",
  "disabled",
  "trigger_unavailable",
  "executor_unavailable",
  "model_refused",
  "time_limit",
]);

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

/**
 * Native reads the words with the area's rules and proposes an automation, off until the
 * person turns it on; or says why it cannot. Anything else it answers is unavailable.
 */
export async function automationDraft(
  text: string,
  area: string,
  name?: string,
): Promise<AutomationProposal | AutomationRefusal> {
  const words = text.trim();
  if (!words || new TextEncoder().encode(words).length > INSTRUCTION_LIMIT) return "invalid";
  let answer: Awaited<ReturnType<typeof commands.automationDraft>>;
  try {
    answer = await commands.automationDraft(words, area);
  } catch {
    return "unavailable";
  }
  if (answer.status === "error") return REFUSALS.has(answer.error) ? answer.error : "unavailable";
  const draft: unknown = answer.data;
  if (
    !isObject(draft) ||
    typeof draft.name !== "string" ||
    !isObject(draft.trigger) ||
    !isObject(draft.recipe) ||
    typeof draft.recipe.instruction !== "string" ||
    !Array.isArray(draft.grants)
  )
    return "unavailable";
  const { trigger, recipe, grants } = draft as AutomationDraft;
  return {
    name: (name ?? draft.name).slice(0, NAME_LIMIT),
    trigger,
    recipe,
    grants,
    summary:
      typeof draft.summary === "string" && draft.summary ? draft.summary : recipe.instruction,
  };
}

/** "Watch this" on a page: a page-change watch, told in the same shape as a draft. */
export function watchProposal(url: string, title: string, instruction: string): AutomationProposal {
  return {
    name: title.trim().slice(0, NAME_LIMIT) || new URL(url).hostname,
    trigger: {
      version: "v1",
      trigger: { kind: "page_change", url, selector: null, threshold: 0 },
    },
    recipe: { version: "v1", instruction: instruction.slice(0, INSTRUCTION_LIMIT), desk: "" },
    grants: [],
    summary: instruction,
  };
}
