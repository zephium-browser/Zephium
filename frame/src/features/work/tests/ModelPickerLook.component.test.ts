import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  AccountV1,
  WorkModelProvider,
  WorkModelReasoning,
  WorkModelRole,
  WorkModelsV1,
} from "$shared/ipc/bindings";
import { preferences } from "$domain/preferences";
import { PROFILE, models } from "$shared/testing/work-models";
import ModelPickerStage from "./ModelPickerStage.svelte";

const native = vi.hoisted(() => ({
  view: null as unknown as WorkModelsV1,
  ready: true,
  hosted: false,
  settings: {} as Record<string, string>,
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { accountFixture } = await import("$shared/testing/account");
  return mockBindings({
    workModels: vi.fn(async () => native.view),
    workModelsReady: vi.fn(async (profile: string) => ({
      version: 1,
      profile,
      ready: native.ready,
      missing_roles: (native.ready ? [] : ["lead"]) as WorkModelRole[],
      fault: null,
    })),
    workSetModelEffort: vi.fn(async (_profile: string, effort: WorkModelReasoning | null) => {
      native.view = { ...native.view, effort };
      return native.view;
    }),
    workMoreModels: vi.fn(async (_profile: string, provider: WorkModelProvider) => ({
      provider,
      entries: [],
      fault: null,
    })),
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
    accountGet: vi.fn(async () => ({
      account: native.hosted
        ? accountFixture({ available: true, hosted_models: true, signed_in: false })
        : (null as unknown as AccountV1),
      fault: null,
      retry_after: null,
    })),
  });
});

const shots = "../../../../../target/look/model-picker";
const paintTimer = window.setTimeout.bind(window);
const settle = () => new Promise((done) => paintTimer(done, 450));

// Give the animation real time to paint without folding the slider during a slow capture.
async function holdSlider(run: () => Promise<void>) {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    await run();
  } finally {
    vi.useRealTimers();
  }
}

const keyed = (lead: string) =>
  models({
    keys: {
      anthropic: "valid",
      open_ai: "valid",
      deep_seek: "valid",
      open_router: "valid",
      google: "invalid",
    },
    lead,
  });

const themes = ["dark", "light"] as const;
type Material = "glass" | "solid";

async function capture(
  name: string,
  theme: (typeof themes)[number],
  material?: Material,
  expectedEffort?: string,
) {
  document.documentElement.dataset.theme = theme;
  const menu = document.querySelector(".model-menu");
  if (material === "solid") menu?.setAttribute("data-menu-material", "opaque");
  try {
    if (vi.isFakeTimers()) await vi.advanceTimersByTimeAsync(450);
    await settle();
    if (expectedEffort) {
      await expect
        .element(page.getByRole("slider", { name: "Effort" }))
        .toHaveAttribute("aria-valuetext", expectedEffort);
    }
    const suffix = material ? `-${material}` : "";
    await page.screenshot({ path: `${shots}/${name}-${theme}${suffix}.png` });
  } finally {
    document.documentElement.dataset.theme = "dark";
    menu?.removeAttribute("data-menu-material");
  }
}

/** Glass is the menus' own material; solid is the opaque policy a Windows sidebar asks for. */
async function shoot(name: string, materials: readonly (Material | undefined)[] = [undefined]) {
  for (const theme of themes) {
    for (const material of materials) await capture(name, theme, material);
  }
}

async function closePicker() {
  const trigger = document.querySelector<HTMLElement>('.model-trigger[aria-expanded="true"]');
  if (trigger) await page.elementLocator(trigger).click();
}

afterEach(async () => {
  await closePicker();
  native.ready = true;
  native.hosted = false;
  native.settings = {};
  preferences.dispose();
});

const rail = (name: RegExp) => page.getByRole("tab", { name });

