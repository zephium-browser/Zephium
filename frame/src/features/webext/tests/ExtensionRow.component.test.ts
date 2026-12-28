import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import type { WebExtensionView } from "$shared/ipc/bindings";
import ExtensionRow from "../components/ExtensionRow.svelte";

const relaunched = vi.hoisted(() => vi.fn(async () => true));
const actions = vi.hoisted(() => ({
  setEnabled: vi.fn(async () => {}),
  setAccess: vi.fn(async () => {}),
  setUserScripts: vi.fn(async () => {}),
  retry: vi.fn(async () => {}),
  reviewUpdate: vi.fn(async () => {}),
  openOptions: vi.fn(async () => {}),
  uninstall: vi.fn(async () => {}),
  requested: null as string | null,
  isRemovalRequested: vi.fn((id: string) => actions.requested === id),
  settleRemovalRequest: vi.fn(() => {
    actions.requested = null;
  }),
}));

vi.mock("$domain/webext", () => ({ webext: actions }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ appRelaunch: relaunched });
});

afterEach(() => {
  vi.clearAllMocks();
  relaunched.mockResolvedValue(true);
  actions.requested = null;
});

function extension(overrides: Partial<WebExtensionView> = {}): WebExtensionView {
  return {
    profile_id: "profile-a",
    install_id: "install-a",
    id: "eimadpbcbfnmbkopoojfekhnkhdbieeh",
    name: "Dark Reader",
    version: "4.9.130",
    description: "",
    enabled: true,
    icon: null,
    state: "running",
    error: null,
    warnings: [],
    limitations: [],
    access: "all",
    sites: [],
    site_scoped: true,
    has_options: true,
    held_update: null,
    sideloaded: false,
    pinned: false,
    can_allow_user_scripts: false,
    user_scripts_enabled: false,
    user_scripts_restart_required: false,
    ...overrides,
  };
}

test("a running extension shows its version and site access", async () => {
  render(ExtensionRow, { extension: extension({ access: "sites", sites: ["github.com"] }) });
  await expect.element(page.getByText("Version 4.9.130")).toBeVisible();
  await expect.element(page.getByText("1 site")).toBeVisible();
});

test("an extension with limitations says so and lists them on hover", async () => {
  render(ExtensionRow, { extension: extension({ limitations: ["Can't manage downloads"] }) });
  const note = page.getByText("Some features unavailable");
  await expect.element(note).toBeVisible();
  await expect.element(note).toHaveAttribute("title", "Can't manage downloads");
});

