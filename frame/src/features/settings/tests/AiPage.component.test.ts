import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { WorkLocalServerV1, WorkMoreModelsV1_Serialize } from "$shared/ipc/bindings";
import { PROFILE, models } from "$shared/testing/work-models";
import { compatiblePresets } from "$domain/ai";
import { emitNativeEvent } from "$shared/testing/native-events";
import AiPage from "../components/sections/AiPage.svelte";

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "00000000000000000000000001", kind: "regular" }) },
}));
const native = vi.hoisted(() => ({
  read: vi.fn(),
  set: vi.fn(),
  test: vi.fn(),
  choose: vi.fn(),
  account: vi.fn(),
  local: vi.fn(async () => [] as WorkLocalServerV1[]),
  endpoint: vi.fn(),
  more: vi.fn(async (): Promise<WorkMoreModelsV1_Serialize> => ({
    provider: "compatible",
    entries: [],
    fault: null,
  })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workModels: native.read,
    workSetProviderKey: native.set,
    workTestProviderKey: native.test,
    workChooseModel: native.choose,
    accountGet: native.account,
    workLocalServers: native.local,
    workSetModelEndpoint: native.endpoint,
    workMoreModels: native.more,
    voiceStatus: async () => ({
      version: 1,
      engines: ["on_device", "open_ai"],
      chosen: null,
      effective: "on_device",
      language: null,
      languages: ["en-US"],
      on_device: "en_US",
      microphone: "granted",
    }),
    workDecisionPreference: async () => ({
      version: 1,
      profile: PROFILE,
      choice: "recommended",
      effective: "standard",
      typesafe_key_present: false,
      error: null,
    }),
  });
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

async function renderCustomEditor() {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(models({}));
  const screen = await render(AiPage);
  await screen.getByRole("button", { name: "Set up", exact: true }).click();
  return screen;
}

test("Custom server presets fill the address and expose their model hints", async () => {
  const screen = await renderCustomEditor();
  const group = screen.getByRole("group", { name: "Suggested servers" });
  expect(group.getByRole("button").elements()).toHaveLength(compatiblePresets.length);

  for (const preset of compatiblePresets) {
    const button = group.getByRole("button", { name: preset.label, exact: true });
    await expect.element(button).toHaveAttribute("title", preset.models.join(", "));
    await button.click();
    await expect.element(screen.getByLabelText("Server address")).toHaveValue(preset.base);
    await expect.element(button).toHaveAttribute("aria-pressed", "true");
    for (const other of compatiblePresets.filter((row) => row.base !== preset.base)) {
      await expect
        .element(group.getByRole("button", { name: other.label, exact: true }))
        .toHaveAttribute("aria-pressed", "false");
    }
  }
});

test("changing a Custom server address or preset clears the draft key", async () => {
  const screen = await renderCustomEditor();
  const address = screen.getByLabelText("Server address");
  const secret = screen.getByLabelText("API key, if the server needs one");
  const first = compatiblePresets[0]!;
  const second = compatiblePresets[1]!;

  await screen.getByRole("button", { name: first.label, exact: true }).click();
  await secret.fill("draft-before-manual-edit");
  await address.fill("https://unlisted.example/v1");
  await expect.element(secret).toHaveValue("");
  for (const preset of compatiblePresets) {
    await expect
      .element(screen.getByRole("button", { name: preset.label, exact: true }))
      .toHaveAttribute("aria-pressed", "false");
  }

  await secret.fill("draft-before-preset");
  await screen.getByRole("button", { name: second.label, exact: true }).click();
  await expect.element(address).toHaveValue(second.base);
  await expect.element(secret).toHaveValue("");
});

test("an async save keeps its endpoint/key pair and preserves edits made while pending", async () => {
  const screen = await renderCustomEditor();
  const first = compatiblePresets[0]!;
  const second = compatiblePresets[1]!;
  const address = screen.getByLabelText("Server address");
  const secret = screen.getByLabelText("API key, if the server needs one");
  const endpoint = deferred<ReturnType<typeof models>>();
  native.endpoint.mockReturnValue(endpoint.promise);
  native.set.mockResolvedValue(models({ base: first.base, keys: { compatible: "valid" } }));

  await screen.getByRole("button", { name: first.label, exact: true }).click();
  await secret.fill("key-for-first-endpoint");
  const save = screen.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect.poll(() => native.endpoint.mock.calls.length).toBe(1);
  expect(native.endpoint).toHaveBeenCalledWith(PROFILE, first.base);

  await screen.getByRole("button", { name: second.label, exact: true }).click();
  await secret.fill("key-for-second-endpoint");
  endpoint.resolve(models({ base: first.base }));

  await expect.poll(() => native.set.mock.calls.length).toBe(1);
  expect(native.set).toHaveBeenCalledWith(PROFILE, "compatible", "key-for-first-endpoint");
  expect(native.set).not.toHaveBeenCalledWith(PROFILE, "compatible", "key-for-second-endpoint");
  await expect.element(save).toBeEnabled();
  await expect.element(address).toHaveValue(second.base);
  await expect.element(secret).toHaveValue("key-for-second-endpoint");
  await expect.element(save).toBeVisible();
});

test("a refused key is explained and acceptance makes no billing promise", async () => {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(models({ keys: { open_ai: "set" }, lead: "openai/gpt-6-sol" }));
  native.set
    .mockResolvedValueOnce({ ...models({ keys: { open_ai: "set" } }), fault: "key_refused" })
    .mockResolvedValueOnce(models({ keys: { open_ai: "set", anthropic: "valid" } }));
  const screen = await render(AiPage);

  await screen.getByRole("button", { name: "Add key" }).first().click();
  await userEvent.keyboard("sk-ant-wrong");
  await screen.getByRole("button", { name: "Save" }).click();
  expect(native.set).toHaveBeenCalledWith(PROFILE, "anthropic", "sk-ant-wrong");
  await expect.element(screen.getByText("Anthropic didn’t accept this key.")).toBeVisible();

  await screen.getByLabelText("Anthropic API key").fill("sk-ant-right");
  await screen.getByRole("button", { name: "Save" }).click();
  await expect.element(screen.getByText("Key accepted")).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Save" })).not.toBeInTheDocument();
});

test("Escape leaves the compatible server draft intact during composition", async () => {
  native.read.mockResolvedValue(models({}));
  const screen = await render(AiPage);
  await screen.getByRole("button", { name: "Set up", exact: true }).click();
  const address = screen.getByLabelText("Server address", { exact: true });
  await address.fill("https://example.com/v1");

  const escape = new KeyboardEvent("keydown", {
    key: "Escape",
    bubbles: true,
    cancelable: true,
    keyCode: 229,
  });
  expect(address.element().dispatchEvent(escape)).toBe(true);
  await expect.element(address).toHaveValue("https://example.com/v1");

  await userEvent.keyboard("{Escape}");
  await expect.element(address).not.toBeInTheDocument();
});

test("testing a stored key reports what the provider said", async () => {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(models({ keys: { open_ai: "set" } }));
  native.test.mockResolvedValue({ ...models({ keys: { open_ai: "set" } }), fault: "unreachable" });
  const screen = await render(AiPage);
  await screen.getByRole("button", { name: "Test" }).click();
  expect(native.test).toHaveBeenCalledWith(PROFILE, "open_ai");
  await expect
    .element(screen.getByText("Couldn’t reach OpenAI. Check your connection and try again."))
    .toBeVisible();
});

test("a role follows Automatic until the person chooses a model", async () => {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(
    models({ keys: { anthropic: "valid" }, lead: "anthropic/claude-opus-5-5" }),
  );
  native.choose.mockResolvedValue(
    models({
      keys: { anthropic: "valid" },
      lead: "anthropic/claude-sonnet-5-5",
      chosen: "anthropic/claude-sonnet-5-5",
    }),
  );
  const screen = await render(AiPage);
  await expect.element(screen.getByText("Automatic · Claude Opus 5.5")).toBeVisible();
  await screen.getByText("Automatic · Claude Opus 5.5").click();
  await page.getByRole("option", { name: /Claude Sonnet 5.5/ }).click();
  expect(native.choose).toHaveBeenCalledWith(PROFILE, "lead", "anthropic/claude-sonnet-5-5");
});

test.each(["request", "unavailable"])(
  "a refused model change restores the stored choice and reports the failure (%s)",
  async (fault) => {
    await page.viewport(1100, 1200);
    const view = models({ keys: { anthropic: "valid" }, lead: "anthropic/claude-opus-5-5" });
    native.read.mockResolvedValue(view);
    native.choose.mockReset().mockResolvedValue({ ...view, fault });
    const screen = await render(AiPage);
    const control = screen.getByLabelText("Work", { exact: true });
    await control.click();
    await page.getByRole("option", { name: /Claude Sonnet 5.5/u }).click();
    await expect
      .element(screen.getByRole("alert"))
      .toHaveTextContent("The model couldn’t be changed");
    await expect.element(control).toHaveTextContent("Automatic · Claude Opus 5.5");
  },
);

test("billing trouble preserves acceptance and the old Cloud group stays gone", async () => {
  await page.viewport(1100, 1200);
  const view = models({ keys: { open_ai: "valid" }, cloud: true });
  view.providers = view.providers.map((provider) =>
    provider.provider === "open_ai" ? { ...provider, fault: "billing" } : provider,
  );
  native.read.mockResolvedValue(view);
  const screen = await render(AiPage);
  await expect.element(screen.getByText("Key accepted")).toBeVisible();
  await expect
    .element(
      screen.getByText("Check your provider’s billing or available credits, then try again."),
    )
    .toBeVisible();
  await expect.element(screen.getByText("Zephium Cloud", { exact: true })).not.toBeInTheDocument();
});

test("Settings AI exposes Jev setup beside the regular model controls with honest fallback", async () => {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(models({ keys: { open_ai: "set" }, lead: "openai/gpt-6-sol" }));
  const screen = await render(AiPage);
  await expect.element(screen.getByRole("button", { name: "Add Jev key" })).toBeVisible();
  await expect.element(screen.getByRole("radio", { name: "Recommended" })).toBeChecked();
  await expect.element(screen.getByText("Active: Standard")).toBeVisible();
  await expect.element(screen.getByRole("heading", { name: "Work", exact: true })).toBeVisible();
});

test("Zephium AI is offered where the server hosts models, and shows the account once signed in", async () => {
  await page.viewport(1100, 1200);
  native.read.mockResolvedValue(models({}));
  const account = {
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
  };
  native.account.mockResolvedValue({ account, fault: null, retry_after: null });
  const screen = await render(AiPage);
  await expect.element(screen.getByRole("button", { name: "Sign in…" })).toBeVisible();
  await screen.unmount();

  native.read.mockResolvedValue(models({ cloud: true }));
  native.account.mockResolvedValue({
    account: {
      ...account,
      signed_in: true,
      email: "ada@example.com",
      plan: "free",
      usage: { used_percent: 30, resets_at: null, extra: false },
    },
    fault: null,
    retry_after: null,
  });
  const signed = await render(AiPage);
  await expect.element(signed.getByText("Signed in · Free plan · 30% used")).toBeVisible();
  await expect
    .element(signed.getByText("Add a provider key or sign in", { exact: false }))
    .not.toBeInTheDocument();
});

test("a model server already running here is one click away", async () => {
  await page.viewport(1100, 1400);
  native.read.mockResolvedValue(models({}));
  native.local.mockResolvedValue([
    { kind: "ollama", base: "http://localhost:11434/v1", models: 3 },
  ]);
  native.endpoint.mockResolvedValue(models({ base: "http://localhost:11434/v1" }));
  const screen = await render(AiPage);
  await screen.getByRole("button", { name: "Use Ollama on this computer" }).click();
  expect(native.endpoint).toHaveBeenCalledWith(PROFILE, "http://localhost:11434/v1");
  await expect
    .element(screen.getByText("Set OLLAMA_CONTEXT_LENGTH", { exact: false }))
    .toBeVisible();
});

test("a custom server is asked for its models once per address, even when it has none", async () => {
  await page.viewport(1100, 1200);
  native.more.mockReset();
  native.read.mockResolvedValue(models({ base: "http://localhost:11434/v1" }));
  for (const answer of [
    { provider: "compatible", entries: [], fault: null },
    { provider: "compatible", entries: [], fault: "unreachable" },
  ] satisfies WorkMoreModelsV1_Serialize[]) {
    native.more.mockReset();
    native.more.mockResolvedValue(answer);
    const screen = await render(AiPage);
    await expect.element(screen.getByText("http://localhost:11434/v1")).toBeVisible();
    await new Promise((settle) => setTimeout(settle, 400));
    expect(native.more).toHaveBeenCalledTimes(1);
    emitNativeEvent("workModelsChanged", { version: 1 });
    await new Promise((settle) => setTimeout(settle, 200));
    expect(native.more).toHaveBeenCalledTimes(1);
    screen.unmount();
  }
  native.more.mockReset();
  native.more.mockResolvedValue({ provider: "compatible", entries: [], fault: null });
  const screen = await render(AiPage);
  await expect.poll(() => native.more.mock.calls.length).toBe(1);
  native.read.mockResolvedValue(models({ base: "http://localhost:1234/v1" }));
  emitNativeEvent("workModelsChanged", { version: 1 });
  await expect.poll(() => native.more.mock.calls.length).toBe(2);
  screen.unmount();
});

test("a failed model list can be retried in Settings without saving a choice", async () => {
  const saved = models({});
  const pending = deferred<typeof saved>();
  native.read
    .mockReset()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce({ ...saved, profile: "other" })
    .mockReturnValueOnce(pending.promise);
  native.choose.mockClear();
  const screen = await render(AiPage);
  try {
    const retry = screen.getByRole("button", { name: "Try again", exact: true });
    await expect.element(retry).toBeEnabled();
    await retry.click();
    await expect.poll(() => native.read.mock.calls.length).toBe(2);
    await expect.element(retry).toBeEnabled();
    await retry.click();
    await expect.element(retry).toBeDisabled();
    pending.resolve(saved);
    await expect.element(screen.getByRole("button", { name: "Set up", exact: true })).toBeVisible();
    await expect.element(retry).not.toBeInTheDocument();
    expect(native.read).toHaveBeenCalledTimes(3);
    expect(native.choose).not.toHaveBeenCalled();
  } finally {
    pending.resolve(saved);
    await screen.unmount();
  }
});
