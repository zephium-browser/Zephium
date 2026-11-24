import { preferences } from "$domain/preferences";
import { deskAgents } from "$domain/desk-agents";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { SearchResult } from "$shared/ipc/bindings";
import type {
  DeskAgentIntentV1_Deserialize,
  DeskAgentResponseV1_Serialize,
} from "$shared/ipc/bindings";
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
  cancel: vi.fn(async () => true),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    searchShortcutDefaults: async () => [
      {
        id: "duckduckgo",
        name: "DuckDuckGo",
        keywords: ["ddg"],
        domain: "duckduckgo.com",
        enabled: true,
        search_url: "https://duckduckgo.com/?q={query}",
        home_url: "https://duckduckgo.com/",
        suggestions: null,
      },
      {
        id: "youtube",
        name: "YouTube",
        keywords: ["yt"],
        domain: "youtube.com",
        enabled: true,
        search_url: "https://youtube.com/?q={query}",
        home_url: "https://youtube.com/",
        suggestions: null,
      },
    ],
    settingGet: async () => null,
    newtabSearchContext: async () => native.context,
    newtabSearch: native.search,
    newtabRun: native.run,
    newtabCancel: native.cancel,
  });
});
afterEach(async () => {
  await deskAgents.connect(null);
  deskAgents.follow(null, null);
  preferences.dispose();
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
});

/** The field hangs in a notch whose height it fills, as on the page. */
async function mount(props: {
  tabId: string;
  opens?: "down" | "up";
  agent?: { agents: NonNullable<typeof deskAgents.current>; back: () => void };
}) {
  const screen = await render(NewTabSearch, {
    ...props,
    loadMenu: () => import("$shared/ui/Menu"),
  });
  screen.container.style.blockSize = "50px";
  return screen;
}

const search = (title: string): SearchResult => ({
  kind: "search",
  title,
  detail: "DuckDuckGo",
  icon: null,
  action: { type: "OpenUrl", url: `https://duckduckgo.com/?q=${title}` },
});
const tab = (title: string, id = title): SearchResult => ({
  kind: "tab",
  title,
  detail: "rust-lang.org",
  icon: null,
  action: { type: "ActivateTab", id },
});

async function reply(query: string, results: SearchResult[], completion: string | null = null) {
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(query), {
    timeout: 3000,
  });
  const context = native.search.mock.calls.at(-1)![1];
  emitNativeEvent("searchChanged", { context, query, results, completion, pending: false });
  return context;
}

/** Answers the next request the surface makes, rather than re-answering one it
 *  has already had. Re-answering a stale request is rejected by design, so a
 *  test that does it proves nothing about what happens when an answer lands. */
/** Snapshot of the requests already made, taken before the interaction under
 *  test. The request can be issued while a later assertion is still polling,
 *  so the baseline cannot be captured after the fact. */
function issued() {
  return new Set(native.search.mock.calls.map((call) => call[1].request_id));
}

/** Answers the first request made after `seen`, rather than re-answering one
 *  the surface has already had. Re-answering a stale request is rejected by
 *  design, so a test that does it proves nothing about a landing answer. */
async function replyToNew(
  seen: Set<string>,
  query: string,
  results: SearchResult[],
  completion: string | null = null,
) {
  await vi.waitFor(
    () => expect(native.search.mock.calls.some((call) => !seen.has(call[1].request_id))).toBe(true),
    { timeout: 3000 },
  );
  return reply(query, results, completion);
}

