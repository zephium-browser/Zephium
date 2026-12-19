import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { environmentSession } from "$domain/work-environment";
import type { OperationAdmission, OperationDisposition } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import WorkWorkspace from "../WorkWorkspace.svelte";

const host = vi.hoisted(() => ({
  open: vi.fn(),
  activate: vi.fn(),
  status: vi.fn(),
  run: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    captionReplay: async () => {},
    downloadIndicatorRects: async () => false,
    airspaceCuts: async () => false,
    tabsBootstrap: async () => {},
    tabsOpen: host.open,
    tabsActivate: host.activate,
    operationStatus: host.status,
    operationAcknowledge: async () => true,
    runCommand: host.run,
  });
});
vi.mock("$features/work", () => ({
  loadWorkEnvironmentWorkspace: () => import("./WorkBrowseStage.svelte"),
}));

afterEach(() => {
  tabs.dispose();
  surface.dispose();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function pending<T>() {
  let finish!: (value: T) => void;
  const promise = new Promise<T>((resolve) => {
    finish = resolve;
  });
  return { promise, finish };
}

let version = 0;
const admitted: OperationAdmission = { accepted: true, operation_id: null };
const denied: OperationAdmission = { accepted: false, operation_id: null };

async function workspace() {
  await tabs.init();
  await surface.init();
  const profile = "regular";
  const space = "home";
  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++version),
    profile: { id: profile, name: "Me", kind: "default" },
    spaces: [spaceFixture(space, "Home")],
    active_space_id: space,
    tabs: [tab],
    active: tab.id,
    nodes: [],
    split_group: null,
  });
  const session = environmentSession(profile, space)!;
  vi.spyOn(session, "start").mockResolvedValue();
  session.snapshot = {
    version: 1,
    profile,
    space,
    id: "first",
    title: "First",
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  host.open.mockResolvedValue(admitted);
  host.activate.mockResolvedValue(admitted);
  host.run.mockResolvedValue(admitted);
  emitNativeEvent("uiCommand", "browser.work");
  const screen = await render(WorkWorkspace);
  const create = screen.getByRole("button", { name: "New tab" });
  const show = screen.getByRole("button", { name: "Open in Browse" });
  await expect.element(create).toBeEnabled();
  return { screen, session, create, show };
}

test("the first tab action owns both buttons until its disposition", async () => {
  const { screen, session, create, show } = await workspace();
  const save = pending<boolean>();
  const checkpoint = vi.spyOn(session, "flushView").mockReturnValueOnce(save.promise);
  const operation_id = "0000000000000041";
  const result = pending<{ state: "processed"; disposition: OperationDisposition }>();
  host.open.mockResolvedValueOnce({ accepted: true, operation_id });
  host.status.mockReturnValueOnce(result.promise);
  // Two clicks can arrive before Svelte has disabled the buttons.
  const button = create.element() as HTMLButtonElement;
  button.click();
  button.click();
  (show.element() as HTMLButtonElement).click();
  await tick();
  expect(checkpoint).toHaveBeenCalledOnce();
  await expect.element(create).toBeDisabled();
  await expect.element(show).toBeDisabled();
  expect(host.open).not.toHaveBeenCalled();
  session.snapshot = { ...session.snapshot!, revision: "2" };
  save.finish(true);
  await expect.poll(() => host.status.mock.calls.length).toBe(1);
  expect(host.open).toHaveBeenCalledOnce();
  expect(host.activate).not.toHaveBeenCalled();
  expect(host.run).not.toHaveBeenCalled();
  await expect.element(create).toBeDisabled();
  result.finish({
    state: "processed",
    disposition: { operation_id, outcome: "applied", reason: "mutation_applied" },
  });
  await expect.element(create).toBeEnabled();
  expect(host.run).toHaveBeenCalledExactlyOnceWith("browser.return");
  await screen.unmount();
});

test("a deferred native return does not dispatch a second return", async () => {
  const { screen, create } = await workspace();
  const operation_id = "0000000000000042";
  host.open.mockResolvedValueOnce({ accepted: true, operation_id });
  host.status.mockResolvedValueOnce({
    state: "processed",
    disposition: { operation_id, outcome: "deferred", reason: "native_work_pending" },
  });
  await create.click();
  await expect.element(create).toBeEnabled();
  expect(host.status).toHaveBeenCalledWith(operation_id);
  expect(host.run).not.toHaveBeenCalled();
  expect(screen.getByRole("status").query()).toBeNull();
  emitNativeEvent("uiCommand", "browser.return-failed");
  await expect.element(screen.getByRole("status")).toHaveTextContent("Your Work is still here.");
  await create.click();
  await expect.element(create).toBeEnabled();
  expect(host.run).toHaveBeenCalledExactlyOnceWith("browser.return");
  await screen.unmount();
});

test("a rejected checkpoint releases the controls without leaving Work", async () => {
  const { screen, session, show } = await workspace();
  vi.spyOn(session, "flushView").mockRejectedValueOnce(new Error("not saved"));
  await show.click();
  await expect.element(show).toBeEnabled();
  await expect.element(screen.getByRole("status")).toHaveTextContent("Your Work is still here.");
  expect(host.activate).not.toHaveBeenCalled();
  expect(host.run).not.toHaveBeenCalled();
  await screen.unmount();
});

test("a completed save cannot redirect a Work selected in the same turn", async () => {
  const { screen, session, create } = await workspace();
  const save = pending<boolean>();
  vi.spyOn(session, "flushView").mockReturnValueOnce(save.promise);
  await create.click();
  save.finish(true);
  session.snapshot = { ...session.snapshot!, id: "second" };
  await new Promise(requestAnimationFrame);
  expect(host.open).not.toHaveBeenCalled();
  await screen.unmount();
});

test("leaving Work during a checkpoint never opens a tab later", async () => {
  const { screen, session, create } = await workspace();
  const save = pending<boolean>();
  vi.spyOn(session, "flushView").mockReturnValueOnce(save.promise);
  await create.click();
  await screen.unmount();
  save.finish(true);
  await tick();
  expect(host.open).not.toHaveBeenCalled();
});

test.each([admitted, denied])(
  "a late activation cannot leave or warn in the next Work (%o)",
  async (reply) => {
    const { screen, session, show, create } = await workspace();
    const result = pending<OperationAdmission>();
    host.activate.mockReturnValueOnce(result.promise);
    await show.click();
    expect(host.activate).toHaveBeenCalledExactlyOnceWith("tab-1");
    session.snapshot = { ...session.snapshot!, id: "second" };
    await expect.element(create).toBeEnabled();
    result.finish(reply);
    await new Promise(requestAnimationFrame);
    expect(host.run).not.toHaveBeenCalled();
    expect(screen.getByRole("status").query()).toBeNull();
    await create.click();
    await expect.poll(() => host.run.mock.calls.length).toBe(1);
    await screen.unmount();
  },
);

test("a failed save or rejected tab releases the controls for another try", async () => {
  const { screen, session, create, show } = await workspace();
  vi.spyOn(session, "flushView").mockResolvedValueOnce(false);
  await create.click();
  await expect.element(create).toBeEnabled();
  expect(host.open).not.toHaveBeenCalled();
  host.activate.mockResolvedValueOnce(denied);
  await show.click();
  const notice = screen.getByRole("status");
  await expect.element(notice).toHaveTextContent("Your Work is still here.");
  expect(host.run).not.toHaveBeenCalled();
  await create.click();
  await expect.element(notice).not.toBeInTheDocument();
  expect(host.run).toHaveBeenCalledExactlyOnceWith("browser.return");
  await screen.unmount();
});
