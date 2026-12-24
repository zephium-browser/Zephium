import { beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { NetworkStateView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  networkStateGet: vi.fn(),
  networkConfigSave: vi.fn(),
  networkConfigReset: vi.fn(),
  networkTestDns: vi.fn(),
  networkTestProxy: vi.fn(),
  appRelaunch: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", () => ({
  commands: native,
}));

vi.mock("$domain/tabs", () => ({
  tabs: {
    activeSpace: () => ({ id: "space-1", name: "Work" }),
  },
}));

import NetworkPage from "../components/sections/NetworkPage.svelte";

function makeState(overrides: Partial<NetworkStateView> = {}): NetworkStateView {
  const baseConfig = {
    dns: {
      mode: "system",
      fallback: "automatic",
      preset_id: null,
      nextdns_profile_id: "",
      custom_url: "",
      resolved_url: null,
    },
    proxy: {
      mode: "system",
      protocol: "http",
      host: "",
      port: 8080,
      bypass_list: "localhost;127.0.0.1;<-loopback>",
      username: "",
      has_password: false,
      remote_dns_over_socks5: false,
      pac_url: "",
    },
  };
  return {
    global: baseConfig,
    active_space_id: "space-1",
    active_space_name: "Work",
    active_space_private: false,
    space_override: null,
    effective: baseConfig,
    pending_restart: false,
    space_pending_restart: false,
    dpapi_available: true,
    presets: [
      {
        id: "cloudflare",
        name: "Cloudflare",
        endpoint: "https://cloudflare-dns.com/dns-query",
        summary: "Fast, no-logging",
        tags: ["Fast", "Privacy"],
        requires_profile_id: false,
      },
      {
        id: "nextdns",
        name: "NextDNS",
        endpoint: "https://dns.nextdns.io/",
        summary: "Custom profile rules",
        tags: ["Privacy", "Adblock"],
        requires_profile_id: true,
      },
    ],
    ...overrides,
  };
}

function savedPresetState(overrides: Partial<NetworkStateView> = {}): NetworkStateView {
  const base = makeState();
  const dns = { ...base.global.dns, mode: "preset", preset_id: "cloudflare" };
  const config = { ...base.global, dns };
  return { ...base, global: config, effective: config, ...overrides };
}

const okDnsResult = {
  ok: true,
  kind: "system_dns",
  provider_label: null,
  latency_ms: 8,
  error_kind: null,
  http_status: null,
};

beforeEach(() => {
  vi.clearAllMocks();
  native.networkStateGet.mockResolvedValue(makeState());
  native.networkConfigSave.mockResolvedValue({
    ok: true,
    error: null,
    state: makeState({ pending_restart: true }),
  });
  native.networkConfigReset.mockResolvedValue({
    ok: true,
    error: null,
    state: makeState(),
  });
  native.networkTestDns.mockResolvedValue(okDnsResult);
  native.networkTestProxy.mockResolvedValue({
    ok: false,
    kind: "proxy",
    provider_label: null,
    latency_ms: null,
    error_kind: "unreachable",
    http_status: null,
  });
  native.appRelaunch.mockResolvedValue(true);
});