test("the field is set into the notch and its results drop below it, best match first", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await expect.element(input).toHaveFocus();
  // The notch is the field's box, so the field draws none of its own, and it
  // speaks at the launcher's size rather than a form's.
  const field = screen.container.querySelector<HTMLElement>(".bar .ui-search")!;
  expect(getComputedStyle(field).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(getComputedStyle(field.querySelector("input")!).fontSize).toBe("15px");
  await userEvent.hover(field);
  expect(getComputedStyle(field).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(screen.container.querySelector(".sheet")).toBeNull();

  await input.fill("rust");
  await reply("rust", [
    search("rust"),
    { ...tab("Rust docs"), kind: "tab" },
    { ...search("Rust Book"), kind: "history", detail: "https://doc.rust-lang.org/book/" },
  ]);
  await expect.element(screen.getByRole("option", { name: /Rust docs/u })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Tabs", exact: true }).elements()).toHaveLength(0);

  const sheet = screen.container.querySelector<HTMLElement>(".sheet")!;
  expect(getComputedStyle(sheet).position).toBe("absolute");
  expect(sheet.getBoundingClientRect().top).toBeGreaterThanOrEqual(
    field.getBoundingClientRect().bottom,
  );
  // Read from the field downward: the typed search is the row against it.
  const options = [...screen.container.querySelectorAll('[role="option"]')];
  expect(options[0]!.textContent!.trim()).toMatch(/^rust/u);
  expect(options[0]!.getAttribute("aria-posinset")).toBe("1");

  await page.viewport(800, 600);
  screen.container.style.cssText =
    "width:620px;block-size:50px;padding:20px 20px 360px;background:var(--color-canvas)";
  document.documentElement.dataset.theme = "dark";
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/search-newtab-dark.png" });
  document.documentElement.dataset.theme = "light";
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/search-newtab-light.png" });
});

test("a field at the window's foot opens its results upward, in the room above it", async () => {
  await page.viewport(800, 600);
  const screen = await mount({ tabId: "tab", opens: "up" });
  screen.container.style.cssText = "width:620px;block-size:50px;margin-block-start:520px";
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [search("rust"), tab("Rust docs")]);
  await expect.element(screen.getByRole("option", { name: /Rust docs/u })).toBeInTheDocument();
  const field = screen.container.querySelector<HTMLElement>(".bar")!.getBoundingClientRect();
  const sheet = screen.container.querySelector<HTMLElement>(".sheet")!.getBoundingClientRect();
  expect(sheet.bottom).toBeLessThanOrEqual(field.top);
  expect(sheet.top).toBeGreaterThanOrEqual(0);
});

test("the list sizes itself to its content and does not scroll when it fits", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [search("rust"), tab("Rust docs")]);
  const scroll = screen.container.querySelector<HTMLElement>(".scroll")!;
  await vi.waitFor(() => expect(scroll.clientHeight).toBeGreaterThan(0));
  // A height measured from the content box would omit the padding and leave a
  // scrollbar on a list that comfortably fits.
  expect(scroll.scrollHeight).toBeLessThanOrEqual(scroll.clientHeight);
});

test("Enter runs what was typed even when a local match exists", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  // Native already orders the typed action first; the surface must not
  // re-point Enter at a local row just because one matched well.
  const context = await reply("rust", [search("rust"), tab("Rust docs")]);
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("rust").action, context),
  );
});

test("Enter pressed before the answer runs what was typed once it lands", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("rus");
  await reply("rus", [search("rus")]);
  // The list still shows the answer for "rus" when Enter is pressed.
  const seen = issued();
  await userEvent.type(input, "t");
  await userEvent.keyboard("{Enter}");
  expect(native.run).not.toHaveBeenCalled();
  const context = await replyToNew(seen, "rust", [search("rust")]);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("rust").action, context),
  );
});

test.each([
  { scenario: "one row", suggestions: [] },
  { scenario: "a surviving suggestion", suggestions: [tab("Rust docs")] },
])("ArrowUp then Enter while a new answer is pending: $scenario", async ({ suggestions }) => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("rus");
  await reply("rus", [search("rus"), ...suggestions]);
  await expect.element(screen.getByRole("option")).toHaveLength(1 + suggestions.length);
  const seen = issued();
  await userEvent.type(input, "t");
  await userEvent.keyboard("{ArrowUp}{Enter}");
  expect(native.run).not.toHaveBeenCalled();
  const typed = search("rust");
  const context = await replyToNew(seen, "rust", [typed, ...suggestions]);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith((suggestions[0] ?? typed).action, context),
  );
});

