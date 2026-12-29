import { preferences } from "$domain/preferences";
import { tabs } from "$domain/tabs";
import { IS_WINDOWS } from "$shared/platform";
import { fields } from "./catalog";
import { extensionLink, showPreviews, shownSections } from "./settings-sections";

export { groups, sections, type SettingsSection } from "./settings-sections";
export { showPreviews, shownSections };
export const EXTENSIONS_TARGET = "browser:extensions";

function searchable(field: (typeof fields)[keyof typeof fields]) {
  if ("preview" in field && !showPreviews) return false;
  if ("windowsOnly" in field && !IS_WINDOWS) return false;
  if ("requiresAi" in field && !preferences.aiEnabled()) return false;
  if (!("regularProfileOnly" in field)) return true;
  const profile = tabs.profile();
  return !!profile && profile.kind !== "incognito";
}

export function searchSettings(query: string) {
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  const matches = (text: string) => words.every((word) => text.toLocaleLowerCase().includes(word));
  const offered = shownSections();
  const shown = new Set<string>(offered.map((section) => section.id));
  const results = Object.entries(fields)
    .filter(
      ([, field]) =>
        shown.has(field.section) &&
        searchable(field) &&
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
  return shownSections().filter((section) =>
    words.every((word) =>
      [
        section.title(),
        section.description(),
        ...Object.values(fields)
          .filter((field) => field.section === section.id && searchable(field))
          .flatMap((f) => [f.label(), f.description()]),
      ]
        .join(" ")
        .toLocaleLowerCase()
        .includes(word),
    ),
  );
}
