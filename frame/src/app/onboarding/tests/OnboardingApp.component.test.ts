import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type {
  AccountReplyV1,
  Material,
  WorkLocalServerV1,
  WorkModelsV1,
} from "$shared/ipc/bindings";
import { browserImport, type ImportAdapter, type ImportJob } from "$domain/browser-import";
import { fakeTabs } from "./onboarding-tabs.svelte";
import OnboardingApp from "../OnboardingApp.svelte";

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  intro: 0,
  ready: 0,
  finished: 0,
  endpoint: null as string | null,
  opens: true,
  modelFailure: null as "fault" | "invoke" | null,
  material: "none" as Material,
  discovery: null as Promise<WorkLocalServerV1[]> | null,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
    uiInfo: async () => ({ material: native.material }),
    operationsReconcile: async () => [],
    operationAcknowledge: async () => true,
    uiReady: async () => {
      native.ready++;
      return true;
    },
    onboardingFinish: async () => {
      native.finished++;
      return native.opens;
    },
    accountGet: async () =>
      ({
        account: { available: true, hosted_models: true, signed_in: false },
        fault: null,
        retry_after: null,
      }) as unknown as AccountReplyV1,
    workLocalServers: async () =>
      native.discovery ?? [{ kind: "ollama", base: "http://localhost:11434/v1", models: 3 }],
    workSetModelEndpoint: async (_profile: string, base: string | null) => {
      native.endpoint = base;
      if (native.modelFailure === "invoke") throw new Error("unavailable");
      return { fault: native.modelFailure === "fault" ? "unavailable" : null } as WorkModelsV1;
    },
    agentsInstalled: async () => ["codex"],
    onboardingPlayIntro: async () => {
      native.intro++;
      return true;
    },
    keymapEntries: async () => [
      {
        id: "url.focus",
        title: "Open Location",
        group: "view",
        accelerator: "CmdOrCtrl+L",
        default_accelerator: "CmdOrCtrl+L",
        customizable: true,
        customized: false,
      },
    ],
    launcherTrigger: async () => ({
      shortcut: "CmdOrCtrl+Shift+Space",
      default_shortcut: "CmdOrCtrl+Shift+Space",
      registered: true,
      editable: true,
      double_tap: "off",
      double_tap_supported: true,
      accessibility: true,
    }),
  });
});
vi.mock("$domain/tabs", async () => ({
  tabs: (await import("./onboarding-tabs.svelte")).fakeTabs,
}));

let report: ((job: ImportJob) => void) | null = null;
const importer: ImportAdapter = {
  sources: async () => [
    {
      id: "arc",
      browser: "arc",
      name: "Arc",
      profiles: [{ id: "Default", name: "Personal" }],
      kinds: ["bookmarks", "history"],
      needsPermission: false,
      running: false,
    },
    {
      id: "chrome",
      browser: "chrome",
      name: "Chrome",
      profiles: [{ id: "Default", name: "Alex" }],
      kinds: ["bookmarks", "history"],
      needsPermission: false,
      running: false,
    },
    {
      id: "safari",
      browser: "safari",
      name: "Safari",
      profiles: [],
      kinds: ["bookmarks", "history"],
      needsPermission: true,
      running: false,
    },
  ],
  start: async () => true,
  cancel: async () => {},
  onProgress: (listener) => {
    report = listener;
    return () => (report = null);
  },
  openPermissionSettings: async () => {},
};

beforeEach(async () => {
  native.settings = {};
  native.intro = 0;
  native.ready = 0;
  native.finished = 0;
  native.endpoint = null;
  native.opens = true;
  native.modelFailure = null;
  native.discovery = null;
  native.material = "none";
  fakeTabs.reset();
  browserImport.provide(importer);
  await page.viewport(1320, 860);
});
afterEach(() => {
  browserImport.provide(null);
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
  document.body.style.background = "";
});