test("an Enter that commits a composition does not run the row", async () => {
  const screen = await mount({ tabId: "tab" });
  const field = screen.getByRole("combobox");
  const input = field.element() as HTMLInputElement;
  await field.fill("にほんご");
  await reply("にほんご", [search("にほんご")]);
  const seen = issued();
  // WebKit ends the composition before the keydown that committed it, which
  // then reports isComposing false and the IME's keyCode 229.
  input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: input.value }));
  const commit = new KeyboardEvent("keydown", {
    key: "Enter",
    keyCode: 229,
    bubbles: true,
    cancelable: true,
  });
  input.dispatchEvent(commit);
  expect(commit.defaultPrevented).toBe(false);
  const context = await replyToNew(seen, "にほんご", [search("にほんご")]);
  await new Promise((done) => setTimeout(done, 50));
  expect(native.run).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("にほんご").action, context),
  );
});

test("upward selection wraps through the suggestions and the typed action", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  const context = await reply("rust", [search("rust"), tab("Rust docs"), tab("Rust book", "two")]);

  await userEvent.keyboard("{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /Rust book/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /Rust docs/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /^rust/u }))
    .toHaveAttribute("aria-selected", "true");

  await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}");
  await expect
    .element(screen.getByRole("option", { name: /Rust book/u }))
    .toHaveAttribute("aria-selected", "true");

  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(tab("Rust book", "two").action, context),
  );
});

test("a late-arriving result keeps the row the user aimed at", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  const context = await reply("rust", [search("rust"), tab("Rust docs")]);
  await userEvent.keyboard("{ArrowDown}");
  emitNativeEvent("searchChanged", {
    context,
    query: "rust",
    completion: null,
    pending: false,
    results: [search("rust"), search("rust book"), tab("Rust docs")],
  });
  await expect
    .element(screen.getByRole("option", { name: /Rust docs/u }))
    .toHaveAttribute("aria-selected", "true");
});

test("a click placed before the answer arrives runs when it does", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await reply("rust", [search("rust"), tab("Rust docs")]);

  // Replacement in flight: the visible rows no longer answer the question, so
  // they cannot execute yet. Doing nothing at all is what made clicks feel
  // broken, so the intent is held instead.
  await input.fill("rust d");
  await screen.getByRole("option", { name: /Rust docs/u }).click();
  expect(native.run).not.toHaveBeenCalled();

  const context = await reply("rust d", [search("rust d"), tab("Rust docs")]);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(tab("Rust docs").action, context),
  );
});

test("Escape puts the list away, then clears the field", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await reply("rust", [search("rust")]);
  expect(screen.container.querySelector(".sheet")).not.toBeNull();

  await userEvent.keyboard("{Escape}");
  // It fades on its way out, and is gone once it has.
  await expect.poll(() => screen.container.querySelector(".sheet")).toBeNull();
  await expect.element(input).toHaveValue("rust");

  await userEvent.keyboard("{Escape}");
  await expect.element(input).toHaveValue("");
});

test("the empty state waits for every provider before claiming nothing matched", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("zzz");
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe("zzz"));
  const context = native.search.mock.calls.at(-1)![1];
  emitNativeEvent("searchChanged", {
    context,
    query: "zzz",
    completion: null,
    results: [],
    pending: true,
  });
  await expect.element(screen.getByText("No matching results")).not.toBeInTheDocument();
  emitNativeEvent("searchChanged", {
    context,
    query: "zzz",
    completion: null,
    results: [],
    pending: false,
  });
  await expect.element(screen.getByText("No matching results")).toBeInTheDocument();
});

test("Enter opens the completed host rather than searching the fragment typed", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("not");
  const context = await reply(
    "not",
    [search("not"), { ...tab("Notion"), detail: "notion.so" }],
    "notion.so",
  );
  await vi.waitFor(() => expect((input.element() as HTMLInputElement).value).toBe("notion.so"));
  // The field reads "notion.so", so that is what the user is looking at and
  // what Enter must open. Searching "not" here is the wrong answer.
  await expect
    .element(screen.getByRole("option", { name: /Notion/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { ...tab("Notion"), detail: "notion.so" }.action,
      context,
    ),
  );
});

