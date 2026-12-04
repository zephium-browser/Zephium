import {
  CodeIcon,
  FileEditIcon,
  Search01Icon,
  SunriseIcon,
  ViewIcon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/svelte";
import type { TriggerV1 } from "$shared/ipc/bindings";
import type { AutomationProposal } from "$domain/automations";
import * as m from "$shared/i18n/messages";

export type AutomationCategory = "watch" | "research" | "reports" | "day" | "dev";
export type AutomationTemplate = {
  id: string;
  category: AutomationCategory;
  title: () => string;
  detail: () => string;
  trigger: TriggerV1;
};

export const CATEGORIES: readonly {
  id: AutomationCategory;
  title: () => string;
  icon: IconSvgElement;
}[] = [
  { id: "watch", title: m.automations_watch, icon: ViewIcon },
  { id: "research", title: m.automations_research, icon: Search01Icon },
  { id: "reports", title: m.automations_reports, icon: FileEditIcon },
  { id: "day", title: m.automations_day, icon: SunriseIcon },
  { id: "dev", title: m.automations_dev, icon: CodeIcon },
];

const at = (hour: number, weekdays: number[] = []): TriggerV1 => ({
  kind: "schedule",
  hour,
  minute: 0,
  weekdays,
});
const page: TriggerV1 = { kind: "page_change", url: "", selector: null, threshold: 0 };
const WEEKDAYS = [1, 2, 3, 4, 5];

export const TEMPLATES: readonly AutomationTemplate[] = [
  {
    id: "price",
    category: "watch",
    title: m.automation_price,
    detail: m.automation_price_detail,
    trigger: page,
  },
  {
    id: "change",
    category: "watch",
    title: m.automation_change,
    detail: m.automation_change_watch,
    trigger: page,
  },
  {
    id: "topic",
    category: "research",
    title: m.automation_topic,
    detail: m.automation_topic_detail,
    trigger: at(9, [5]),
  },
  {
    id: "rivals",
    category: "research",
    title: m.automation_rivals,
    detail: m.automation_rivals_detail,
    trigger: at(9, [1]),
  },
  {
    id: "week",
    category: "reports",
    title: m.automation_week,
    detail: m.automation_week_detail,
    trigger: at(9, [1]),
  },
  {
    id: "morning",
    category: "day",
    title: m.automation_morning,
    detail: m.automation_morning_detail,
    trigger: at(8, WEEKDAYS),
  },
  {
    id: "captures",
    category: "day",
    title: m.automation_captures,
    detail: m.automation_captures_detail,
    trigger: at(18),
  },
  {
    id: "releases",
    category: "dev",
    title: m.automation_releases,
    detail: m.automation_releases_detail,
    trigger: at(9),
  },
  {
    id: "reviews",
    category: "dev",
    title: m.automation_reviews,
    detail: m.automation_reviews_detail,
    trigger: at(9, WEEKDAYS),
  },
];

/** A template as a review, written here: no model is asked, so it is there at once and
 *  works without a model. The person names the page or topic on the card before it runs. */
export const proposalOf = (template: AutomationTemplate): AutomationProposal => ({
  name: template.title(),
  trigger: { version: "v1", trigger: template.trigger },
  recipe: { version: "v1", instruction: template.detail(), desk: "" },
  grants: [],
  summary: template.detail(),
});
