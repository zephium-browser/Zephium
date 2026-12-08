import { createRawSnippet } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { preferences } from "$domain/preferences";
import type { DeskComposer } from "$domain/work-environment";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { SearchResult } from "$shared/ipc/bindings";
import { IS_MAC } from "$shared/platform";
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
  forget: vi.fn(async () => ({ kind: "removed", count: 1 })),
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
    historyCall: native.forget as never,
  });
});
afterEach(async () => {
  preferences.dispose();
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
});

/** The field hangs in a notch whose height it fills, as on the page. */
async function mount(props: {
  tabId: string;
  opens?: "down" | "up";
  desk?: {
    ask: {
      readonly agent: boolean;
      readonly offered: boolean;
      set: (mode: "search" | "agent") => void;
      leave?: () => boolean;
    };
    composer: DeskComposer;
  };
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
  const field = screen.container.querySelector<HTMLElement>(".bar")!;
  expect(getComputedStyle(field).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(getComputedStyle(field.querySelector("textarea")!).fontSize).toBe("15px");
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
])(
  "ArrowUp at the first row stays in the words while an answer is pending: $scenario",
  async ({ suggestions }) => {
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
      expect(native.run).toHaveBeenCalledExactlyOnceWith(typed.action, context),
    );
  },
);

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