test("backspace removes the completion instead of having it re-applied", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  const element = input.element() as HTMLInputElement;
  await input.fill("you");
  await reply("you", [search("you"), { ...tab("YouTube"), detail: "youtube.com" }], "youtube.com");
  await vi.waitFor(() => expect(element.value).toBe("youtube.com"));
  // The appended part must still be selected, or Backspace is deleting a
  // character rather than rejecting the offer.
  expect([element.selectionStart, element.selectionEnd]).toEqual([3, 11]);

  // Deleting the completion leaves the typed text the same length, so judging
  // deletion against the typed text saw no change and immediately re-applied
  // the completion. Backspace then did nothing, however many times it was hit.
  let seen = issued();
  await userEvent.keyboard("{Backspace}");
  await vi.waitFor(() => expect(element.value).toBe("you"));
  await replyToNew(
    seen,
    "you",
    [search("you"), { ...tab("YouTube"), detail: "youtube.com" }],
    "youtube.com",
  );
  await expect.element(input).toHaveValue("you");

  seen = issued();
  await userEvent.keyboard("{Backspace}");
  await vi.waitFor(() => expect(element.value).toBe("yo"));
  await replyToNew(
    seen,
    "yo",
    [search("yo"), { ...tab("YouTube"), detail: "youtube.com" }],
    "youtube.com",
  );
  await expect.element(input).toHaveValue("yo");
});

test("an offered host completes the field and the appended part stays selected", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  await input.fill("git");
  await reply("git", [search("git"), tab("GitHub")], "github.com");
  const element = input.element() as HTMLInputElement;
  await vi.waitFor(() => expect(element.value).toBe("github.com"));
  // The next keystroke must replace the offer, never append to it.
  expect(element.selectionStart).toBe(3);
  expect(element.selectionEnd).toBe(10);

  // Deleting is the user rejecting the offer; it must not be re-applied.
  await userEvent.keyboard("{Backspace}");
  await reply("git", [search("git"), tab("GitHub")], "github.com");
  await expect.element(input).toHaveValue("git");
});

test("shortcut activation and empty Backspace update the accessible field immediately", async () => {
  await preferences.init();
  const screen = await mount({ tabId: "tab" });
  const field = screen.getByRole("combobox");
  await userEvent.fill(field, "yt ");
  await expect.element(screen.getByRole("combobox", { name: "Search YouTube" })).toBeVisible();
  expect(screen.container.querySelector("[data-shortcut='youtube']")).not.toBeNull();
  await userEvent.keyboard("{Backspace}");
  await expect.element(field).toHaveValue("");
  expect(screen.container.querySelector("[data-shortcut]")).toBeNull();
});

test("the field's mark is the engine while it has the focus, and the site a query names", async () => {
  await preferences.init();
  const screen = await mount({ tabId: "tab" });
  const mark = () => screen.container.querySelector("[data-mark]")?.getAttribute("data-mark");
  const field = screen.getByRole("combobox");
  await vi.waitFor(() => expect(mark()).toBe("duckduckgo"));
  (field.element() as HTMLInputElement).blur();
  await vi.waitFor(() => expect(mark()).toBe("search"));
  await userEvent.fill(field, "yt ");
  await vi.waitFor(() => expect(mark()).toBe("youtube"));
  await userEvent.fill(field, "cats !yt");
  await vi.waitFor(() => expect(mark()).toBe("youtube"));
  await userEvent.fill(field, "cats");
  await vi.waitFor(() => expect(mark()).toBe("duckduckgo"));
});