const settled = () =>
  Promise.all(
    document
      .getAnimations()
      .filter((animation) => animation.effect?.getTiming().iterations !== Infinity)
      .map((animation) => animation.finished.catch(() => undefined)),
  );
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function capture(name: string, { wait = true } = {}) {
  if (wait) await Promise.race([settled(), pause(3000)]);
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await pause(80);
    await page.screenshot({ path: `../../../../../target/onboarding/${name}-${theme}.png` });
  }
  document.documentElement.dataset.theme = "dark";
}

const next = () =>
  page
    .getByRole("navigation")
    .getByRole("button", { name: /^(Continue|Skip|Not now)/u })
    .click();
/** The name has formed: only then does welcome answer. */
const formed = () =>
  expect
    .poll(() => document.querySelector(".onboarding")?.getAttribute("data-phase"), {
      timeout: 6000,
    })
    .toMatch(/^(formed|still)$/u);

test("the first run, from the name in the air to the browser", { timeout: 180_000 }, async () => {
  document.documentElement.dataset.theme = "dark";
  render(OnboardingApp);
  // Drawn before native is told it may show the window, and told once.
  await expect.poll(() => native.ready).toBe(1);

  // The air gathers into the name, once, with the intro asked for once.
  await pause(900);
  await capture("01-forming", { wait: false });
  const begin = page.getByRole("button", { name: /Get started/u });
  await formed();
  await pause(1600);
  await capture("02-welcome", { wait: false });
  expect(native.intro).toBe(1);
  // Nothing of the formation is left running.
  await expect.poll(() => document.querySelector("canvas.air"), { timeout: 4000 }).toBeNull();

  // Welcome pulls back from the new tab's sky to the window it belongs to.
  await begin.click();
  await expect
    .element(page.getByRole("heading", { name: "Bring your web with you." }))
    .toBeVisible();
  // No greeting is turned on, and the name is left as it was.
  expect(native.settings["ui.newtab-greeting"]).toBeUndefined();
  expect(fakeTabs.profile().name).toBe("Personal");
  // The engine chosen beside the import is the one search uses.
  await page.getByRole("radio", { name: "Google" }).click();
  await expect.poll(() => native.settings["search.engine"]).toBe("google");
  await page.getByRole("radio", { name: "Arc" }).click();
  await capture("04-import");
  await page.getByRole("button", { name: "Import", exact: true }).click();
  report?.({
    source: "arc",
    profile: "Default",
    finished: false,
    cancelled: false,
    kinds: [
      { kind: "bookmarks", state: "done", done: 1204, total: 1204 },
      { kind: "history", state: "running", done: 9200, total: 18392 },
    ],
  });
  await capture("05-importing");
  report?.({
    source: "arc",
    profile: "Default",
    finished: true,
    cancelled: false,
    kinds: [
      { kind: "bookmarks", state: "done", done: 1204, total: 1204 },
      { kind: "history", state: "done", done: 18392, total: 18392 },
    ],
  });
  await expect.element(page.getByText("19,596 items brought over")).toBeVisible();
  await capture("06-imported");

  await next();
  // The same switch as Settings → AI, with the browser with agents chosen.
  await expect.element(page.getByRole("heading", { name: "How you’ll use it." })).toBeVisible();
  await expect.element(page.getByRole("radio", { name: /^Browser with agents/u })).toBeChecked();
  await capture("07-use");
  await page.getByRole("radio", { name: /^Just the browser/u }).click();
  await expect.poll(() => native.settings["ai.enabled"]).toBe("false");
  // Just the browser walks no agents step.
  await expect
    .poll(() => document.querySelector(".bar ol")?.getAttribute("aria-label"))
    .toBe("Step 2 of 3");
  await capture("07b-use-browser");
  await page.getByRole("radio", { name: /^Browser with agents/u }).click();
  await expect.poll(() => native.settings["ai.enabled"]).toBe("true");

  await next();
  await expect.element(page.getByRole("heading", { name: "Your agents." })).toBeVisible();
  // Coding agents found on this computer, by their own marks.
  const coding = page.getByRole("list", { name: "Coding agents on this computer" });
  await expect.element(coding).toHaveTextContent("Codex Ready");
  await expect.element(coding).toHaveTextContent("Claude Code Not installed");
  // Nothing is chosen for the person; a server already running here is named.
  await expect.element(page.getByRole("button", { name: /^Not now/u })).toBeVisible();
  await expect.element(page.getByText("Ollama is running")).toBeVisible();
  await expect.element(page.getByRole("radio", { name: /^Zephium Cloud/u })).toBeVisible();
  await page.getByRole("radio", { name: /A local model/u }).click();
  await expect.element(page.getByRole("button", { name: /^Continue/u })).toBeVisible();
  await capture("08-agents");

  await next();
  await expect.element(page.getByRole("heading", { name: "Ready when you are." })).toBeVisible();
  await expect
    .element(page.getByText("Your desk is open. Search, ask, or just browse."))
    .toBeVisible();
  await capture("09-ready");

  // The scene steps back, then native takes the window for the browser and
  // nothing of onboarding stays mounted.
  await page.getByRole("button", { name: /Start browsing/u }).click();
  await expect.poll(() => native.finished, { timeout: 4000 }).toBe(1);
  // The running server is connected here, and the browser opens on the new
  // tab the scene ended on, with no other tab opened for it.
  expect(native.endpoint).toBe("http://localhost:11434/v1");
  expect(fakeTabs.opened()).toBe(0);
  // The browser is told to put the caret in the desk's field.
  expect(sessionStorage.getItem("zephium.onboarded")).toBe("1");
  sessionStorage.removeItem("zephium.onboarded");
  await expect.poll(() => document.querySelector(".onboarding")).toBeNull();
});

