import type { SpaceView, TabView, WebExtensionView } from "../ipc/bindings";

export const revision = (value: number): string => value.toString(16).padStart(32, "0");
export function tabFixture(overrides: Partial<TabView> = {}): TabView {
  return {
    id: "tab-1",
    projection_revision: revision(1),
    title: "Example",
    url: "https://example.com/",
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    icon: null,
    ...overrides,
  };
}

export function spaceFixture(
  id: string,
  name: string,
  overrides: Partial<SpaceView> = {},
): SpaceView {
  return { id, name, icon: null, color: 0, theme: null, tabs: 0, previews: [], ...overrides };
}

export function extensionFixture(
  id: string,
  overrides: Partial<WebExtensionView> = {},
): WebExtensionView {
  return {
    profile_id: "profile",
    install_id: `install-${id}`,
    id,
    name: id,
    version: "1.0",
    description: "",
    enabled: true,
    icon: null,
    state: "running",
    error: null,
    warnings: [],
    limitations: [],
    access: "all",
    sites: [],
    site_scoped: false,
    has_options: false,
    held_update: null,
    sideloaded: false,
    pinned: false,
    ...overrides,
  };
}
