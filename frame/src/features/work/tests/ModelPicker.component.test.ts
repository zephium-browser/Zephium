import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { WorkModelReasoning, WorkModelsReadyV1 } from "$shared/ipc/bindings";
import { preferences } from "$domain/preferences";
import ModelPicker from "../components/bar/ModelPicker.svelte";
import ModelBarStage from "./ModelBarStage.svelte";
import { PROFILE, entry, models } from "$shared/testing/work-models";
import { accountFixture } from "$shared/testing/account";

const native = vi.hoisted(() => ({
  read: vi.fn(),
  choose: vi.fn(),
  effort: vi.fn(),
  more: vi.fn(),
  account: vi.fn(),
  command: vi.fn(async () => ({ operation_id: "op", accepted: true })),
  settings: {} as Record<string, string>,
  ready: vi.fn(async (profile: string): Promise<WorkModelsReadyV1> => ({
    version: 1,
    profile,
    ready: true,
    missing_roles: [],
    fault: null,
  })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workModels: native.read,
    workChooseModel: native.choose,
    workSetModelEffort: native.effort,
    workMoreModels: native.more,
    workModelsReady: native.ready,
    accountGet: native.account,
    runCommand: native.command,
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});

const view = (lead: string, chosen: string | null = null, effort?: WorkModelReasoning) =>
  models({
    keys: { anthropic: "valid", open_ai: "set", open_router: "valid" },
    lead,
    chosen,
    effort,
  });

const ready = (value: boolean) => async (profile: string) => ({
  version: 1,
  profile,
  ready: value,
  missing_roles: value ? [] : (["lead"] as const).slice(),
  fault: null,
});

test("the trigger is the model's mark and words, and the menu changes the model", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  native.choose.mockResolvedValue(view("openai/gpt-6-sol", "openai/gpt-6-sol"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });

  const trigger = screen.getByRole("button", { name: "Model: Claude Opus 5.5, Medium effort" });
  await expect.element(trigger).toHaveTextContent(/Opus 5\.5\s*·\s*Medium/u);
  expect(trigger.element().querySelector("svg")).not.toBeNull();
  await trigger.click();

  await expect.element(page.getByRole("listbox")).toHaveFocus();
  const card = page.getByRole("region", { name: "Claude Opus 5.5" });
  await expect.element(card).toHaveTextContent(/Deepest reasoning/u);
  await expect
    .element(page.getByRole("option", { name: /Claude Opus 5\.5/u }))
    .toHaveAttribute("aria-selected", "true");
  await expect
    .element(page.getByRole("tab", { name: "Anthropic" }))
    .toHaveAttribute("aria-selected", "true");
  // Only the running model's provider is listed until another is chosen.
  expect(page.getByRole("option", { name: /GPT-6 Sol/u }).query()).toBeNull();

  await page.getByRole("tab", { name: "OpenAI" }).click();
  await page.getByRole("option", { name: /GPT-6 Sol/u }).click();
  expect(native.choose).toHaveBeenCalledWith(PROFILE, "lead", "openai/gpt-6-sol");
  await expect.element(screen.getByRole("button", { name: /Model: GPT-6 Sol/u })).toBeVisible();
});

async function startChoice() {
  await page.viewport(1200, 800);
  const from = "openai/gpt-6-luna";
  const to = "openai/gpt-6-sol";
  native.ready.mockImplementation(ready(true));
  native.read.mockImplementation(async (profile: string) => ({ ...view(from), profile }));
  native.choose.mockClear();
  let save!: () => void;
  native.choose.mockImplementationOnce(async () => {
    await new Promise<void>((done) => (save = done));
    return view(to, to);
  });
  const screen = await render(ModelPicker, { profile: PROFILE });
  const trigger = screen.getByRole("button", { name: /Model: GPT-6 Luna/u });
  await trigger.click();
  await page.getByRole("option", { name: /GPT-6 Sol/u }).click();
  await expect.poll(() => native.choose.mock.calls.length).toBe(1);
  return { screen, trigger, save };
}

test("a saved choice updates the trigger without closing a reopened model search", async () => {
  const { screen, trigger, save } = await startChoice();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
  await trigger.click();
  await expect.element(page.getByRole("listbox")).toHaveFocus();
  await userEvent.keyboard("sonnet");
  const field = page.getByRole("combobox", { name: "Search models" });
  await expect.element(field).toHaveValue("sonnet");
  save();
  await expect.element(screen.getByRole("button", { name: /Model: GPT-6 Sol/u })).toBeVisible();
  await expect.element(field).toHaveFocus();
  await expect.element(field).toHaveValue("sonnet");
});

test.each(["profile change", "unmount"])(
  "an effort queued behind a choice stops on %s",
  async (end) => {
    native.effort.mockClear();
    native.effort.mockImplementation(async (profile: string, effort: WorkModelReasoning) => ({
      ...view("openai/gpt-6-luna", null, effort),
      profile,
    }));
    const { screen, save } = await startChoice();
    await page.getByRole("button", { name: "Effort: Medium" }).click();
    const slider = page.getByRole("slider", { name: "Effort" });
    await expect.element(slider).toHaveFocus();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      slider.element().dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
      await vi.advanceTimersByTimeAsync(0);
      expect(slider.element().getAttribute("aria-valuetext")).toBe("Max");
      expect(native.effort).not.toHaveBeenCalled();
      if (end === "unmount") await screen.unmount();
      else await screen.rerender({ profile: "another" });
      save();
      await vi.advanceTimersByTimeAsync(250);
      expect(native.effort).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
      save();
    }
  },
);