test("the list does not wrap, and up from the first row is back in the words", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  const context = await reply("rust", [search("rust"), tab("Rust docs"), tab("Rust book", "two")]);

  await userEvent.keyboard("{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /^rust/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}");
  await expect
    .element(screen.getByRole("option", { name: /Rust book/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowUp}{ArrowUp}{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /^rust/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowDown}{ArrowDown}{Enter}");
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

const voiceTool = createRawSnippet(() => ({
  render: () => `<button type="button" aria-label="Voice">Voice</button>`,
}));
const plusTool = createRawSnippet(() => ({
  render: () =>
    '<button type="button" class="plus-tool" aria-label="Add to the request">+</button>',
}));

async function agentField(
  refusal: string | null,
  start: "search" | "agent" = "agent",
  { plus = false, needs = null as DeskComposer["needs"] } = {},
) {
  const draft = new SvelteMap([["text", ""]]);
  const submit = vi.fn(async () => {
    if (!refusal) draft.set("text", "");
    return refusal;
  });
  const change = vi.fn((value: string) => {
    draft.set("text", value);
  });
  const composer: DeskComposer = {
    get text() {
      return draft.get("text")!;
    },
    busy: false,
    disabled: false,
    placeholder: "Ask for anything",

    change,
    submit,
    dictate: () => {},
    needs,
    ...(plus ? { lead: plusTool } : {}),
  };
  const mode = { agent: start === "agent" };
  // The desk owns the switch: a new side reaches the field as a new prop.
  const ask = () => ({ agent: mode.agent, offered: true, set });
  const set = vi.fn((next: "search" | "agent") => {
    mode.agent = next === "agent";
    void screen.rerender({ desk: { ask: ask(), composer } });
  });
  const screen = await mount({ tabId: "tab-1", desk: { ask: ask(), composer } });
  return { screen, submit, change, set, mode };
}

const agentInput = () => page.getByRole("combobox", { name: "Ask Zephium" });
const send = IS_MAC ? "{Meta>}{Enter}{/Meta}" : "{Control>}{Enter}{/Control}";

test("the field submits Agent words to the desk composer and keeps refused text", async () => {
  const refusal = "Choose a model in Settings to ask the agent.";
  const { screen, submit, change } = await agentField(refusal);
  const input = agentInput();
  await input.fill("Compare these sites");
  await userEvent.keyboard("{Enter}");
  expect(change).toHaveBeenLastCalledWith("Compare these sites");
  expect(submit).toHaveBeenCalledTimes(1);
  expect(native.search).not.toHaveBeenCalled();
  expect(native.run).not.toHaveBeenCalled();
  await expect.element(screen.getByText(refusal)).toBeVisible();
  await expect.element(input).toHaveValue("Compare these sites");
});

test("with no model, Agent says so in place with Set up, and Enter starts nothing", async () => {
  const act = vi.fn();
  const needs = { text: "The agent needs a model before it can start.", action: "Set up", act };
  const { screen, submit, set } = await agentField(null, "search", { needs });
  await expect.element(screen.getByText(needs.text)).not.toBeInTheDocument();
  set("agent");
  await expect.element(screen.getByText(needs.text)).toBeVisible();
  await agentInput().fill("Compare the rtx 4090 and 5090");
  await userEvent.keyboard("{Enter}");
  expect(submit).not.toHaveBeenCalled();
  await expect.element(agentInput()).toHaveValue("Compare the rtx 4090 and 5090");
  await screen.getByRole("button", { name: "Set up", exact: true }).click();
  expect(act).toHaveBeenCalledTimes(1);
});

test("words that wrap onto a second line grow the field, though no line was broken", async () => {
  await agentField(null);
  const input = agentInput();
  await input.click();
  const field = input.element() as HTMLTextAreaElement;
  const one = field.getBoundingClientRect().height;
  const width = field.clientWidth;
  // Wide letters, few of them: too short to wrap if they were narrow, and they still wrap.
  await input.fill("W".repeat(Math.ceil(width / 10)));
  await expect.poll(() => field.getBoundingClientRect().height).toBeGreaterThan(one);
  expect(field.scrollHeight).toBeLessThanOrEqual(field.clientHeight + 1);
});

test("Shift+Enter breaks the line, and the field grows to six lines before it scrolls", async () => {
  const { submit } = await agentField(null);
  const input = agentInput();
  await input.click();
  const field = input.element() as HTMLTextAreaElement;
  const one = field.getBoundingClientRect().height;
  await userEvent.keyboard("first{Shift>}{Enter}{/Shift}second");
  expect(field.value).toBe("first\nsecond");
  expect(submit).not.toHaveBeenCalled();
  await expect.poll(() => field.getBoundingClientRect().height).toBe(one + 22);
  await userEvent.keyboard("{Shift>}{Enter}{Enter}{Enter}{Enter}{Enter}{Enter}{/Shift}last");
  await expect.poll(() => field.getBoundingClientRect().height).toBe(one + 5 * 22);
  expect(getComputedStyle(field).overflowY).toBe("auto");
  await userEvent.keyboard("{Enter}");
  expect(submit).toHaveBeenCalledTimes(1);
});

test("⌘Enter hands a search's words to the agent and sends them", async () => {
  const { change, submit, set, mode } = await agentField(null, "search");
  const field = page.getByRole("combobox");
  await field.fill("plan a weekend in Lisbon");
  await userEvent.keyboard(send);
  expect(set).toHaveBeenCalledWith("agent");
  expect(mode.agent).toBe(true);
  expect(change).toHaveBeenCalledWith("plan a weekend in Lisbon");
  expect(submit).toHaveBeenCalledTimes(1);
  expect(native.run).not.toHaveBeenCalled();
});

test("the field's end says what Enter would do: switch while empty, send once there are words", async () => {
  const { screen } = await agentField(null, "search");
  const trail = () => screen.container.querySelector<HTMLElement>(".trail")!;
  expect(trail().textContent).toContain("to switch");
  await page.getByRole("combobox").fill("tide tables");
  await expect
    .element(
      screen.getByRole("button", { name: "Search the web or enter an address", exact: true }),
    )
    .toBeVisible();
  expect(trail().querySelector(".switch-hint")).toBeNull();
  screen.unmount();

  // An empty ask ends with the voice, never the hint: Tab still switches back.
  const agent = await agentField(null, "agent");
  expect(agent.screen.container.querySelector(".trail .switch-hint")).toBeNull();
  await expect.element(agentInput()).toHaveAttribute("placeholder", "Ask Zephium…");
  await agentInput().fill("Compare the tide tables");
  await agent.screen.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => agent.submit.mock.calls.length).toBe(1);
});

test("the field is one slab: its engine or model inside it, and nothing opens below it", async () => {
  const { screen, set } = await agentField(null, "search", { plus: true });
  const field = page.getByRole("combobox");
  const side = () => screen.container.querySelector<HTMLElement>(".bar .side")!;
  expect(side()).not.toBeNull();
  expect(side().getAttribute("aria-label")).toBe("Engine and model");
  expect(screen.container.querySelector(".strip, [role='radio']")).toBeNull();
  await field.click();
  expect(screen.container.querySelector(".strip")).toBeNull();

  // The hint is a control: a click turns the field to Agent and keeps the words' focus.
  await screen.getByRole("button", { name: "Switch to Agent" }).click();
  expect(set).toHaveBeenLastCalledWith("agent");
  await expect.element(agentInput()).toHaveFocus();
  expect(side().querySelector(".engine-chip")).toBeNull();

  // The glass stays where Search had it: in Agent it is the way back, and the words keep focus.
  const glass = screen.getByRole("button", { name: "Switch to Search", exact: true });
  await expect.element(glass).toBeVisible();
  expect(glass.element().dataset.tipKeys).toBe('["Tab"]');
  await glass.click();
  expect(set).toHaveBeenLastCalledWith("search");
  await expect.element(page.getByRole("combobox")).toHaveFocus();
  expect(screen.getByRole("button", { name: "Switch to Search", exact: true }).query()).toBeNull();
  await screen.getByRole("button", { name: "Switch to Agent" }).click();

  await userEvent.keyboard("{Escape}");
  await expect.element(agentInput()).not.toHaveFocus();
});

test("a voice the composer offers ends an empty ask, and words replace it with Send", async () => {
  const draft = new SvelteMap<string, string>([["text", ""]]);
  const composer: DeskComposer = {
    get text() {
      return draft.get("text")!;
    },
    busy: false,
    disabled: false,
    placeholder: "Ask for anything",
    change: (value) => draft.set("text", value),
    submit: vi.fn(async () => null),
    dictate: () => {},
    voice: voiceTool,
  };
  const screen = await mount({
    tabId: "tab-1",
    desk: { ask: { agent: true, offered: true, set: vi.fn() }, composer },
  });
  await expect.element(screen.getByRole("button", { name: "Voice" })).toBeVisible();
  await agentInput().fill("Plan a weekend");
  await expect.element(screen.getByRole("button", { name: "Send", exact: true })).toBeVisible();
  expect(screen.getByRole("button", { name: "Voice" }).query()).toBeNull();
});

test("on a desk Search leads with its glass and Agent with the desk's +; without a desk the engine does", async () => {
  const search = await agentField(null, "search", { plus: true });
  expect(search.screen.container.querySelector(".lead .glass")).not.toBeNull();
  expect(search.screen.container.querySelector(".lead .plus-tool")).toBeNull();
  search.screen.unmount();

  const agent = await agentField(null, "agent", { plus: true });
  expect(agent.screen.container.querySelector(".lead .plus-tool")).not.toBeNull();
  expect(agent.screen.container.querySelector(".lead .glass")).toBeNull();
  agent.screen.unmount();

  const bare = await mount({ tabId: "tab-1" });
  expect(bare.container.querySelector(".lead .glass")).toBeNull();
  expect(bare.container.querySelector(".lead .engine")).not.toBeNull();
  expect(bare.container.querySelector(".side")).toBeNull();
});

test("without a desk the field keeps one line and its engine at the start", async () => {
  await preferences.init();
  const screen = await mount({ tabId: "tab" });
  const field = page.getByRole("combobox");
  await field.click();
  await userEvent.keyboard("cats{Shift>}{Enter}{/Shift}");
  expect((field.element() as HTMLTextAreaElement).value).toBe("cats");
  expect(screen.container.querySelector(".side")).toBeNull();
  await expect
    .element(screen.getByRole("button", { name: "Search engine and shortcuts" }))
    .toBeVisible();
});

test("a search completion leaves a newly focused message field alone", async () => {
  const { screen } = await agentField(null, "search");
  const field = screen.getByRole("combobox");
  await field.click();
  const searchEditor = field.element();
  await userEvent.keyboard("rust");
  await expect.element(field).toHaveValue("rust");
  expect(document.activeElement).toBe(searchEditor);
  await expect.poll(() => native.search.mock.calls.at(-1)?.[0]).toBe("rust");
  const editor = document.createElement("textarea");
  screen.container.append(editor);
  editor.focus();
  await userEvent.keyboard("Review these");
  await reply("rust", [tab("Rust")], "rust-lang.org");
  await userEvent.keyboard(" parser changes");
  expect(document.activeElement).toBe(editor);
  expect(editor.value).toBe("Review these parser changes");
  await expect.element(field).toHaveValue("rust");
  await field.click();
  await field.fill("");
  await userEvent.keyboard("rust documentation and examples");
  await expect.element(field).toHaveValue("rust documentation and examples");
  expect(document.activeElement).toBe(searchEditor);
  await screen.unmount();
});

test("mounting desk search during a typing burst preserves the active editor", async () => {
  const editor = document.createElement("textarea");
  document.body.append(editor);
  try {
    editor.focus();
    await userEvent.keyboard("Start typing");
    const ui = await mount({ tabId: "tab" });
    await userEvent.keyboard(" before search loads");
    expect(editor.value).toBe("Start typing before search loads");
    expect(document.activeElement).toBe(editor);
    await ui.unmount();
  } finally {
    editor.remove();
  }
});

const visit = (title: string, url: string): SearchResult => ({
  kind: "history",
  title,
  detail: url,
  icon: null,
  action: { type: "OpenUrl", url },
});

/** A desk whose agent cannot take a request: the field stays a search field on its slab. */
async function refusedDesk() {
  const set = vi.fn();
  const leave = vi.fn(() => false);
  const ask = { agent: false, offered: false, set, leave };
  const screen = await mount({ tabId: "tab-1", desk: { ask, composer: null as never } });
  return { screen, set, leave };
}

test("⌥Enter runs a plain results page, never a map", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("lisbon");
  const context = await reply("lisbon", [search("lisbon")]);
  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("lisbon").action, {
      ...context,
      plain: true,
    }),
  );
});

