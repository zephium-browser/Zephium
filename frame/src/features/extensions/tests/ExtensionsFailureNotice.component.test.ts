import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import "$shared/ui/Menu/surface.css";
import ExtensionsSection from "../components/ExtensionsSection.svelte";

// The notice names its reason in the interface language, so its words come
// from the catalog: a reason the component writes itself keeps its English
// text in every locale.
const native = vi.hoisted(() => ({ failure: "tab_discarded" as string | null }));
vi.mock("$domain/extensions", () => ({
  extensions: {
    activeActions: () => [],
    failureReason: () => native.failure,
    isInvoking: () => false,
    actionShortcut: () => null,
    consumeActionShortcut: () => false,
    invoke: vi.fn(),
  },
}));
vi.mock("$domain/webext", () => ({
  webext: {
    isAvailable: () => true,
    canManage: () => true,
    byInstall: () => null,
    pinnedCount: () => 0,
    MAX_PINNED: 3,
    setPinned: vi.fn(),
    requestRemoval: vi.fn(),
    openOptions: vi.fn(),
  },
}));
vi.mock("$domain/tabs", () => ({
  ZERO_PROJECTION_REVISION: "0".repeat(32),
  tabs: { profile: () => ({ id: "profile" }), activeId: () => "tab" },
}));
vi.mock("$domain/surface", () => ({ surface: { open: vi.fn(async () => {}) } }));
vi.mock("$shared/i18n/messages", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$shared/i18n/messages")>();
  return {
    ...actual,
    webext_action_failed_tab_discarded: () => "The tab is sleeping.",
    webext_action_failed_capacity: () => "The queue is full.",
  };
});

beforeEach(() => {
  native.failure = "tab_discarded";
});

test("the action failure notice takes its words from the message catalog", async () => {
  const screen = await render(ExtensionsSection);
  await expect.element(screen.getByRole("status")).toHaveTextContent("The tab is sleeping.");
});

test("a full action queue names its own catalog message", async () => {
  native.failure = "capacity_exceeded";
  const screen = await render(ExtensionsSection);
  await expect.element(screen.getByRole("status")).toHaveTextContent("The queue is full.");
});