test("a queued effort follows a saved choice once, at the last level requested", async () => {
  native.effort.mockClear();
  native.effort.mockImplementation(async (_profile: string, effort: WorkModelReasoning) =>
    view("openai/gpt-6-sol", "openai/gpt-6-sol", effort),
  );
  const { screen, save } = await startChoice();
  await page.getByRole("button", { name: "Effort: Medium" }).click();
  await expect.element(page.getByRole("slider", { name: "Effort" })).toHaveFocus();
  await userEvent.keyboard("{Home}{End}");
  expect(native.effort).not.toHaveBeenCalled();
  save();
  const chosen = screen.getByRole("button", { name: /Model: GPT-6 Sol, Max effort/u });
  await expect.element(chosen).toBeVisible();
  expect(native.effort.mock.calls).toEqual([[PROFILE, "max"]]);
  await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
});

test("an earlier effort failure leaves the next slider choice queued", async () => {
  await page.viewport(1200, 800);
  const model = "openai/gpt-6-luna";
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view(model));
  native.effort.mockClear();
  let refuse!: () => void;
  native.effort.mockImplementationOnce(async () => {
    await new Promise<void>((done) => (refuse = done));
    throw new Error("offline");
  });
  native.effort.mockResolvedValueOnce(view(model, null, "max"));
  const screen = await render(ModelPicker, { profile: PROFILE });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna/u }).click();
  await page.getByRole("button", { name: "Effort: Medium" }).click();
  await expect.element(page.getByRole("slider")).toHaveFocus();
  await userEvent.keyboard("{Home}");
  await expect.poll(() => native.effort.mock.calls.length).toBe(1);
  await userEvent.keyboard("{End}");
  expect(native.effort).toHaveBeenCalledTimes(1);
  refuse();
  await expect
    .poll(() => native.effort.mock.calls)
    .toEqual([
      [PROFILE, "low"],
      [PROFILE, "max"],
    ]);
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
  await expect.element(page.getByRole("slider")).toHaveAttribute("aria-valuetext", "Max");
});

test("the rail holds every provider, each with its own state", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();

  const names = page
    .getByRole("tab")
    .all()
    .map((tab) => tab.element().getAttribute("aria-label"));
  expect(names).toEqual([
    "Anthropic",
    "OpenAI",
    "OpenRouter",
    "Google, needs a key",
    "xAI, needs a key",
    "Mistral, needs a key",
    "DeepSeek, needs a key",
    "Groq, needs a key",
    "Cerebras, needs a key",
    "Custom server, connect a server",
  ]);
});