test("the engine menu puts a shortcut's keyword in front of the query", async () => {
  await preferences.init();
  const screen = await mount({ tabId: "tab" });
  const field = screen.getByRole("combobox");
  await userEvent.fill(field, "cats");
  await screen.getByRole("button", { name: "Search engine and shortcuts" }).click();
  await expect.element(page.getByRole("menuitemcheckbox", { name: "DuckDuckGo" })).toBeVisible();
  // The shortcuts open beside the engines.
  await page.getByRole("menuitem", { name: "Shortcuts" }).click();
  await page.getByRole("menuitem", { name: /YouTube/u }).click();
  await expect.element(field).toHaveValue("!yt cats");
  await vi.waitFor(() => expect(document.activeElement).toBe(field.element()));
  expect(screen.container.querySelector("[data-mark]")?.getAttribute("data-mark")).toBe("youtube");
});

async function agentField(running = 0) {
  const desk = "desk-test";
  const call =
    vi.fn<(intent: DeskAgentIntentV1_Deserialize) => Promise<DeskAgentResponseV1_Serialize>>();
  deskAgents.follow("profile/space", desk);
  await deskAgents.connect({
    watch: () => () => {},
    call: async (intent) =>
      intent.kind === "read"
        ? {
            kind: "snapshot",
            snapshot: { desk, requests: [], elsewhere: [], running, omitted: 0, unreadable: 0 },
          }
        : call(intent),
  });
  const agents = deskAgents.current!;
  await agents.refresh();
  const back = vi.fn();
  const screen = await mount({ tabId: "tab-1", agent: { agents, back } });
  const input = screen.getByRole("combobox", { name: "Ask the agent" });
  return { input, screen, call, back, desk };
}

test("agent words stay out of web suggestions and remain in the field on refusal", async () => {
  const { input, screen, call, back, desk } = await agentField();
  call
    .mockResolvedValueOnce({ kind: "refused", refusal: "model" })
    .mockResolvedValueOnce({ kind: "admitted", request: "request-1" });
  const words = "Compare compact desks";
  await input.fill(words);
  await userEvent.keyboard("{Enter}");
  await expect
    .element(screen.getByText("Choose a model in Settings to ask the agent.", { exact: true }))
    .toBeVisible();
  await expect.element(input).toHaveValue(words);
  await expect.element(input).toHaveAttribute("aria-expanded", "false");
  expect(native.search).not.toHaveBeenCalled();
  expect(native.run).not.toHaveBeenCalled();
  expect(back).not.toHaveBeenCalled();

  await userEvent.keyboard("{Enter}");
  await expect.element(input).toHaveValue("");
  expect(back).not.toHaveBeenCalled();
  expect(call.mock.calls).toEqual([
    [{ kind: "ask", desk, text: words, command: expect.any(String), context: [], about: null }],
    [{ kind: "ask", desk, text: words, command: expect.any(String), context: [], about: null }],
  ]);
  await userEvent.keyboard("{Escape}");
  expect(back).toHaveBeenCalledOnce();
  await screen.rerender({ agent: null });
  await expect
    .element(screen.getByRole("combobox", { name: "Search the web or enter an address" }))
    .toHaveValue("");
});

test("the field names the running limit before Enter and sends no request at the limit", async () => {
  const { input, screen, call, back } = await agentField(4);
  const limit = screen.getByText("Four agents are working. Stop one or wait for one to finish.", {
    exact: true,
  });
  await expect.element(limit).toBeVisible();
  await input.fill("Plan a trip");
  await userEvent.keyboard("{Enter}");
  await expect.element(input).toHaveValue("Plan a trip");
  expect(call).not.toHaveBeenCalled();
  expect(back).not.toHaveBeenCalled();
  expect(native.search).not.toHaveBeenCalled();
});

test("committing composed text in agent mode does not send it to web suggestions", async () => {
  const { input, call, desk } = await agentField();
  call.mockResolvedValue({ kind: "admitted", request: "request-1" });
  const field = input.element() as HTMLInputElement;
  field.focus();
  const words = "旅の計画";
  field.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  field.value = words;
  field.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: words }));
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => call.mock.calls)
    .toEqual([
      [{ kind: "ask", desk, text: words, command: expect.any(String), context: [], about: null }],
    ]);
  expect(native.search).not.toHaveBeenCalled();
});
