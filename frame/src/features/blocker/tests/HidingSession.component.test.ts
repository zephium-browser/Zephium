import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import HidingSession from "../components/HidingSession.svelte";

const picker = vi.hoisted(() => {
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  return { wait, release, loading: vi.fn(), finish: vi.fn(), show: vi.fn() };
});
vi.mock("$domain/blocker", () => ({
  blocker: {},
  blockerSites: {},
  hiding: { isActive: () => true, episode: () => 1, finish: picker.finish },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { activeId: () => "tab", activeTab: () => ({ url: "https://example.com/" }) },
}));
vi.mock("$session/notice.svelte", () => ({ show: picker.show }));
vi.mock("../components/HidingBar.svelte", async (original) => {
  picker.loading();
  await picker.wait;
  return original<typeof import("../components/HidingBar.svelte")>();
});

test("replacing the browser column with Settings ends hiding before the bar loads", async () => {
  const screen = await render(HidingSession);
  try {
    await expect.poll(() => picker.loading.mock.calls.length).toBe(1);
    expect(picker.finish).not.toHaveBeenCalled();
    await screen.unmount();
    expect(picker.finish).toHaveBeenCalledOnce();
  } finally {
    picker.release();
  }
  await import("../components/HidingBar.svelte");
  expect(picker.show).not.toHaveBeenCalled();
  expect(picker.finish).toHaveBeenCalledOnce();
});
