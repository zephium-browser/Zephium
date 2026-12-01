import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import "$styles/global.css";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { SearchResult } from "$shared/ipc/bindings";
import NewTabSearch from "../components/NewTabSearch.svelte";

const native = vi.hoisted(() => ({
  context: {
    window_id: "window",
    profile_id: "profile",
    space_id: "space",
    session_id: "newtab:tab:1",
    request_id: "",
  },
  search: vi.fn(
    async (_query: string, _context: import("$shared/ipc/bindings").SearchContext) => true,
  ),
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
  settled: { outcome: "applied", disposition: null } as unknown,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    searchShortcutDefaults: async () => [],
    settingGet: async () => null,
    newtabSearchContext: async () => native.context,
    newtabSearch: native.search,
    newtabRun: native.run,
    newtabCancel: async () => true,
  });
});
vi.mock("$domain/operations", async (actual) => ({
  ...(await actual<object>()),
  settle: async (pending: Promise<unknown>) => {
    await pending;
    return native.settled;
  },
}));
afterEach(() => {
  preferences.dispose();
  native.settled = { outcome: "applied", disposition: null };
  vi.clearAllMocks();
});

async function mount(props: Record<string, unknown> = {}) {
  const screen = await render(NewTabSearch, {
    tabId: "tab",
    loadMenu: () => import("$shared/ui/Menu"),
    ...props,
  });
  screen.container.style.blockSize = "50px";
  return screen;
}

const search = (title: string): SearchResult => ({
  kind: "search",
  title,
  detail: "Google",
  icon: null,
  action: { type: "OpenUrl", url: `https://search.example/?q=${title}` },
});
const tab = (title: string): SearchResult => ({
  kind: "tab",
  title,
  detail: "stripe.com",
  icon: null,
  action: { type: "ActivateTab", id: "tab-9" },
});

async function reply(query: string, results: SearchResult[]) {
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(query), {
    timeout: 3000,
  });
  const context = native.search.mock.calls.at(-1)![1];
  emitNativeEvent("searchChanged", { context, query, results, completion: null, pending: false });
  return context;
}
const options = () =>
  [...document.querySelectorAll<HTMLElement>('[role="option"]')].map((row) =>
    row.textContent?.replace(/\s+/gu, " ").trim(),
  );

test("Option-Enter asks for a plain search, which Home never maps", async () => {
  const screen = await mount();
  await screen.getByRole("combobox").fill("stripe");
  const context = await reply("stripe", [search("stripe")]);
  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("stripe").action, {
      ...context,
      plain: true,
    }),
  );
});

test("off a desk, Command-Enter is an ordinary search", async () => {
  const screen = await mount();
  await screen.getByRole("combobox").fill("stripe");
  const context = await reply("stripe", [search("stripe")]);
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("stripe").action, context),
  );
});

test("earlier desk searches come from native, after the typed search, and run there", async () => {
  const screen = await mount();
  await screen.getByRole("combobox").fill("stripe");
  const context = await reply("stripe", [
    search("stripe"),
    {
      kind: "desk_search",
      title: "stripe pricing",
      detail: "Search on Lisbon desk · yesterday",
      icon: null,
      action: { type: "FocusDeskSearch", desk: "d", id: "q-7" },
    },
  ]);
  await expect.poll(() => options().length).toBe(2);
  expect(options()[1]).toContain("Search on Lisbon desk · yesterday");
  await userEvent.keyboard("{ArrowDown}{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { type: "FocusDeskSearch", desk: "d", id: "q-7" },
      context,
    ),
  );
});

test("a search that became a map on Home clears the field and puts the list away", async () => {
  native.settled = { outcome: "applied", disposition: { reason: "home_map_started" } };
  const screen = await mount();
  const field = screen.getByRole("combobox");
  await field.fill("stripe");
  await reply("stripe", [search("stripe")]);
  await userEvent.keyboard("{Enter}");
  await expect.element(field).toHaveValue("");
  await expect.poll(() => options()).toEqual([]);
  expect(document.activeElement).toBe(field.element());
});

test("after a search went to the desk, the list stays shut until the person types again", async () => {
  native.settled = { outcome: "applied", disposition: { reason: "home_map_started" } };
  const screen = await mount();
  const field = screen.getByRole("combobox");
  await field.fill("stripe");
  await reply("stripe", [search("stripe")]);
  await userEvent.keyboard("{Enter}");
  await expect.element(field).toHaveValue("");
  // An answer for the emptied field lands while the field goes away and is clicked again.
  emitNativeEvent("searchChanged", {
    context: native.search.mock.calls.at(-1)![1],
    query: "",
    results: [tab("Stripe dashboard")],
    completion: null,
    pending: false,
  });
  (field.element() as HTMLTextAreaElement).blur();
  await field.click();
  await new Promise((done) => setTimeout(done, 100));
  expect(options()).toEqual([]);
  await expect.element(field).toHaveAttribute("aria-expanded", "false");

  await field.fill("lin");
  await reply("lin", [search("lin")]);
  await expect.poll(() => options().length).toBe(1);
});

test("ArrowDown with no list open goes on to the page below; with a list it moves in it", async () => {
  const onleave = vi.fn();
  const screen = await mount({ onleave });
  const field = screen.getByRole("combobox");
  (field.element() as HTMLInputElement).focus();
  await userEvent.keyboard("{ArrowDown}");
  expect(onleave).toHaveBeenCalledTimes(1);
  await field.fill("stripe");
  await reply("stripe", [search("stripe"), tab("Stripe dashboard")]);
  await expect.poll(() => options().length).toBe(2);
  await userEvent.keyboard("{ArrowDown}");
  expect(onleave).toHaveBeenCalledTimes(1);
});
