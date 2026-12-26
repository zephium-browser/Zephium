import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import HidingSession from "../components/HidingSession.svelte";

const picker = vi.hoisted(() => {
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  return {
    wait,
    release,
    loaded: vi.fn(),
    finish: vi.fn(),
    show: vi.fn(),
    active: true,
    episode: 1,
  };
});
vi.mock("$domain/blocker", () => ({
  blocker: {},
  blockerSites: {},
  hiding: { isActive: () => picker.active, episode: () => picker.episode, finish: picker.finish },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { activeId: () => "tab", activeTab: () => ({ url: "https://example.com/" }) },
}));
vi.mock("$session/notice.svelte", () => ({ show: picker.show }));
vi.mock("../lib/site-commands", async (original) => {
  const commands = await original<typeof import("../lib/site-commands")>();
  return {
    ...commands,
    loadForHiding: () =>
      commands
        .loadForHiding(async () => {
          await picker.wait;
          throw new Error("Hiding bar unavailable");
        })
        .then(picker.loaded),
  };
});

test("a failed import after leaving the column does not end a new picker", async () => {
  picker.finish.mockImplementation(() => {
    picker.active = false;
  });
  const screen = await render(HidingSession);
  try {
    expect(picker.finish).not.toHaveBeenCalled();
    await screen.unmount();
    expect(picker.finish).toHaveBeenCalledOnce();
    picker.episode++;
    picker.active = true;
  } finally {
    picker.release();
  }
  await expect.poll(() => picker.loaded.mock.calls.length).toBe(1);
  expect(picker.show).not.toHaveBeenCalled();
  expect(picker.finish).toHaveBeenCalledOnce();
});