test("a provider without a key leads to adding one", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const onsettings = vi.fn();
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();

  await page.getByRole("tab", { name: "Google, needs a key" }).click();
  await expect.element(page.getByText("Add your Google key", { exact: false })).toBeVisible();
  expect(page.getByRole("option").query()).toBeNull();
  await page.getByRole("button", { name: "Add key" }).click();
  expect(onsettings).toHaveBeenCalledTimes(1);

  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  await page.getByRole("tab", { name: "Custom server, connect a server" }).click();
  await expect
    .element(page.getByText("Connect a server of your own", { exact: false }))
    .toBeVisible();
  document.querySelector<HTMLElement>(".model-menu [role=tabpanel]")!.focus();
  await userEvent.keyboard("{Enter}");
  expect(onsettings).toHaveBeenCalledTimes(2);
});

test("the header opens Settings, and no foot row asks for a key", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const onsettings = vi.fn();
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  expect(page.getByRole("button", { name: /Add a key/u }).query()).toBeNull();
  await page.getByRole("button", { name: "Models and keys" }).click();
  expect(onsettings).toHaveBeenCalledTimes(1);
});

test("a provider whose key is refused says so", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(
    models({ keys: { anthropic: "valid", google: "invalid" }, lead: "anthropic/claude-opus-5-5" }),
  );
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  await page.getByRole("tab", { name: "Google, key refused" }).click();
  await expect.element(page.getByText("Google refused the key", { exact: false })).toBeVisible();
});

test("deferred opening autofocus preserves a provider already reached from the rail", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  // Put focus on the rail just before the picker's opening callback decides
  // where to send it. Bits UI can deliver that callback once or more.
  let moved = false;
  const originalPreventDefault = Event.prototype.preventDefault;
  const prevent = vi.spyOn(Event.prototype, "preventDefault").mockImplementation(function (
    this: Event,
  ) {
    originalPreventDefault.call(this);
    if (moved || this.type !== "focusScope.onOpenAutoFocus") return;
    const tab = document.querySelector<HTMLButtonElement>(
      '.model-menu [role="tab"][data-provider="anthropic"]',
    );
    if (!tab) return;
    moved = true;
    tab.focus();
    tab.dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }),
    );
  });
  try {
    await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
    const selected = page.getByRole("tab", { name: "OpenAI" });
    await expect.element(selected).toHaveAttribute("aria-selected", "true");
    expect(moved).toBe(true);
    expect(document.activeElement).toBe(selected.element());
  } finally {
    prevent.mockRestore();
    await screen.unmount();
  }
});

test("the rail moves with the arrow keys, and arrowing the list moves the row Enter takes", async () => {
  await page.viewport(1200, 800);
  native.choose.mockClear();
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  native.choose.mockResolvedValue(
    view("anthropic/claude-sonnet-5-5", "anthropic/claude-sonnet-5-5"),
  );
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  const list = page.getByRole("listbox");
  await expect.element(list).toHaveFocus();

  const anthropic = page.getByRole("tab", { name: "Anthropic" });
  (anthropic.element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(page.getByRole("tab", { name: "OpenAI" })).toHaveFocus();
  await expect.element(page.getByRole("option", { name: /GPT-6 Sol/u })).toBeVisible();
  await userEvent.keyboard("{ArrowUp}");
  await expect.element(anthropic).toHaveFocus();
  await expect.element(page.getByRole("option", { name: /Claude Sonnet 5\.5/u })).toBeVisible();

  (list.element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowDown}");
  const sonnet = page.getByRole("option", { name: /Claude Sonnet 5\.5/u });
  await expect.element(list).toHaveAttribute("aria-activedescendant", sonnet.element().id);
  expect(native.choose).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  expect(native.choose).toHaveBeenCalledWith(PROFILE, "lead", "anthropic/claude-sonnet-5-5");
});

test("typing slides the search in over every provider, Enter takes the first match, Escape puts it away", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("openai/gpt-6-luna"));
  native.choose.mockResolvedValue(
    view("anthropic/claude-sonnet-5-5", "anthropic/claude-sonnet-5-5"),
  );
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna/u }).click();

  await userEvent.keyboard("sonnet");
  const field = page.getByRole("combobox", { name: "Search models" });
  await expect.element(field).toHaveValue("sonnet");
  await expect.poll(() => page.getByRole("option").all().length).toBe(2);
  await expect.element(page.getByRole("group", { name: "Anthropic" })).toBeVisible();
  await expect.element(page.getByRole("group", { name: "OpenRouter" })).toBeVisible();

  await userEvent.keyboard("{Escape}");
  await expect.element(field).toHaveValue("");
  await expect
    .element(page.getByRole("button", { name: "Search models" }))
    .toHaveAttribute("aria-expanded", "false");
  await expect.element(page.getByRole("option", { name: /GPT-6 Astra/u })).toBeVisible();

  await userEvent.keyboard("sonnet{Enter}");
  expect(native.choose).toHaveBeenCalledWith(PROFILE, "lead", "anthropic/claude-sonnet-5-5");
});