test("with agents off ⌘Enter says so under the field for a moment and the switch stays", async () => {
  const { screen, set } = await refusedDesk();
  const field = screen.getByRole("combobox");
  await field.fill("plan a weekend");
  await userEvent.keyboard(send);
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Agents are off. Turn them on in Settings.");
  expect(set).not.toHaveBeenCalled();
  expect(native.run).not.toHaveBeenCalled();
  await expect.element(field).toHaveValue("plan a weekend");
  // The field still grows with its lines on a desk without an agent.
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}more");
  expect((field.element() as HTMLTextAreaElement).value).toBe("plan a weekend\nmore");
});

test("ArrowDown with no list goes first to what the desk offers", async () => {
  const { screen, leave } = await refusedDesk();
  await screen.getByRole("combobox").click();
  await userEvent.keyboard("{ArrowDown}");
  expect(leave).toHaveBeenCalledTimes(1);
});

test("Agent's + attaches what goes with the request, and Backspace at the start takes the last chip", async () => {
  const chips = new SvelteMap<string, { id: string; kind: "page"; label: string }>();
  const attach = {
    offered: ["page"] as const,
    get chips() {
      return [...chips.values()];
    },
    attach: vi.fn(() => chips.set("tab-9", { id: "tab-9", kind: "page", label: "Lisbon flats" })),
    remove: vi.fn((id: string) => chips.delete(id)),
  };
  const draft = new SvelteMap([["text", ""]]);
  const composer = {
    get text() {
      return draft.get("text")!;
    },
    busy: false,
    disabled: false,
    placeholder: "Ask for anything",
    change: (value: string) => draft.set("text", value),
    submit: vi.fn(async () => null),
    dictate: () => {},
    attach,
  };
  const mode = { agent: true };
  const ask = () => ({ agent: mode.agent, offered: true, set });
  const set = vi.fn((next: "search" | "agent") => {
    mode.agent = next === "agent";
    void screen.rerender({ desk: { ask: ask(), composer } });
  });
  const screen = await mount({ tabId: "tab-1", desk: { ask: ask(), composer } });
  await screen.getByRole("button", { name: "Attach" }).click();
  await page.getByRole("menuitem", { name: "This page" }).click();
  expect(attach.attach).toHaveBeenCalledWith("page");
  await expect.element(screen.getByRole("listitem")).toHaveTextContent("Lisbon flats");
  // The Task row is named but not offered yet.
  await screen.getByRole("button", { name: "Attach" }).click();
  await expect
    .element(page.getByRole("menuitem", { name: /Task/u }))
    .toHaveAttribute("aria-disabled", "true");
  await userEvent.keyboard("{Escape}");
  await agentInput().click();
  await userEvent.keyboard("{Home}{Backspace}");
  expect(attach.remove).toHaveBeenCalledWith("tab-9");
  await expect.element(screen.getByRole("listitem")).not.toBeInTheDocument();
});

