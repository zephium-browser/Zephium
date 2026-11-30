import type {
  AutomationGrant,
  AutomationRecipe,
  AutomationRefusal,
  AutomationTrigger,
  TriggerV1,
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

const DAYS = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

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

function schedule(text: string): TriggerV1 {
  const lower = text.toLowerCase();
  let weekdays: number[];
  if (/\bweekdays?\b/u.test(lower)) weekdays = [1, 2, 3, 4, 5];
  else {
    weekdays = DAYS.flatMap((day, index) => (lower.includes(day) ? [index + 1] : []));
    if (!weekdays.length && /\b(weekly|each week|every week)\b/u.test(lower)) weekdays = [1];
  }
  let hour = /\bmorning\b/u.test(lower) ? 8 : /\bevening\b/u.test(lower) ? 18 : 9;
  let minute = 0;
  const at = /\bat (\d{1,2})(?::(\d{2}))?\s*(am|pm)?\b/u.exec(lower);
  if (at) {
    const h = Number(at[1]);
    const m = Number(at[2] ?? 0);
    const pm = at[3] === "pm" && h < 12 ? 12 : at[3] === "am" && h === 12 ? -12 : 0;
    if (h + pm >= 0 && h + pm < 24 && m < 60) {
      hour = h + pm;
      minute = m;
    }
  }
  return { kind: "schedule", hour, minute, weekdays };
}

function nameOf(text: string): string {
  const clause = text
    .replace(/https?:\/\/\S+/gu, "")
    .split(/[.,;:\n]/u)
    .map((part) => part.trim())
    .find(Boolean);
  const words = (clause ?? text.trim()).split(/\s+/u).slice(0, 6).join(" ");
  const name = words.charAt(0).toUpperCase() + words.slice(1);
  return name.slice(0, NAME_LIMIT);
}

/**
 * Frame-local stand-in for native's `automation_draft { text, area }`, which reads the words
 * with the area's rules. Replace with `commands.automationDraft` once bindings carry it. The
 * desk is left for the review to choose.
 */
export async function automationDraft(
  text: string,
  _area: string,
  name?: string,
): Promise<AutomationProposal | AutomationRefusal> {
  const words = text.trim().slice(0, INSTRUCTION_LIMIT);
  if (!words) return "invalid";
  const url = /https:\/\/\S+/u.exec(words);
  const page = url ? watchable(url[0].replace(/[.,;)]+$/u, "")) : null;
  const trigger: TriggerV1 = page
    ? { kind: "page_change", url: page, selector: null, threshold: 0 }
    : schedule(words);
  return {
    name: (name ?? nameOf(words)).slice(0, NAME_LIMIT),
    trigger: { version: "v1", trigger },
    recipe: { version: "v1", instruction: words, desk: "" },
    grants: [],
    summary: words,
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
