import {
  Calendar03Icon,
  CheckListIcon,
  Clock01Icon,
  GithubIcon,
  Globe02Icon,
  Mail01Icon,
  Search01Icon,
  ViewIcon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/svelte";
import type { TriggerV1 } from "$shared/ipc/bindings";

export const GLYPHS: Readonly<Record<TriggerV1["kind"], IconSvgElement>> = {
  schedule: Clock01Icon,
  page_change: ViewIcon,
  new_results: Search01Icon,
  task_due: CheckListIcon,
  mail: Mail01Icon,
  calendar: Calendar03Icon,
  github: GithubIcon,
  site_open: Globe02Icon,
};