test("the clear button empties the search and returns to the provider's list", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("openai/gpt-6-luna"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna/u }).click();
  await userEvent.keyboard("zzz");
  await expect.element(page.getByText("No model matches")).toBeVisible();
  await page.getByRole("button", { name: "Clear search" }).click();
  await expect.element(page.getByRole("combobox", { name: "Search models" })).toHaveValue("");
  await expect.element(page.getByRole("option", { name: /GPT-6 Sol/u })).toBeVisible();
});

test("the effort shows in a word, and the card turns into its control to set it", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("openai/gpt-6-luna"));
  native.effort.mockImplementation(async (_profile: string, effort: WorkModelReasoning) =>
    view("openai/gpt-6-luna", null, effort),
  );
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna, Medium effort/u }).click();

  // At rest the card is the model, with its effort in a word; the control is not built.
  const pill = page.getByRole("button", { name: "Effort: Medium" });
  await expect.element(pill).toHaveAttribute("aria-expanded", "false");
  expect(page.getByRole("slider").query()).toBeNull();
  expect(document.querySelector(".model-menu .core")).toBeNull();

  await pill.click();
  const effort = page.getByRole("slider", { name: "Effort" });
  await expect.element(effort).toHaveFocus();
  await expect.element(effort).toHaveAttribute("aria-valuemax", "4");
  await expect.element(effort).toHaveAttribute("aria-valuetext", "Medium");
  // The model is never shown beside it.
  expect(document.querySelector(".model-menu .face.model")?.hasAttribute("inert")).toBe(true);
  const pace = () =>
    document
      .querySelector(".model-menu .core")!
      .getAnimations({ subtree: true })
      .map((run) => run.playbackRate)[0];
  await expect.poll(pace).toBeGreaterThan(0);
  const calm = pace()!;

  await userEvent.keyboard("{End}");
  await expect.element(effort).toHaveAttribute("aria-valuetext", "Max");
  expect(native.effort).toHaveBeenLastCalledWith(PROFILE, "max");
  await expect.poll(pace).toBeGreaterThan(calm);
  await expect
    .element(screen.getByRole("button", { name: /Model: GPT-6 Luna, Max effort/u }))
    .toBeInTheDocument();

  // Used, it turns back to the model and hands the keys to the button that opened it.
  await expect.element(page.getByRole("button", { name: "Effort: Max" })).toHaveFocus();
  expect(document.querySelector(".model-menu .face.effort")?.hasAttribute("inert")).toBe(true);
});

test("Escape turns the open effort back first, and only then closes the menu", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("openai/gpt-6-luna"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  const trigger = screen.getByRole("button", { name: /Model: GPT-6 Luna/u });
  await trigger.click();
  await page.getByRole("button", { name: "Effort: Medium" }).click();
  await expect.element(page.getByRole("slider", { name: "Effort" })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect
    .element(page.getByRole("button", { name: "Effort: Medium" }))
    .toHaveAttribute("aria-expanded", "false");
  await expect.element(page.getByRole("region", { name: "GPT-6 Luna" })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("region", { name: "GPT-6 Luna" })).not.toBeInTheDocument();
});

test("a star on a row keeps the model under Favourites, across providers", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  await preferences.init();
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  expect(page.getByRole("tab", { name: "Favourites" }).query()).toBeNull();
  const favourites = page.getByRole("button", { name: "Favourites", exact: true });
  await expect.element(favourites).toHaveAttribute("aria-pressed", "false");

  await page.getByRole("button", { name: "Add Claude Sonnet 5.5 to favourites" }).click();
  await page.getByRole("tab", { name: "OpenAI" }).click();
  await page.getByRole("button", { name: "Add GPT-6 Sol to favourites" }).click();
  await favourites.click();
  await expect.element(favourites).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => page.getByRole("option").all().length).toBe(2);
  await expect.element(page.getByRole("group", { name: "Anthropic" })).toBeVisible();
  await expect.element(page.getByRole("group", { name: "OpenAI" })).toBeVisible();

  await page.getByRole("button", { name: "Remove GPT-6 Sol from favourites" }).click();
  await expect.poll(() => page.getByRole("option").all().length).toBe(1);
  await expect
    .poll(() => native.settings["work.favourite-models"])
    .toBe("anthropic/claude-sonnet-5-5");

  // The same button goes back to the provider that was open.
  await favourites.click();
  await expect.element(favourites).toHaveAttribute("aria-pressed", "false");
  await expect
    .element(page.getByRole("tab", { name: "OpenAI" }))
    .toHaveAttribute("aria-selected", "true");
  preferences.dispose();
});

