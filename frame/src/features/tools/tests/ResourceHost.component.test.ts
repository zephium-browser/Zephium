import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";
import primitives from "../../../styles/tokens/primitive.css?raw";
import tokens from "../../../styles/tokens.css?raw";
import browserCSS from "../../../styles/browser.css?raw";
import ResourceHost from "./ResourceHost.svelte";
const native = vi.hoisted(() => ({ call: vi.fn(), open: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: native.call,
    browserOpenUrl: native.open,
    areaCall: async () => ({ kind: "areas", items: [] }) as never,
  });
});
const style = document.createElement("style");
style.textContent = primitives + tokens.replace("@theme static", ":root") + browserCSS;
afterEach(() => style.remove());

const LONG = "A long title that must remain inside its own resource surface";

/** Nothing the tool draws may reach past the tool, at either host width. */
function fitted(container: HTMLElement, root: string, parts: string) {
  const panel = container.querySelector<HTMLElement>(root);
  if (!panel) return false;
  const bounds = panel.parentElement!.getBoundingClientRect();
  const box = panel.getBoundingClientRect();
  const contentFits = [...panel.querySelectorAll<HTMLElement>(parts)].every((element) => {
    if (!element.getClientRects().length) return true;
    const child = element.getBoundingClientRect();
    return (
      child.left >= box.left - 1 &&
      child.right <= box.right + 1 &&
      element.scrollWidth <= element.clientWidth + 1
    );
  });
  return (
    contentFits &&
    box.width > 300 &&
    box.left >= bounds.left &&
    box.right <= bounds.right + 1 &&
    panel.scrollWidth <= panel.clientWidth + 1
  );
}

const today = () => {
  const at = new Date();
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
};

test("tasks fit the sidebar ToolSlot while capturing and completing in place", async () => {
  await page.viewport(1000, 800);
  document.head.append(style);
  const profile = "00000000000000000000000004";
  const server = resourceTestServer(profile);
  server.records.set("a", taskRecord("a", LONG, { area: null, due_date: today() }));
  native.call.mockImplementation(server.call);
  const screen = await render(ResourceHost, { profile, tool: "tasks" });
  await expect.element(screen.getByRole("region", { name: "Tasks", exact: true })).toBeVisible();
  const fits = () => fitted(screen.container, ".shared-tool", ".task-list, .composer, .task-row");
  // A title far wider than the panel still leaves the row inside the tool.
  await expect.element(screen.getByText(LONG, { exact: true })).toBeVisible();
  await expect.poll(fits).toBe(true);
  await page.screenshot({ path: "../../../../../target/tasks-qa/tool-sidebar.png" });

  await screen.getByRole("button", { name: "New task", exact: true }).click();
  const field = screen.getByRole("textbox", { name: "New task", exact: true });
  await field.fill("Book the flight");
  await userEvent.keyboard("{Enter}");
  // Captured on Today, the line carries the day for Rust's grammar to file it by.
  await expect
    .poll(() => [...server.records.values()].map((record) => record.draft.title))
    .toContain(`Book the flight ${today()}`);
  await expect.poll(fits).toBe(true);

  await screen.getByRole("checkbox", { name: new RegExp(LONG, "u") }).click();
  await expect
    .poll(() => {
      const content = server.records.get("a")?.draft.content;
      return content?.kind === "task" ? content.status : null;
    })
    .toBe("done");
  // Completing never navigated: the composer is still the one in view.
  await expect.element(field).toBeVisible();
});

test("the tasks panel opens search when asked and puts it away again", async () => {
  await page.viewport(1000, 800);
  document.head.append(style);
  const profile = "00000000000000000000000005";
  const server = resourceTestServer(profile);
  native.call.mockImplementation(server.call);
  const screen = await render(ResourceHost, {
    profile,
    tool: "tasks",
  });
  await expect.element(screen.getByRole("region", { name: "Tasks", exact: true })).toBeVisible();

  // The place is the title and opens the places, Done and Trash among them;
  // the header holds New task and Close, and the search is a real field.
  await expect.element(screen.getByRole("button", { name: "Places" })).toBeVisible();
  const header = screen.container.querySelector(".ui-panel-header")!;
  expect(
    [...header.querySelectorAll(".ui-panel-actions button")].map((button) => button.ariaLabel),
  ).toEqual(["New task", "Close tool"]);
  await screen.getByRole("button", { name: "Places" }).click();
  await expect.element(screen.getByRole("menuitemcheckbox", { name: "Trash" })).toBeVisible();
  await expect.element(screen.getByRole("menuitemcheckbox", { name: "Done" })).toBeVisible();
  await expect.element(screen.getByRole("menuitem", { name: /Full mode/u })).toBeVisible();
  await userEvent.keyboard("{Escape}");

  // Escape on a field with words in it clears them and keeps the field.
  const field = screen.getByRole("searchbox", { name: "Search tasks", exact: true });
  await expect.element(field).toBeVisible();
  await field.fill("vendor");
  await userEvent.keyboard("{Escape}");
  await expect.element(field).toHaveValue("");
  await expect.element(field).toBeVisible();
});

test("the place menu changes what the panel is showing", async () => {
  await page.viewport(1000, 800);
  document.head.append(style);
  const profile = "00000000000000000000000006";
  const server = resourceTestServer(profile);
  native.call.mockImplementation(server.call);
  const screen = await render(ResourceHost, {
    profile,
    tool: "tasks",
  });

  const scope = screen.getByRole("button", { name: "Places" });
  await expect.element(scope).toHaveTextContent("Today");
  await scope.click();
  await screen.getByRole("menuitemcheckbox", { name: "Upcoming", exact: true }).click();
  await expect
    .element(screen.getByRole("button", { name: "Places" }))
    .toHaveTextContent("Upcoming");
});
