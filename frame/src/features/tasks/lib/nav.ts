import * as m from "$shared/i18n/messages";
import type { MenuEntry } from "$shared/ui/Menu";
import type { TasksModel } from "./model.svelte";
import { readPlace, samePlace, writePlace, type Place } from "./place";

export type NavItem = {
  place: Place | null;
  label: string;
  count: number | null;
  depth: 0 | 1;
  /** Opens the Inbox tool rather than a place here. */
  inbox?: boolean;
};

/** Every place the tool can look, with the counts Rust gave, in the order the nav draws. */
export function navItems(model: TasksModel): {
  top: NavItem[];
  areas: NavItem[];
  bottom: NavItem[];
} {
  const counts = model.view.counts ?? model.projects.counts;
  const top: NavItem[] = [
    {
      place: { kind: "today" },
      label: m.tasks_place_today(),
      count: counts ? counts.today + counts.overdue : null,
      depth: 0,
    },
    { place: { kind: "upcoming" }, label: m.tasks_place_upcoming(), count: null, depth: 0 },
    {
      place: { kind: "agents" },
      label: m.tasks_place_agents(),
      count: counts ? counts.running + counts.needs_you : null,
      depth: 0,
    },
    {
      place: null,
      label: m.tasks_place_inbox(),
      count: counts?.inbox ?? null,
      depth: 0,
      inbox: true,
    },
  ];
  const areas: NavItem[] = [];
  for (const area of model.areas.areas) {
    areas.push({
      place: { kind: "area", area: area.space.id },
      label: area.space.name,
      count: area.counts.open || null,
      depth: 0,
    });
    for (const one of model.projects.inArea(area.space.id))
      if (one.project.state !== "done")
        areas.push({
          place: { kind: "project", project: one.project.id },
          label: one.project.title,
          count: one.open || null,
          depth: 1,
        });
  }
  const bottom: NavItem[] = [
    { place: { kind: "done" }, label: m.tasks_place_done(), count: null, depth: 0 },
    { place: { kind: "trash" }, label: m.tasks_place_trash(), count: null, depth: 0 },
  ];
  return { top, areas, bottom };
}

export const INBOX_ID = "inbox";

/** The same places as a menu, for the panel's title. */
export function navMenu(model: TasksModel): MenuEntry[] {
  const { top, areas, bottom } = navItems(model);
  const item = (one: NavItem): MenuEntry => ({
    kind: "item",
    id: one.inbox ? INBOX_ID : writePlace(one.place!),
    label: one.label,
    hint: one.count ? String(one.count) : undefined,
    checked: !one.inbox && !model.query && samePlace(one.place!, model.place),
  });
  // An area with projects opens onto them; the area itself is the first entry inside.
  const grouped: MenuEntry[] = [];
  areas.forEach((one, at) => {
    if (one.depth) return;
    const children = [];
    for (let next = at + 1; next < areas.length && areas[next]!.depth; next++)
      children.push(areas[next]!);
    if (!children.length) grouped.push(item(one));
    else
      grouped.push({
        kind: "submenu",
        label: one.label,
        entries: [
          { ...item(one), label: m.tasks_area_all({ area: one.label }) } as MenuEntry,
          { kind: "separator" },
          ...children.map(item),
        ],
      });
  });
  return [
    ...top.map(item),
    ...(grouped.length
      ? [{ kind: "heading" as const, label: m.tasks_place_areas() }, ...grouped]
      : []),
    { kind: "separator" },
    ...bottom.map(item),
  ];
}

/** The place a menu entry names. */
export const placeOf = (id: string) => readPlace(id);

/** What the panel's title says. */
export function placeTitle(model: TasksModel): string {
  if (model.query.trim()) return m.tasks_results();
  const place = model.place;
  switch (place.kind) {
    case "today":
      return m.tasks_place_today();
    case "upcoming":
      return m.tasks_place_upcoming();
    case "agents":
      return m.tasks_place_agents();
    case "area":
      return model.names.area(place.area) ?? m.tasks_place_areas();
    case "project":
      return model.names.project(place.project) ?? m.tasks_section_projects();
    case "done":
      return m.tasks_place_done();
    case "trash":
      return m.tasks_place_trash();
  }
}