describe("NetworkPage", () => {
  it("saves a NextDNS preset, then offers Restart now in the toast and the sticky bar", async () => {
    const screen = await render(NetworkPage);
    await expect.element(screen.getByText(/DNS: System/)).toBeVisible();
    await expect.element(screen.getByRole("button", { name: "Save" })).toBeDisabled();

    await screen.getByRole("radio", { name: "Preset" }).click();
    await expect.element(screen.getByRole("radio", { name: /Cloudflare/ }).first()).toBeVisible();
    await screen.getByRole("radio", { name: /NextDNS/i }).click();
    await screen.getByPlaceholder("abc123").fill("deadbeef");
    await expect.element(screen.getByText("Unsaved changes").first()).toBeVisible();

    await screen.getByRole("button", { name: "Save" }).click();
    await vi.waitFor(() =>
      expect(native.networkConfigSave).toHaveBeenCalledWith(
        expect.objectContaining({
          scope: { kind: "global" },
          dns: expect.objectContaining({
            mode: "preset",
            preset_id: "nextdns",
            nextdns_profile_id: "deadbeef",
          }),
        }),
      ),
    );

    await expect
      .element(screen.getByText("Saved · Restart Zephium to apply new network settings"))
      .toBeVisible();
    const restart = screen.getByRole("button", { name: "Restart now" }).first();
    await expect.element(restart).toBeVisible();
    await restart.click();
    expect(native.appRelaunch).toHaveBeenCalledTimes(1);
  });

  it("shows Saved on the persisted preset and Selected (unsaved) on a new pick", async () => {
    native.networkStateGet.mockResolvedValue(savedPresetState());
    const screen = await render(NetworkPage);

    const summary = screen.getByTestId("dns-summary");
    await expect.element(summary).toHaveTextContent("Cloudflare");
    await expect.element(summary).toHaveTextContent("cloudflare-dns.com");
    await expect.element(summary).toHaveTextContent("Saved");
    await expect
      .element(screen.getByRole("radio", { name: /Cloudflare/ }))
      .toHaveAttribute("aria-checked", "true");

    await screen.getByRole("radio", { name: /NextDNS/i }).click();
    await expect.element(summary).toHaveTextContent("Selected (unsaved)");
    await expect
      .element(screen.getByRole("radio", { name: /NextDNS/i }))
      .toHaveAttribute("aria-checked", "true");
    // The persisted provider keeps a quiet Saved tag while another is previewed.
    await expect
      .element(screen.getByRole("radio", { name: /Cloudflare/ }))
      .toHaveTextContent("Saved");
    await expect
      .element(screen.getByRole("radio", { name: /NextDNS/i }))
      .toHaveTextContent("Selected");
  });

  it("filters the bounded provider list by text and tag", async () => {
    native.networkStateGet.mockResolvedValue(savedPresetState());
    const screen = await render(NetworkPage);

    await screen.getByRole("button", { name: "Adblock" }).click();
    await expect.element(screen.getByRole("radio", { name: /NextDNS/i })).toBeVisible();
    expect(screen.getByRole("radio", { name: /Cloudflare/ }).elements()).toHaveLength(0);

    await screen.getByRole("button", { name: "All" }).click();
    await screen.getByPlaceholder("Filter DNS providers…").fill("zzz-no-such");
    await expect.element(screen.getByText("No providers match.")).toBeVisible();
  });

  it("formats probe results with a space and clear localized copy", async () => {
    const screen = await render(NetworkPage);
    await screen.getByRole("button", { name: /Test DNS/i }).click();
    const ok = screen.getByText("Connected · System DNS is reachable (8 ms)");
    await expect.element(ok).toBeVisible();
    expect(document.body.textContent).not.toContain("example.com(");

    native.networkTestDns.mockResolvedValueOnce({
      ...okDnsResult,
      kind: "doh",
      provider_label: "Cloudflare",
      latency_ms: 0,
    });
    await screen.getByRole("button", { name: /Test DNS/i }).click();
    await expect
      .element(screen.getByText("Connected · Cloudflare responded securely (< 1 ms)"))
      .toBeVisible();

    native.networkTestDns.mockResolvedValueOnce({
      ...okDnsResult,
      kind: "doh",
      ok: false,
      latency_ms: null,
      error_kind: "tls_error",
    });
    await screen.getByRole("button", { name: /Test DNS/i }).click();
    await expect
      .element(screen.getByRole("alert"))
      .toHaveTextContent(/TLS certificate verification failed/);

    await screen.getByRole("button", { name: /Test Proxy/i }).click();
    await expect.element(screen.getByText("Server unreachable")).toBeVisible();
  });

  it("surfaces real save errors until dismissed and never swallows IPC failures", async () => {
    native.networkConfigSave.mockResolvedValueOnce({
      ok: false,
      error: "Invalid DoH URL: must use https://",
      state: null,
    });
    const screen = await render(NetworkPage);
    await screen.getByRole("radio", { name: "Custom" }).click();
    await screen.getByPlaceholder("https://dns.example.com/dns-query").fill("http://bad.example");
    await screen.getByRole("button", { name: "Save" }).click();
    const alert = screen.getByRole("alert");
    await expect.element(alert).toHaveTextContent(/Could not save network settings\./);
    await expect.element(alert).toHaveTextContent(/must use https:\/\//i);
    // Edits survive a failed save.
    await expect.element(screen.getByRole("button", { name: "Save" })).toBeEnabled();

    native.networkConfigSave.mockRejectedValueOnce(new Error("ipc channel closed"));
    await screen.getByRole("button", { name: "Save" }).click();
    await expect.element(screen.getByRole("alert")).toHaveTextContent(/ipc channel closed/);
    await screen.getByRole("button", { name: "Dismiss" }).click();
    expect(screen.getByRole("alert").elements()).toHaveLength(0);
  });

  it("discards edits and uses a distinct message for Reset to defaults", async () => {
    native.networkStateGet.mockResolvedValue(savedPresetState({ pending_restart: false }));
    const screen = await render(NetworkPage);

    await screen.getByRole("radio", { name: /NextDNS/i }).click();
    await screen.getByRole("button", { name: "Discard changes" }).click();
    await expect
      .element(screen.getByRole("radio", { name: /Cloudflare/ }))
      .toHaveAttribute("aria-checked", "true");
    await expect.element(screen.getByRole("button", { name: "Save" })).toBeDisabled();

    await screen.getByRole("button", { name: /Reset to System Default/i }).click();
    await vi.waitFor(() =>
      expect(native.networkConfigReset).toHaveBeenCalledWith({ kind: "global" }),
    );
    await expect
      .element(screen.getByText("Network settings reset to System defaults"))
      .toBeVisible();
    expect(document.body.textContent).not.toContain("Network settings saved");
  });

  it("asks before a scope switch throws unsaved edits away", async () => {
    const screen = await render(NetworkPage);
    await screen.getByRole("radio", { name: "Custom" }).click();
    await screen
      .getByPlaceholder("https://dns.example.com/dns-query")
      .fill("https://dns.example/q");

    await screen.getByRole("radio", { name: /Space: Work/ }).click();
    const guard = screen.getByRole("alertdialog");
    await expect.element(guard).toHaveTextContent(/unsaved changes/i);
    // Still editing the global draft.
    await expect
      .element(screen.getByPlaceholder("https://dns.example.com/dns-query"))
      .toHaveValue("https://dns.example/q");

    await screen.getByRole("button", { name: "Keep editing" }).click();
    expect(screen.getByRole("alertdialog").elements()).toHaveLength(0);

    await screen.getByRole("radio", { name: /Space: Work/ }).click();
    await screen.getByRole("button", { name: "Discard and switch" }).click();
    expect(screen.getByRole("alertdialog").elements()).toHaveLength(0);
    await expect.element(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  });
});