test("a search native could not answer still offers what was typed, and no error line", async () => {
  const screen = await mount({ tabId: "tab" });
  native.search.mockImplementation(async () => false);
  await screen.getByRole("combobox").fill("offline words");
  await expect
    .element(screen.getByRole("option", { name: /offline words/u }))
    .toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("option").elements()).toHaveLength(1);
  expect(screen.container.querySelector('[role="alert"]')).toBeNull();
  native.search.mockImplementation(async () => true);
});

test("words too long to search keep a disabled Search row and say why", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("é".repeat(1100));
  const row = screen.getByRole("option", { name: /^Search/u });
  await expect.element(row).toHaveAttribute("aria-disabled", "true");
  await expect.element(screen.getByText("Too long to search")).toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(native.run).not.toHaveBeenCalled();
});

test("the selected row alone says what Enter does, and rows keep a fixed height", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    tab("Rust docs"),
    visit("The book", "https://doc.rust-lang.org/book/?x=1"),
  ]);
  const rows = screen.getByRole("option").elements();
  expect(rows.map((row) => Math.round(row.getBoundingClientRect().height))).toEqual([40, 40, 40]);
  expect(rows[0]!.textContent).toContain("Search↩");
  expect(rows[1]!.textContent).not.toContain("↩");
  expect(rows[1]!.textContent).toContain("Open page · rust-lang.org");
  expect(rows[2]!.textContent).toContain("doc.rust-lang.org/book");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(() => rows[1]!.textContent).toContain("Switch↩");
});

