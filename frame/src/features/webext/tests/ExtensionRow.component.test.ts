import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import { IS_WINDOWS } from "$shared/platform";
import type { WebExtensionView } from "$shared/ipc/bindings";
import ExtensionRow from "../components/ExtensionRow.svelte";

const actions = vi.hoisted(() => ({
  setEnabled: vi.fn(async () => {}),
  setAccess: vi.fn(async () => ({ status: "ok", data: null })),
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

afterEach(() => {
  vi.clearAllMocks();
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
    ...overrides,
  };
}

test("a running extension shows its version and site access", async () => {
  render(ExtensionRow, { extension: extension({ access: "sites", sites: ["github.com"] }) });
  await expect.element(page.getByText("Version 4.9.130")).toBeVisible();
  await expect.element(page.getByText("1 site")).toBeVisible();
});

test("the access summary opens the site editor from the keyboard", async () => {
  render(ExtensionRow, { extension: extension({ access: "sites", sites: ["example.org"] }) });
  const button = page.getByRole("button", { name: /Sites Dark Reader can use.*1 site/u });
  (button.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  const sites = page.getByRole("menuitemcheckbox", { name: "On specific sites…" });
  await expect.element(sites).toHaveAttribute("aria-checked", "true");
  await sites.click();
  const field = page.getByRole("textbox", { name: "Add site" });
  await expect.element(field).toHaveFocus();
  await expect.element(page.getByText("example.org")).toBeVisible();
  expect(actions.setAccess).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  await expect.element(field).not.toBeInTheDocument();
  await expect.element(button).toHaveFocus();
});

test("closing the site editor after disabling the extension focuses More", async () => {
  const screen = await render(ExtensionRow, { extension: extension() });
  const button = page.getByRole("button", { name: /Sites Dark Reader can use/u });
  await button.click();
  await page.getByRole("menuitemcheckbox", { name: "On specific sites…" }).click();
  const field = page.getByRole("textbox", { name: "Add site" });
  await expect.element(field).toHaveFocus();
  await screen.rerender({ extension: extension({ enabled: false }) });
  await expect.element(button).not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  await expect.element(field).not.toBeInTheDocument();
  await expect.element(page.getByRole("button", { name: "More for Dark Reader" })).toHaveFocus();
  expect(actions.setAccess).not.toHaveBeenCalled();
});

test("an extension that does not request site access has no access menu", async () => {
  render(ExtensionRow, { extension: extension({ site_scoped: false }) });
  await expect
    .element(page.getByRole("button", { name: /Sites Dark Reader can use/u }))
    .not.toBeInTheDocument();
  await page.getByRole("button", { name: "More for Dark Reader" }).click();
  await expect.element(page.getByRole("menuitem", { name: "Options" })).toBeVisible();
  await expect
    .element(page.getByRole("menuitemcheckbox", { name: "On specific sites…" }))
    .not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
});

test("the access menu keeps the platform choices and Cancel makes no changes", async () => {
  render(ExtensionRow, { extension: extension() });
  const button = page.getByRole("button", { name: /Sites Dark Reader can use.*All sites/u });
  await button.click();
  const clickOnly = page.getByRole("menuitemcheckbox", { name: "When you click it" });
  if (IS_WINDOWS) await expect.element(clickOnly).not.toBeInTheDocument();
  else await expect.element(clickOnly).toBeVisible();
  await page.getByRole("menuitemcheckbox", { name: "On specific sites…" }).click();
  await page.getByRole("textbox", { name: "Add site" }).fill("example.org");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.element(button).toHaveFocus();
  expect(actions.setAccess).not.toHaveBeenCalled();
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
  expect(actions.setAccess).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({
      id: "eimadpbcbfnmbkopoojfekhnkhdbieeh",
      profile_id: "profile-a",
      install_id: "install-a",
    }),
    "sites",
    ["github.com"],
  );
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