test("a row shows no tier word, and its check stands at the end where the star takes its place", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  const list = document.querySelector(".model-menu [role=listbox]")!;
  expect(list.textContent).not.toMatch(/Flagship|Balanced|Lightweight/u);
  const row = list.querySelector('[aria-selected="true"]')!;
  const slot = row.querySelector(".slot")!;
  expect(slot.querySelector(".check svg")).not.toBeNull();
  const edge = (element: Element) => element.getBoundingClientRect().right;
  expect(edge(slot)).toBeGreaterThan(edge(row.querySelector(".option-name")!));
  expect(row.firstElementChild?.classList.contains("option-name")).toBe(true);
});

test("an empty search puts itself away when the menu is clicked elsewhere", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  const search = page.getByRole("button", { name: "Search models" });
  await search.click();
  await expect.element(search).toHaveAttribute("aria-expanded", "true");
  await page.getByRole("region", { name: "Claude Opus 5.5" }).click();
  await expect.element(search).toHaveAttribute("aria-expanded", "false");

  // With words in it, the search stays until it is cleared or a place is picked.
  await search.click();
  await userEvent.keyboard("sol");
  await page.getByRole("region", { name: "Claude Opus 5.5" }).click();
  await expect.element(page.getByRole("combobox", { name: "Search models" })).toHaveValue("sol");
  await page.getByRole("tab", { name: "OpenAI" }).click();
  await expect.element(search).toHaveAttribute("aria-expanded", "false");
  await expect.element(page.getByRole("combobox", { name: "Search models" })).toHaveValue("");
});

test("the effort control is set by a click and a drag, and turns back after a rest, a click elsewhere or Escape", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("openai/gpt-6-luna"));
  native.effort.mockImplementation(async (_profile: string, effort: WorkModelReasoning) => {
    await new Promise((done) => setTimeout(done, 30));
    return view("openai/gpt-6-luna", null, effort);
  });
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna/u }).click();
  const pill = () => page.getByRole("button", { name: /^Effort:/u });
  const slider = page.getByRole("slider", { name: "Effort" });
  const asked = native.effort.mock.calls.length;
  const open = async () => {
    await pill().click();
    await expect.element(slider).toBeVisible();
  };

  await open();
  await slider.click({ position: { x: 96, y: 18 } });
  await expect.element(slider).toHaveAttribute("aria-valuetext", "Max");
  await slider.click({ position: { x: 6, y: 18 } });
  await expect.element(slider).toHaveAttribute("aria-valuetext", "Low");
  expect(native.effort.mock.calls.slice(asked).map((call) => call[1])).toEqual(["max", "low"]);

  // Dragged from the thumb, it follows the pointer and lands on the stop it is let go at.
  const thumb = page.elementLocator(document.querySelector(".model-menu .thumb")!);
  await userEvent.dragAndDrop(thumb, slider, { targetPosition: { x: 52, y: 18 } });
  await expect.element(slider).toHaveAttribute("aria-valuetext", "High");
  expect(document.querySelector(".model-menu .thumb")).not.toBeNull();

  // Used, it turns back a moment after the last change.
  await expect
    .poll(() => pill().element().getAttribute("aria-expanded"), { timeout: 4000 })
    .toBe("false");

  // Left alone, it turns back after a rest.
  const opened = performance.now();
  await open();
  await new Promise((done) => setTimeout(done, 1500));
  await expect.element(pill()).toHaveAttribute("aria-expanded", "true");
  await expect
    .poll(() => pill().element().getAttribute("aria-expanded"), { timeout: 4000 })
    .toBe("false");
  expect(performance.now() - opened).toBeGreaterThan(2500);

  // A click elsewhere in the menu puts it away at once.
  await open();
  await page.getByRole("tab", { name: "Anthropic" }).click();
  await expect.element(pill()).toHaveAttribute("aria-expanded", "false");
});

