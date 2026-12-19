import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import type { SitePermissionsView } from "$shared/ipc/bindings";
import SiteSettings from "../components/SiteSettings.svelte";

const native = vi.hoisted(() => ({
  list: vi.fn<(origin?: string) => Promise<SitePermissionsView | null>>(),
  set: vi.fn(async () => true),
  switchProfile: (_id: string) => {},
}));
vi.mock("$domain/permissions", () => ({ sitePermissions: native }));
vi.mock("$domain/tabs", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const active = new SvelteMap([["id", "personal"]]);
  native.switchProfile = (id) => active.set("id", id);
  return { tabs: { profile: () => ({ id: active.get("id") }) } };
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  native.set.mockResolvedValue(true);
  native.switchProfile("personal");
});

const saved: SitePermissionsView = {
  private: false,
  complete: true,
  kinds: ["camera", "microphone", "geolocation", "popups"],
  entries: [
    { origin: "https://meet.example", kind: "camera", decision: "allow", scheme: null },
    { origin: "https://maps.example", kind: "geolocation", decision: "block", scheme: null },
    { origin: "https://mail.example", kind: "popups", decision: "allow", scheme: null },
  ],
};

test("saved decisions are grouped by permission and can be changed or removed", async () => {
  native.list.mockResolvedValue(saved);
  render(SiteSettings);
  await expect.element(page.getByRole("region", { name: "Camera" })).toBeVisible();
  await expect.element(page.getByRole("region", { name: "Location" })).toBeVisible();
  await expect.element(page.getByRole("region", { name: "Pop-ups & redirects" })).toBeVisible();
  await expect.element(page.getByRole("region", { name: "Microphone" })).not.toBeInTheDocument();

  await page.getByRole("button", { name: "Location · https://maps.example" }).click();
  await page.getByRole("option", { name: "Allow" }).click();
  expect(native.set).toHaveBeenLastCalledWith("https://maps.example", "geolocation", "allow", null);

  await page.getByRole("button", { name: "Remove https://meet.example" }).click();
  expect(native.set).toHaveBeenLastCalledWith("https://meet.example", "camera", null, null);
  expect(native.list).toHaveBeenCalledTimes(3);
});

test("an app link grant names its scheme, offers no Block and is removed by scheme", async () => {
  const link = (scheme: string) => ({
    origin: "https://meet.example",
    kind: "app_links" as const,
    decision: "allow" as const,
    scheme,
  });
  native.list.mockResolvedValue({
    ...saved,
    kinds: [...saved.kinds, "app_links"],
    entries: [link("zoommtg"), link("msteams")],
  });
  render(SiteSettings);
  await expect.element(page.getByRole("region", { name: "Links to apps" })).toBeVisible();
  await expect.element(page.getByText("zoommtg links", { exact: true })).toBeVisible();
  await expect.element(page.getByText("msteams links", { exact: true })).toBeVisible();

  await page
    .getByRole("button", { name: "Links to apps · https://meet.example · zoommtg links" })
    .click();
  await expect.element(page.getByRole("option", { name: "Allow" })).toBeVisible();
  await expect.element(page.getByRole("option", { name: "Block" })).not.toBeInTheDocument();
  await page.getByRole("option", { name: "Allow" }).click();

  await page.getByRole("button", { name: "Remove https://meet.example · zoommtg links" }).click();
  expect(native.set).toHaveBeenLastCalledWith("https://meet.example", "app_links", null, "zoommtg");
});

test("an unavailable list can be retried from the keyboard without changing any decisions", async () => {
  native.list.mockResolvedValueOnce(null).mockResolvedValueOnce({
    ...saved,
    entries: [
      { origin: "https://meet.example", kind: "microphone", decision: "block", scheme: null },
    ],
  });
  const screen = await render(SiteSettings);
  const retry = screen.getByRole("button", { name: "Try again" });
  await expect.element(retry).toBeVisible();
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  const microphone = page.getByRole("button", { name: "Microphone · https://meet.example" });
  await expect.element(microphone).toHaveTextContent("Block");
  await expect.element(microphone).toHaveFocus();
  expect(native.set).not.toHaveBeenCalled();
  expect(native.list).toHaveBeenCalledTimes(2);
});

test("a late retry cannot restore the last profile's list", async () => {
  let finish!: (view: SitePermissionsView) => void;
  native.list
    .mockResolvedValueOnce(null)
    .mockReturnValueOnce(new Promise<SitePermissionsView>((resolve) => (finish = resolve)))
    .mockResolvedValueOnce({ ...saved, private: true, entries: [] });
  const screen = await render(SiteSettings);
  const retry = screen.getByRole("button", { name: "Try again" });
  try {
    await retry.click();
    await expect.element(retry).toBeDisabled();
    native.switchProfile("work");
    await expect.element(retry).not.toBeInTheDocument();
    expect(native.list).toHaveBeenCalledTimes(2);
  } finally {
    finish(saved);
  }
  await expect
    .element(page.getByText("Private windows don't keep site permissions."))
    .toBeVisible();
  await expect.element(page.getByText("https://meet.example")).not.toBeInTheDocument();
  expect(native.list).toHaveBeenCalledTimes(3);
  expect(native.set).not.toHaveBeenCalled();
});

