import {
  CheckListIcon,
  Download01Icon,
  Edit02Icon,
  HourglassIcon,
  ZapIcon,
} from "@hugeicons/core-free-icons";

/** The tools' own marks: open line glyphs on the 24px grid at one stroke, never
 *  framed like the pictures that stand for apps and sites. */
export const toolGlyphs = {
  tasks: CheckListIcon,
  automations: ZapIcon,
  notes: Edit02Icon,
  time: HourglassIcon,
  downloads: Download01Icon,
} as const;