test(
  "the chip, the card, a row's star, favourites, search, and the providers that wait on a step",
  { timeout: 60_000 },
  async () => {
    await page.viewport(1100, 700);
    native.hosted = true;
    native.view = keyed("anthropic/claude-opus-5-5");
    native.settings["work.favourite-models"] = "anthropic/claude-sonnet-5-5\nopenai/gpt-6-sol";
    await preferences.init();
    const screen = await render(ModelPickerStage, { profile: PROFILE });
    await shoot("rest");
    await screen.getByRole("button", { name: /Model: Claude Opus 5\.5/u }).click();
    await shoot("card", ["glass", "solid"]);
    await userEvent.hover(page.getByRole("option", { name: /Claude Fable 5\.1/u }));
    await shoot("hover-row");
    await userEvent.unhover(page.getByRole("listbox"));
    await holdSlider(async () => {
      await page.getByRole("button", { name: /^Effort: Medium/u }).click();
      await shoot("effort-face");
      await userEvent.keyboard("{Escape}");
    });
    await page.getByRole("button", { name: "Favourites", exact: true }).click();
    await shoot("favourites");
    await rail(/^OpenAI/u).click();
    await shoot("openai");
    await rail(/^DeepSeek/u).click();
    await shoot("deepseek-key");
    await rail(/^Google/u).click();
    await shoot("google-refused");
    await rail(/^Custom/u).click();
    await shoot("server");
    await rail(/^Zephium AI/u).click();
    await shoot("hosted");
    await rail(/^OpenRouter/u).click();
    await userEvent.keyboard("son");
    await shoot("search");
    await userEvent.keyboard("zzz");
    await shoot("search-empty");
  },
);

const levels = [
  ["low", "Low"],
  ["medium", "Medium"],
  ["high", "High"],
  ["xhigh", "Extra high"],
  ["max", "Max"],
] as const;

async function reachEffort(index: number) {
  await page.viewport(1100, 700);
  native.view = { ...keyed("openai/gpt-6-luna"), effort: "low" };
  const screen = await render(ModelPickerStage, { profile: PROFILE });
  await screen.getByRole("button", { name: /Model: GPT-6 Luna/u }).click();
  await page.getByRole("button", { name: /^Effort: Low/u }).click();
  const slider = page.getByRole("slider", { name: "Effort" });
  for (const [step, [, label]] of levels.slice(0, index + 1).entries()) {
    if (step) await userEvent.keyboard("{ArrowRight}");
    await expect.element(slider).toHaveAttribute("aria-valuetext", label);
  }
}

for (const [index, [level, label]] of levels.entries()) {
  const materials: (Material | undefined)[] = level === "max" ? ["glass", "solid"] : [undefined];
  for (const theme of themes) {
    for (const material of materials) {
      test(`effort from the slider's keys: ${level}, ${theme}, ${material ?? "glass"}`, async () => {
        await holdSlider(async () => {
          await reachEffort(index);
          await capture(`effort-${level}`, theme, material, label);
        });
      });
    }
  }
}

test("the model returns at maximum effort after the slider rests", async () => {
  await reachEffort(levels.length - 1);
  const pill = page.getByRole("button", { name: "Effort: Max" });
  await expect
    .poll(() => pill.element().getAttribute("aria-expanded"), { timeout: 4000 })
    .toBe("false");
  await shoot("rest-max");
});

test("a model with two efforts, and one with none", async () => {
  await page.viewport(1100, 700);
  native.view = keyed("deepseek/deepseek-v4-pro");
  const screen = await render(ModelPickerStage, { profile: PROFILE });
  await screen.getByRole("button", { name: /Model: DeepSeek V4 Pro/u }).click();
  await shoot("two-levels");
  await holdSlider(async () => {
    await page.getByRole("button", { name: /^Effort:/u }).click();
    await userEvent.keyboard("{ArrowRight}");
    await shoot("two-levels-high");
    await userEvent.keyboard("{Escape}");
  });
  await closePicker();
  await screen.unmount();

  native.view = models({
    keys: { mistral: "valid" },
    lead: "mistral/mistral-medium-3-5",
  });
  native.view.entries.push({
    ...native.view.entries[0]!,
    id: "mistral/mistral-medium-3-5",
    model: { provider: "mistral", wire: "chat_completions", model: "mistral-medium-3-5" },
    display_name: "Mistral Medium 3.5",
  });
  const plain = await render(ModelPickerStage, { profile: PROFILE });
  await plain.getByRole("button", { name: /Model: Mistral Medium 3\.5/u }).click();
  await shoot("no-effort");
});

test("keyless", async () => {
  await page.viewport(1100, 700);
  native.view = models({});
  native.ready = false;
  const keyless = await render(ModelPickerStage, { profile: PROFILE });
  await shoot("keyless");
  await keyless.unmount();
});