test("a partial read stays distinct from an empty list and a late reply leaves focus alone", async () => {
  let finish!: (view: SitePermissionsView) => void;
  native.list
    .mockResolvedValueOnce({ ...saved, complete: false, entries: [] })
    .mockReturnValueOnce(new Promise<SitePermissionsView>((resolve) => (finish = resolve)));
  const screen = await render(SiteSettings);
  const retry = screen.getByRole("button", { name: "Try again" });
  const next = document.createElement("button");
  document.body.append(next);
  try {
    await expect.element(retry).toBeVisible();
    await expect
      .element(page.getByText("Sites you allow or block will appear here."))
      .not.toBeInTheDocument();
    (retry.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(retry).toBeDisabled();
    next.focus();
    finish(saved);
    await expect
      .element(page.getByRole("button", { name: "Camera · https://meet.example" }))
      .toHaveTextContent("Allow");
    expect(document.activeElement).toBe(next);
    expect(native.set).not.toHaveBeenCalled();
  } finally {
    finish(saved);
    next.remove();
  }
});

test("a failed change says so", async () => {
  native.list.mockResolvedValue(saved);
  native.set.mockResolvedValueOnce(false);
  render(SiteSettings);
  await page.getByRole("button", { name: "Remove https://mail.example" }).click();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Couldn't change this site's permission.");
});

test("a profile switch during a read discards the old reply and reads the new profile", async () => {
  let finish!: (reply: SitePermissionsView) => void;
  const first = new Promise<SitePermissionsView>((resolve) => (finish = resolve));
  native.list.mockReturnValueOnce(first).mockResolvedValueOnce({ ...saved, entries: [] });
  try {
    await render(SiteSettings);
    await expect.poll(() => native.list.mock.calls.length).toBe(1);
    native.switchProfile("work");
    await expect.element(page.getByText("https://meet.example")).not.toBeInTheDocument();
    expect(native.list).toHaveBeenCalledTimes(1);
  } finally {
    finish(saved);
  }

  await expect.element(page.getByText("Sites you allow or block will appear here.")).toBeVisible();
  await expect.element(page.getByText("https://meet.example")).not.toBeInTheDocument();
  expect(native.list).toHaveBeenCalledTimes(2);
});

test("switching profiles hides the old controls and ignores a late change failure", async () => {
  let finish!: (accepted: boolean) => void;
  const change = new Promise<boolean>((resolve) => (finish = resolve));
  native.list.mockResolvedValueOnce(saved).mockResolvedValueOnce({ ...saved, entries: [] });
  native.set.mockReturnValueOnce(change);
  const remove = page.getByRole("button", { name: "Remove https://mail.example" });
  try {
    await render(SiteSettings);
    await remove.click();
    native.switchProfile("work");
    await expect.element(remove).not.toBeInTheDocument();
  } finally {
    finish(false);
  }

  await expect.element(page.getByText("Sites you allow or block will appear here.")).toBeVisible();
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
  expect(native.set).toHaveBeenCalledTimes(1);
});

test("reopening settings waits for the previous instance's permissions read", async ({
  onTestFinished,
}) => {
  const warning = vi.spyOn(console, "warn");
  onTestFinished(() => warning.mockRestore());
  let finish!: (reply: SitePermissionsView) => void;
  const first = new Promise<SitePermissionsView>((resolve) => (finish = resolve));
  native.list.mockReturnValueOnce(first).mockResolvedValueOnce({ ...saved, entries: [] });
  try {
    const previous = await render(SiteSettings);
    await expect.poll(() => native.list.mock.calls.length).toBe(1);
    await previous.unmount();
    native.switchProfile("work");
    await render(SiteSettings);
    expect(native.list).toHaveBeenCalledTimes(1);
  } finally {
    finish(saved);
  }

  await expect.element(page.getByText("Sites you allow or block will appear here.")).toBeVisible();
  await expect.element(page.getByText("https://meet.example")).not.toBeInTheDocument();
  expect(native.list).toHaveBeenCalledTimes(2);
  expect(warning.mock.calls.flat().join(" ")).not.toContain("derived_inert");
});

test("an empty, a private and an unreadable profile each say why there is no list", async () => {
  native.list.mockResolvedValueOnce({ ...saved, entries: [] });
  const empty = await render(SiteSettings);
  await expect.element(page.getByText("Sites you allow or block will appear here.")).toBeVisible();
  empty.unmount();

  native.list.mockResolvedValueOnce({ ...saved, private: true, entries: [] });
  const secret = await render(SiteSettings);
  await expect
    .element(page.getByText("Private windows don't keep site permissions."))
    .toBeVisible();
  secret.unmount();

  native.list.mockResolvedValueOnce({ ...saved, complete: false });
  const partial = await render(SiteSettings);
  await expect.element(page.getByText(/couldn't be read right now/)).toBeVisible();
  partial.unmount();

  native.list.mockResolvedValueOnce(null);
  render(SiteSettings);
  await expect.element(page.getByText("Site settings are unavailable right now.")).toBeVisible();
});
