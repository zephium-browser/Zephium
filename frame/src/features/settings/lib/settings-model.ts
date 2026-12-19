import { IS_WINDOWS } from "$shared/platform";
import { preferences } from "$domain/preferences";
import { fields, type FieldId } from "./catalog";
import { extensionLink, showPreviews, shownSections } from "./settings-sections";

export { groups, sections, type SettingsSection } from "./settings-sections";
export { showPreviews, shownSections };
export const EXTENSIONS_TARGET = "browser:extensions";

/** Rows that are mounted only after the parent setting is changed. */
export const parentSetting: ReadonlyMap<string, FieldId> = new Map<FieldId, FieldId>([
  ["general.startup-pages", "general.startup"],
  ["network.proxy-address", "network.proxy"],
  ["ntp.dim", "ntp.background"],
  ["appearance.tint", "appearance.material"],
]);

function availableFields() {
  return Object.entries(fields).filter(([id]) => {
    if (id === "appearance.tint") return !IS_WINDOWS;
    if (id === "ntp.focus") return preferences.enabled("time");
    if (id === "ntp.tasks") return preferences.enabled("tasks");
    return true;
  });
}

export function searchSettings(query: string) {
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  const matches = (text: string) => words.every((word) => text.toLocaleLowerCase().includes(word));
  const offered = shownSections();
  const shown = new Set<string>(offered.map((section) => section.id));
  const results = availableFields()
    .filter(
      ([, field]) =>
        shown.has(field.section) &&
        (showPreviews || !("preview" in field)) &&
        (!("windowsOnly" in field) || IS_WINDOWS) &&
        matches(field.label() + " " + field.description()),
    )
    .map(([id, field]) => ({
      id,
      section: field.section,
      label: field.label,
      description: field.description,
      target: id as string | null,
    }));
  const destinations = offered
    .filter(
      (section) =>
        matches(section.title()) && !results.some((field) => field.section === section.id),
    )
    .map((section) => ({
      id: `section:${section.id}`,
      section: section.id,
      label: section.title,
      description: section.description,
      target: null as string | null,
    }));
  const links = matches(extensionLink.title() + " " + extensionLink.description())
    ? [
        {
          id: `link:${extensionLink.id}`,
          section: "browser" as const,
          label: extensionLink.title,
          description: extensionLink.description,
          target: EXTENSIONS_TARGET as string | null,
        },
      ]
    : [];
  return [...destinations, ...links, ...results];
}
export function searchSections(query: string) {
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  const available = availableFields().map(([, field]) => field);
  return shownSections().filter((section) =>
    words.every((word) =>
      [
        section.title(),
        section.description(),
        ...available
          .filter(
            (f) =>
              f.section === section.id &&
              (showPreviews || !("preview" in f)) &&
              (!("windowsOnly" in f) || IS_WINDOWS),
          )
          .flatMap((f) => [f.label(), f.description()]),
      ]
        .join(" ")
        .toLocaleLowerCase()
        .includes(word),
    ),
  );
}