test(
  "if the browser cannot open, onboarding comes back and says so",
  { timeout: 30_000 },
  async () => {
    native.opens = false;
    document.documentElement.dataset.theme = "dark";
    render(OnboardingApp);
    await formed();
    await page.getByRole("button", { name: /Get started/u }).click();
    await page.getByRole("button", { name: "Skip setup" }).click();
    await expect.element(page.getByText("The browser could not open. Try again.")).toBeVisible();
    expect(native.finished).toBe(1);
    await expect
      .poll(() => document.querySelector(".onboarding")?.getAttribute("data-leaving"))
      .toBe("false");
  },
);

test("over a material, the window's own glass is the ground", { timeout: 30_000 }, async () => {
  document.documentElement.dataset.theme = "dark";
  native.material = "liquid_glass";
  document.body.style.background =
    "linear-gradient(115deg, #2b1c3a, #c2553f 38%, #e9a26b 52%, #2f6b5e 70%, #10222a)";
  render(OnboardingApp);
  await formed();
  await pause(1600);
  await capture("02-welcome-glass", { wait: false });
});

test("skipping finishes onboarding from anywhere", { timeout: 20_000 }, async () => {
  document.documentElement.dataset.theme = "dark";
  render(OnboardingApp);
  await formed();
  await page.getByRole("button", { name: /Get started/u }).click();
  await page.getByRole("button", { name: "Skip setup" }).click();
  await expect.poll(() => native.finished, { timeout: 4000 }).toBe(1);
  await expect.poll(() => document.querySelector(".onboarding")).toBeNull();
});

test("Enter moves on", { timeout: 20_000 }, async () => {
  document.documentElement.dataset.theme = "dark";
  render(OnboardingApp);
  await formed();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(page.getByRole("heading", { name: "Bring your web with you." }))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("heading", { name: "How you’ll use it." })).toBeVisible();
});