test("a model whose wire sets no effort shows no effort control", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  const plain = models({ keys: { mistral: "valid" }, lead: "mistral/mistral-medium-3-5" });
  plain.entries.push({
    ...plain.entries[0]!,
    id: "mistral/mistral-medium-3-5",
    model: { provider: "mistral", wire: "chat_completions", model: "mistral-medium-3-5" },
    display_name: "Mistral Medium 3.5",
  });
  native.read.mockResolvedValue(plain);
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: "Model: Mistral Medium 3.5" }).click();
  await expect
    .element(page.getByRole("option", { name: /Mistral Medium 3\.5/u }))
    .toHaveAttribute("aria-selected", "true");
  expect(page.getByRole("slider").query()).toBeNull();
  await expect.element(page.getByText("Its own pace")).toBeVisible();
});

test("without any key the control is one calm way to add a key, straight to Settings", async () => {
  await page.viewport(1200, 800);
  native.read.mockResolvedValue(models({}));
  native.ready.mockImplementation(ready(false));
  const onsettings = vi.fn();
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings });
  await screen.getByRole("button", { name: "Add a model key" }).click();
  expect(onsettings).toHaveBeenCalledTimes(1);
  expect(page.getByRole("listbox").query()).toBeNull();
});

test("signed out where hosted models exist, Zephium AI is one sign-in away", async () => {
  await page.viewport(1200, 800);
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  native.account.mockResolvedValue({
    account: {
      version: 1,
      available: true,
      server: "https://api.zephium.app",
      custom_server: false,
      hosted_models: true,
      billing: true,
      signup_open: true,
      signed_in: false,
      pending_email: null,
      resend_in: null,
      email: null,
      name: null,
      plan: null,
      usage: null,
      subscription: null,
      offers: [],
      checkout_open: false,
      notice: null,
    },
    fault: null,
    retry_after: null,
  });
  native.ready.mockImplementation(ready(false));
  const keyless = await render(ModelPicker, { profile: PROFILE });
  await expect.element(keyless.getByRole("button", { name: "Sign in or add a key" })).toBeVisible();
  await keyless.unmount();

  native.ready.mockImplementation(ready(true));
  const screen = await render(ModelPicker, { profile: PROFILE });
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  // Zephium's own is pinned above every provider, ready or not.
  const rail = page.getByRole("tab").all();
  expect(rail[0]!.element().getAttribute("aria-label")).toBe("Zephium AI, sign in to use");
  expect(rail[1]!.element().getAttribute("aria-label")).toBe("Anthropic");
  await page.getByRole("tab", { name: "Zephium AI, sign in to use" }).click();
  await expect.element(page.getByText("hosted models", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Sign in" }).click();
  expect(native.command).toHaveBeenCalledWith("settings.account");
});

test("the menu says so when no chosen model can search the web", async () => {
  await page.viewport(1200, 800);
  native.read.mockResolvedValue(
    models({ keys: { deep_seek: "valid" }, lead: "deepseek/deepseek-v4-pro" }),
  );
  native.ready.mockImplementation(async (profile: string) => ({
    version: 1,
    profile,
    ready: true,
    missing_roles: [],
    search: "unavailable",
    fault: null,
  }));
  const screen = await render(ModelPicker, { profile: PROFILE });
  await screen.getByRole("button", { name: /Model: DeepSeek V4 Pro/u }).click();
  await expect.element(page.getByText("Web search is off", { exact: false })).toBeVisible();
});

test("choosing a model leaves the composer open and the cursor in the words", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  native.choose.mockResolvedValue(view("openai/gpt-6-sol", "openai/gpt-6-sol"));
  const screen = await render(ModelBarStage, { profile: PROFILE });
  const bar = () => screen.container.querySelector<HTMLElement>(".work-bar")!;
  const words = screen.getByRole("textbox");
  await words.click();
  await words.fill("Plan the trip");
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  await page.getByRole("tab", { name: "OpenAI" }).click();
  await page.getByRole("option", { name: /GPT-6 Sol/u }).click();
  await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
  await expect.element(words).toHaveFocus();
  expect(bar().dataset.engaged).toBe("true");
  expect(bar().dataset.mode).toBe("focus");
  await expect.element(words).toHaveValue("Plan the trip");
});

test("closing the menu from the chip leaves an empty composer engaged and focused", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelBarStage, { profile: PROFILE });
  const bar = () => screen.container.querySelector<HTMLElement>(".work-bar")!;
  const words = screen.getByRole("textbox");
  await words.click();
  const chip = screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u });
  await chip.click();
  await expect.element(page.getByRole("listbox")).toBeVisible();
  await chip.click();
  await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
  await expect.element(words).toHaveFocus();
  await new Promise((done) => setTimeout(done, 100));
  expect(bar().dataset.mode).toBe("focus");
});

