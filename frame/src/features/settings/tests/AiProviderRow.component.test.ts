import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { ModelsSession } from "$domain/ai";
import { PROFILE, models } from "$shared/testing/work-models";
import AiProviderRow from "../components/AiProviderRow.svelte";

const loadMenu = vi.hoisted(() => vi.fn());
vi.mock("$shared/ui/Menu", async (original) => {
  loadMenu();
  return original<typeof import("$shared/ui/Menu")>();
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workLocalServers: async () => [] });
});

test("a provider only loads its actions once it is configured", async () => {
  const session = new ModelsSession(PROFILE);
  session.models = models({});
  const screen = await render(AiProviderRow, { session, provider: "compatible" });
  await expect.element(screen.getByRole("button", { name: "Set up" })).toBeVisible();
  expect(loadMenu).not.toHaveBeenCalled();

  const base = "http://localhost:11434/v1";
  session.models = models({ base });
  const actions = screen.getByRole("button", { name: "Custom server key options" });
  await expect.element(actions).toBeEnabled();
  await actions.click();
  expect(loadMenu).toHaveBeenCalledTimes(1);
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await expect.element(screen.getByLabelText("Server address")).toHaveValue(base);
  await expect.element(screen.getByLabelText("Server address")).toHaveFocus();
  await screen.unmount();
  session.dispose();
});
