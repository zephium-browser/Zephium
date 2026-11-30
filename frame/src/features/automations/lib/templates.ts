import {
  CodeIcon,
  FileEditIcon,
  Search01Icon,
  SunriseIcon,
  ViewIcon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/svelte";
import * as m from "$shared/i18n/messages";

/**
 * Frame-local until native owns automations: replace with the generated
 * automation and template records when `browser.automations` lands.
 */
export type AutomationCategory = "watch" | "research" | "reports" | "day" | "dev";
export type AutomationTemplate = {
  id: string;
  category: AutomationCategory;
  title: () => string;
  detail: () => string;
};
export type Automation = { id: string; title: string; schedule: string; needsYou: boolean };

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

export const TEMPLATES: readonly AutomationTemplate[] = [
  { id: "price", category: "watch", title: m.automation_price, detail: m.automation_price_detail },
  {
    id: "change",
    category: "watch",
    title: m.automation_change,
    detail: m.automation_change_detail,
  },
  {
    id: "topic",
    category: "research",
    title: m.automation_topic,
    detail: m.automation_topic_detail,
  },
  {
    id: "rivals",
    category: "research",
    title: m.automation_rivals,
    detail: m.automation_rivals_detail,
  },
  { id: "week", category: "reports", title: m.automation_week, detail: m.automation_week_detail },
  {
    id: "reading",
    category: "reports",
    title: m.automation_reading,
    detail: m.automation_reading_detail,
  },
  {
    id: "morning",
    category: "day",
    title: m.automation_morning,
    detail: m.automation_morning_detail,
  },
  {
    id: "captures",
    category: "day",
    title: m.automation_captures,
    detail: m.automation_captures_detail,
  },
  {
    id: "releases",
    category: "dev",
    title: m.automation_releases,
    detail: m.automation_releases_detail,
  },
  {
    id: "reviews",
    category: "dev",
    title: m.automation_reviews,
    detail: m.automation_reviews_detail,
  },
];