test("a press on the words while the menu is open closes it and puts the cursor there", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const screen = await render(ModelBarStage, { profile: PROFILE });
  const words = screen.getByRole("textbox");
  await words.click();
  await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
  await expect.element(page.getByRole("listbox")).toBeVisible();
  await words.click();
  await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
  await expect.element(words).toHaveFocus();
});

test("a hosted model the plan leaves out names the plan that opens it and leads to Account", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.command.mockClear();
  native.choose.mockClear();
  const hosted = models({
    cloud: true,
    lead: "zephium/claude-sonnet-5-5",
    chosen: "zephium/claude-sonnet-5-5",
  });
  const max = entry("cloud", "claude-opus-5-5", "Claude Opus 5.5", true, ["lead"]);
  const other = entry("cloud", "claude-fable-5-1", "Claude Fable 5.1", true, ["lead"]);
  native.read.mockResolvedValue({
    ...hosted,
    entries: [...hosted.entries, max, other],
    cloud: {
      ...hosted.cloud,
      locked: [max.id, other.id],
      required: [{ id: max.id, plan: "max" }],
    },
  });
  native.account.mockResolvedValue({
    account: accountFixture({ signed_in: true, plan: "pro" }),
    fault: null,
    retry_after: null,
  });
  const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
  await screen.getByRole("button", { name: /Model: Claude Sonnet 5\.5/u }).click();

  // The plan the server names is the badge; one it does not name says Upgrade.
  const row = page.getByRole("option", { name: /Claude Opus 5\.5 needs the Max plan/u });
  await expect.element(row).toHaveTextContent(/Claude Opus 5\.5\s*Max/u);
  const plain = page.getByRole("option", { name: /Claude Fable 5\.1 needs a higher plan/u });
  await expect.element(plain).toHaveTextContent(/Claude Fable 5\.1\s*Upgrade/u);
  expect(page.getByText("Not in your plan").query()).toBeNull();

  await row.click();
  expect(native.choose).not.toHaveBeenCalled();
  expect(native.command).toHaveBeenCalledWith("settings.account");
});

test("a model menu opened in a right-to-left layout reads and anchors that way", async () => {
  await page.viewport(1200, 800);
  native.ready.mockImplementation(ready(true));
  native.read.mockResolvedValue(view("anthropic/claude-opus-5-5"));
  const root = document.documentElement;
  root.dir = "rtl";
  try {
    const screen = await render(ModelPicker, { profile: PROFILE, onsettings: vi.fn() });
    // Keep the chip away from the viewport edge so the panel has room to unfold
    // on its inline-start side and `shift` does not move it.
    screen.container.style.paddingInlineStart = "500px";
    const trigger = screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u });
    await trigger.click();
    const panel = await page.getByRole("region", { name: "Claude Opus 5.5" }).element();
    expect(getComputedStyle(panel).direction).toBe("rtl");
    // `align="end"` is the inline end, which in RTL is the trigger's left edge.
    // The panel springs in with a transform; measure once it has landed.
    await new Promise((done) => setTimeout(done, 600));
    const menu = document.querySelector<HTMLElement>(".model-menu")!;
    const chip = trigger.element().getBoundingClientRect();
    const box = menu.getBoundingClientRect();
    expect(Math.abs(box.left - chip.left)).toBeLessThan(2);
  } finally {
    root.dir = "";
  }
});

