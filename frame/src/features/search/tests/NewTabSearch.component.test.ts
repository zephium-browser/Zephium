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
      open: (on: boolean) => void;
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

async function agentField(refusal: string | null, start: "search" | "agent" = "agent") {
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
    placeholder: "Ask in “Research”…",
    chips: createRawSnippet(() => ({
      render: () => "<span data-context-chip>Saved report</span>",
    })),
    attach: createRawSnippet(() => ({ render: () => '<button type="button">Open tabs</button>' })),

    change,
    submit,
    dictate: () => {},
  };
  const mode = { agent: start === "agent" };
  const open = vi.fn();
  // The desk owns the switch: a new side reaches the field as a new prop.
  const ask = () => ({ agent: mode.agent, offered: true, set, open });
  const set = vi.fn((next: "search" | "agent") => {
    mode.agent = next === "agent";
    void screen.rerender({ desk: { ask: ask(), composer } });
  });
  const screen = await mount({ tabId: "tab-1", desk: { ask: ask(), composer } });
  return { screen, submit, change, set, open, mode };
}

const agentInput = () => page.getByRole("combobox", { name: "Ask the agent" });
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

test("the dock opens into its strip while the field is in use and Escape blurs an empty field", async () => {
  const { screen, open } = await agentField(null, "search");
  const field = page.getByRole("combobox");
  const strip = () => screen.container.querySelector<HTMLElement>(".strip")!;
  await field.click();
  await expect.poll(() => strip().dataset.open).toBe("true");
  expect(open).toHaveBeenLastCalledWith(true);
  await expect.element(screen.getByRole("button", { name: "Dictate" })).toBeVisible();
  expect(screen.container.querySelector(".strip .engine-chip")).not.toBeNull();

  await userEvent.keyboard("{Escape}");
  await expect.poll(() => strip().dataset.open).toBe("false");
  expect(open).toHaveBeenLastCalledWith(false);
  expect(strip().inert).toBe(true);
  await expect.element(field).not.toHaveFocus();

  await field.click();
  await expect.poll(() => strip().dataset.open).toBe("true");
  document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  document.body.focus();
  await expect.poll(() => strip().dataset.open).toBe("false");
});

test("Attach keeps the same plus, changes Search to Agent, and restores focus on Escape", async () => {
  const { screen, set } = await agentField(null, "search");
  const attach = screen.getByRole("button", { name: "Attach" });
  const plus = attach.element();
  await attach.click();
  expect(set).toHaveBeenLastCalledWith("agent");
  expect(attach.element()).toBe(plus);
  await expect.element(screen.getByRole("dialog", { name: "Attach" })).toBeVisible();
  await expect.element(agentInput()).toHaveAttribute("placeholder", "Ask in “Research”…");
  const chip = screen.container.querySelector("[data-context-chip]")!;
  expect(chip.getBoundingClientRect().bottom).toBeLessThan(
    agentInput().element().getBoundingClientRect().top,
  );
  await userEvent.keyboard("{Escape}");
  await expect.element(attach).toHaveAttribute("aria-expanded", "false");
  await expect.element(attach).toHaveFocus();
});

test("without a desk the field keeps one line and its engine at the start", async () => {
  await preferences.init();
  const screen = await mount({ tabId: "tab" });
  const field = page.getByRole("combobox");
  await field.click();
  await userEvent.keyboard("cats{Shift>}{Enter}{/Shift}");
  expect((field.element() as HTMLTextAreaElement).value).toBe("cats");
  expect(screen.container.querySelector(".strip")).toBeNull();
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