test("whatever was chosen, the browser opens on a new tab", { timeout: 30_000 }, async () => {
  document.documentElement.dataset.theme = "dark";
  // A profile from before, left on a page.
  fakeTabs.showPage("https://example.com/");
  render(OnboardingApp);
  await formed();
  await page.getByRole("button", { name: /Get started/u }).click();
  await page.getByRole("button", { name: "Skip setup" }).click();
  await expect.poll(() => native.finished, { timeout: 4000 }).toBe(1);
  expect(fakeTabs.opened()).toBe(1);
});

for (const failure of ["fault", "invoke"] as const) {
  test(
    `local model ${failure} failure keeps onboarding open for retry`,
    { timeout: 30_000 },
    async () => {
      native.modelFailure = failure;
      fakeTabs.showPage("https://example.com/");
      render(OnboardingApp);
      await formed();
      await page.getByRole("button", { name: /Get started/u }).click();
      for (let step = 0; step < 2; step++) await next();
      await page.getByRole("radio", { name: /A local model/u }).click();
      await next();
      await page.getByRole("button", { name: /Start browsing/u }).click();
      await expect
        .element(page.getByText("The local model could not be saved. Try again."))
        .toBeVisible();
      expect(native.finished).toBe(0);
      expect(fakeTabs.opened()).toBe(0);
      await expect
        .poll(() => document.querySelector(".onboarding")?.getAttribute("data-leaving"))
        .toBe("false");
      native.modelFailure = null;
      await page.getByRole("button", { name: /Start browsing/u }).click();
      await expect.poll(() => native.finished, { timeout: 4000 }).toBe(1);
      expect(fakeTabs.opened()).toBe(1);
    },
  );
}

for (const result of ["found", "empty", "failed"] as const) {
  test(`local choice waits for ${result} discovery`, { timeout: 30_000 }, async () => {
    let resolve!: (servers: WorkLocalServerV1[]) => void;
    let reject!: (error: Error) => void;
    native.discovery = new Promise<WorkLocalServerV1[]>((done, failed) => {
      resolve = done;
      reject = failed;
    });
    render(OnboardingApp);
    await formed();
    await page.getByRole("button", { name: /Get started/u }).click();
    for (let step = 0; step < 2; step++) await next();
    await expect
      .element(page.getByRole("status").filter({ hasText: "Looking for local" }))
      .toBeVisible();
    await page.getByRole("radio", { name: /A local model/u }).click();
    await expect.element(page.getByRole("button", { name: /^Continue/u })).toBeDisabled();
    await expect.element(page.getByRole("button", { name: "Skip setup" })).toBeDisabled();
    for (const name of [/^Continue/u, "Skip setup"]) {
      await expect
        .element(page.getByRole("button", { name }))
        .toHaveAccessibleDescription("Looking for local models…");
    }
    await userEvent.keyboard("{Enter}");
    expect(document.querySelector(".onboarding")?.getAttribute("data-step")).toBe("agents");
    expect(native.finished).toBe(0);
    if (result === "failed") reject(new Error("discovery failed"));
    else
      resolve(
        result === "found"
          ? [{ kind: "ollama", base: "http://localhost:11434/v1", models: 3 }]
          : [],
      );
    await expect.element(page.getByRole("button", { name: /^Continue/u })).toBeEnabled();
    await expect.element(page.getByText("Looking for local models…")).not.toBeInTheDocument();
    for (const name of [/^Continue/u, "Skip setup"]) {
      await expect
        .element(page.getByRole("button", { name }))
        .not.toHaveAttribute("aria-describedby");
    }
    await next();
    await page.getByRole("button", { name: /Start browsing/u }).click();
    if (result === "found") {
      await expect.poll(() => native.finished, { timeout: 4000 }).toBe(1);
      expect(native.endpoint).toBe("http://localhost:11434/v1");
    } else {
      await expect
        .element(page.getByText("The local model could not be saved. Try again."))
        .toBeVisible();
      expect(native.finished).toBe(0);
      expect(native.endpoint).toBeNull();
    }
  });
}