test("⇧Delete forgets the visit the person aimed at", async () => {
  const screen = await mount({ tabId: "tab" });
  await screen.getByRole("combobox").fill("rust");
  const old = visit("Old rust page", "https://old.example/rust");
  await reply("rust", [search("rust"), old]);
  await userEvent.keyboard("{ArrowDown}{Shift>}{Delete}{/Shift}");
  await expect
    .element(screen.getByRole("option", { name: /Old rust page/u }))
    .not.toBeInTheDocument();
  await vi.waitFor(() =>
    expect(native.forget).toHaveBeenCalledWith("profile", {
      kind: "forget",
      urls: ["https://old.example/rust"],
    }),
  );
});

test("Tab in an empty field switches between Search and Agent, never with words in it", async () => {
  const { screen, set } = await agentField(null, "search");
  const field = screen.getByRole("combobox");
  await field.click();
  await userEvent.keyboard("{Tab}");
  expect(set).toHaveBeenLastCalledWith("agent");
  await vi.waitFor(() => expect(document.activeElement).toBe(agentInput().element()));
  await userEvent.keyboard("{Tab}");
  expect(set).toHaveBeenLastCalledWith("search");
  await screen.getByRole("combobox").fill("lisbon");
  await userEvent.keyboard("{Tab}");
  expect(set).toHaveBeenCalledTimes(2);
});

test("Tab keeps the completion standing in the field", async () => {
  const screen = await mount({ tabId: "tab" });
  const input = screen.getByRole("combobox");
  const element = input.element() as HTMLTextAreaElement;
  await input.fill("git");
  await reply("git", [search("git"), tab("GitHub")], "github.com");
  await vi.waitFor(() => expect(element.value).toBe("github.com"));
  await userEvent.keyboard("{Tab}");
  await expect.element(input).toHaveFocus();
  expect([element.selectionStart, element.selectionEnd]).toEqual([10, 10]);
});

test("typing on one line reads no layout in the key's handling", async () => {
  const { screen } = await refusedDesk();
  const field = screen.getByRole("combobox").element() as HTMLTextAreaElement;
  field.focus();
  await new Promise((done) => setTimeout(done, 50));
  const rect = vi.spyOn(Element.prototype, "getBoundingClientRect");
  const offset = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get");
  const scroll = vi.spyOn(Element.prototype, "scrollHeight", "get");
  for (const value of ["l", "li", "lis", "lisb"]) {
    field.value = value;
    field.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await Promise.resolve();
  }
  expect(rect).not.toHaveBeenCalled();
  expect(offset).not.toHaveBeenCalled();
  expect(scroll).not.toHaveBeenCalled();
  rect.mockRestore();
  offset.mockRestore();
  scroll.mockRestore();
});