test("a failed extension offers a retry", async () => {
  render(ExtensionRow, {
    extension: extension({ state: "failed", error: "The background crashed." }),
  });
  await expect.element(page.getByText(/Couldn't start: The background crashed\./)).toBeVisible();
  await userEvent.click(page.getByRole("button", { name: "Retry" }));
  expect(actions.retry).toHaveBeenCalledWith(
    expect.objectContaining({ profile_id: "profile-a", install_id: "install-a" }),
  );
});

test("an update waiting for approval can be reviewed", async () => {
  render(ExtensionRow, { extension: extension({ held_update: "4.10.0" }) });
  await expect.element(page.getByText(/Version 4\.10\.0 needs your approval/)).toBeVisible();
  await userEvent.click(page.getByRole("button", { name: "Review" }));
  expect(actions.reviewUpdate).toHaveBeenCalledWith("eimadpbcbfnmbkopoojfekhnkhdbieeh");
});

test("the switch turns the extension off", async () => {
  render(ExtensionRow, { extension: extension() });
  await userEvent.click(page.getByRole("switch", { name: "Turn Dark Reader on or off" }));
  expect(actions.setEnabled).toHaveBeenCalledWith("eimadpbcbfnmbkopoojfekhnkhdbieeh", false);
});

test("an extension that asks for user scripts has the switch, off by default", async () => {
  render(ExtensionRow, {
    extension: extension({ name: "Violentmonkey", can_allow_user_scripts: true }),
  });
  const toggle = page.getByRole("switch", { name: "Allow user scripts" });
  await expect.element(toggle).not.toBeChecked();
  await userEvent.click(toggle);
  expect(actions.setUserScripts).toHaveBeenCalledExactlyOnceWith(
    "eimadpbcbfnmbkopoojfekhnkhdbieeh",
    true,
  );
  expect(actions.setEnabled).not.toHaveBeenCalled();
});

test("an extension that does not ask for user scripts has no switch for them", async () => {
  render(ExtensionRow, { extension: extension() });
  await expect.element(page.getByText("Version 4.9.130")).toBeVisible();
  expect(page.getByRole("switch", { name: "Allow user scripts" }).query()).toBeNull();
});

test("a changed user-script choice asks for a restart and restarts the app", async () => {
  render(ExtensionRow, {
    extension: extension({
      can_allow_user_scripts: true,
      user_scripts_enabled: true,
      user_scripts_restart_required: true,
    }),
  });
  await expect.element(page.getByText("Restart Zephium to apply this change.")).toBeVisible();
  await userEvent.click(page.getByRole("button", { name: "Restart Zephium" }));
  expect(relaunched).toHaveBeenCalledOnce();
});

test("a restart that does not start says so", async () => {
  relaunched.mockResolvedValueOnce(false);
  render(ExtensionRow, {
    extension: extension({ can_allow_user_scripts: true, user_scripts_restart_required: true }),
  });
  await userEvent.click(page.getByRole("button", { name: "Restart Zephium" }));
  await expect.element(page.getByText("Zephium couldn't restart. Try again.")).toBeVisible();
});

test("no restart notice appears while the choice matches what the browser has", async () => {
  render(ExtensionRow, {
    extension: extension({ can_allow_user_scripts: true, user_scripts_enabled: true }),
  });
  await expect.element(page.getByRole("switch", { name: "Allow user scripts" })).toBeChecked();
  expect(page.getByText("Restart Zephium to apply this change.").query()).toBeNull();
});

test("removing asks first", async () => {
  render(ExtensionRow, { extension: extension() });
  await userEvent.click(page.getByRole("button", { name: "More for Dark Reader" }));
  await userEvent.click(page.getByRole("menuitem", { name: "Remove" }));
  await expect.element(page.getByText("Remove Dark Reader and its data?")).toBeVisible();
  expect(actions.uninstall).not.toHaveBeenCalled();
  await userEvent.click(page.getByRole("button", { name: "Remove", exact: true }));
  expect(actions.uninstall).toHaveBeenCalledWith("eimadpbcbfnmbkopoojfekhnkhdbieeh");
});

test("Remove… chosen on the extension's toolbar button asks here, once", async () => {
  actions.requested = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
  render(ExtensionRow, { extension: extension() });
  await expect.element(page.getByText("Remove Dark Reader and its data?")).toBeVisible();
  expect(actions.settleRemovalRequest).toHaveBeenCalledOnce();
  expect(actions.uninstall).not.toHaveBeenCalled();
  await userEvent.click(page.getByRole("button", { name: "Keep" }));
  await expect.element(page.getByText("Remove Dark Reader and its data?")).not.toBeInTheDocument();
});

test("a removal asked for another extension leaves this row alone", async () => {
  actions.requested = "another-extension";
  render(ExtensionRow, { extension: extension() });
  await expect.element(page.getByText("Version 4.9.130")).toBeVisible();
  expect(page.getByText("Remove Dark Reader and its data?").query()).toBeNull();
  expect(actions.settleRemovalRequest).not.toHaveBeenCalled();
});

test("specific sites are edited in place and saved as the user typed them", async () => {
  render(ExtensionRow, { extension: extension() });
  await userEvent.click(page.getByRole("button", { name: "More for Dark Reader" }));
  await userEvent.click(page.getByRole("menuitemcheckbox", { name: "On specific sites…" }));
  await userEvent.fill(page.getByRole("textbox", { name: "Add site" }), "github.com");
  await userEvent.keyboard("{Enter}");
  await userEvent.click(page.getByRole("button", { name: "Done" }));
  expect(actions.setAccess).toHaveBeenCalledWith("eimadpbcbfnmbkopoojfekhnkhdbieeh", "sites", [
    "github.com",
  ]);
});

test("a composing Escape stays with the input method", async () => {
  render(ExtensionRow, { extension: extension() });
  await userEvent.click(page.getByRole("button", { name: "More for Dark Reader" }));
  await userEvent.click(page.getByRole("menuitemcheckbox", { name: "On specific sites…" }));
  const field = page.getByRole("textbox", { name: "Add site" });
  await userEvent.fill(field, "github.com");
  const press = (init: KeyboardEventInit) =>
    field
      .element()
      .dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...init }),
      );
  press({ isComposing: true });
  await expect.element(field).toBeVisible();
  press({ isComposing: false });
  await expect.element(field).not.toBeInTheDocument();
});