test.each(["lead", "page"] as const)(
  "retry loads the saved %s model without changing it",
  async (role) => {
    const id = "anthropic/claude-opus-5-5";
    const saved = view(id);
    saved.effective.page = id;
    let release!: () => void;
    const wait = new Promise<void>((done) => (release = done));
    native.read
      .mockReset()
      .mockResolvedValueOnce({ ...saved, fault: "unavailable" })
      .mockImplementationOnce(async () => {
        await wait;
        return saved;
      });
    native.choose.mockClear();
    native.ready.mockImplementation(ready(true));
    const screen = await render(ModelPicker, { profile: PROFILE, role });
    try {
      const retry = screen.getByRole("button", { name: /Try again/ });
      await expect.element(retry).toBeEnabled();
      (retry.element() as HTMLButtonElement).focus();
      await userEvent.keyboard("{Enter}");
      await expect.element(retry).toHaveAttribute("aria-busy", "true");
      await userEvent.keyboard("{Enter}");
      await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
      expect(native.read).toHaveBeenCalledTimes(2);
      release();
      const trigger = screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u });
      await expect.element(trigger).toHaveFocus();
      await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
      await trigger.click();
      await expect.element(page.getByRole("listbox")).toHaveFocus();
      await userEvent.keyboard("{Escape}");
      await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
      expect(native.read).toHaveBeenCalledTimes(2);
      expect(native.choose).not.toHaveBeenCalled();
    } finally {
      release();
      await screen.unmount();
    }
  },
);

test.each(["picker", "draft"] as const)(
  "a late missing-key reply keeps focus on the %s after retry",
  async (where) => {
    await page.viewport(1200, 800);
    native.account.mockResolvedValueOnce({
      account: accountFixture({ hosted_models: false }),
      fault: null,
      retry_after: null,
    });
    native.read.mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce(models({}));
    let release!: () => void;
    const wait = new Promise<void>((done) => (release = done));
    native.ready.mockImplementationOnce(ready(true)).mockImplementation(async (profile) => {
      await wait;
      return ready(false)(profile);
    });
    const screen = await render(ModelBarStage, { profile: PROFILE });
    try {
      const field = screen.getByRole("textbox");
      await field.click();
      const retry = screen.getByRole("button", { name: /Try again/u });
      await expect.element(retry).toBeVisible();
      (retry.element() as HTMLButtonElement).focus();
      await userEvent.keyboard("{Enter}");
      const trigger = screen.getByRole("button", { name: "Model", exact: true });
      await expect.element(trigger).toHaveFocus();
      if (where === "draft") await field.fill("Back to writing");
      release();
      const add = screen.getByRole("button", { name: "Add a model key" });
      await expect.element(add).toBeVisible();
      await expect.element(where === "draft" ? field : add).toHaveFocus();
      if (where === "draft") await expect.element(field).toHaveValue("Back to writing");
    } finally {
      release();
      await screen.unmount();
      native.ready.mockImplementation(ready(true));
    }
  },
);

test("retrying the model list leaves the Work draft and its focus alone", async () => {
  await page.viewport(1200, 800);
  const saved = view("anthropic/claude-opus-5-5");
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  native.ready.mockImplementation(ready(true));
  native.read.mockRejectedValueOnce(new Error("offline")).mockImplementationOnce(async () => {
    await wait;
    return saved;
  });
  const screen = await render(ModelBarStage, { profile: PROFILE });
  try {
    const words = screen.getByRole("textbox");
    await words.click();
    const retry = screen.getByRole("button", { name: /Try again/ });
    await retry.click();
    await expect.element(retry).toHaveAttribute("aria-busy", "true");
    await words.fill("Finish the draft");
    release();
    await expect
      .element(screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }))
      .toBeEnabled();
    await expect.element(words).toHaveValue("Finish the draft");
    await expect.element(words).toHaveFocus();
  } finally {
    release();
    await screen.unmount();
  }
});
