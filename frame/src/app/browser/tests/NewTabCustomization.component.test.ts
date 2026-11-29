import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { createRawSnippet } from "svelte";
import "$styles/global.css";
import { preferences } from "$domain/preferences";
import { retryImage, newTabImage } from "$session/newtab-background.svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { resourceTestServer } from "$shared/testing/resources/server";
import type { MediaImportV1_Deserialize } from "$shared/ipc/bindings";
import { loadNewTab } from "$features/newtab";
import { loadSettings, handleNativeSection } from "$features/settings";

async function settingsScreen() {
  const { default: Settings } = await loadSettings();
  handleNativeSection("settings.section.newtab");
  return render(Settings);
}

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  newTabSave: null as Promise<void> | null,
  profile: "00000000000000000000000901",
  import: vi.fn(),
  media: vi.fn(),
  decode: vi.fn(),
  blocked: vi.fn(),
  time: vi.fn(),
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/tabs", () => ({
  tabs: {
    profile: () => ({ id: native.profile, kind: "default", name: "Alex" }),
    homeOn: () => false,
  },
}));
vi.mock("$shared/sky/picture", async (original) => {
  const real = await original<typeof import("$shared/sky/picture")>();
  return {
    ...real,
    loadPicture: (scene: import("$shared/sky").Scene) => {
      native.decode(scene);
      return real.loadPicture(scene);
    },
  };
});
vi.mock("$domain/resources", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  mediaUrl: native.media,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => native.settings[key] ?? null,
    settingSet: async (key, value) => {
      if (key === "tabs.new-page") await native.newTabSave;
      native.settings[key] = value;
      emitNativeEvent("uiCommand", `preference.${key}=${value}`);
      return { accepted: true, operation_id: null };
    },
    mediaImport: native.import,
    blockerStats: native.blocked,
    timeCall: native.time,
    resourceCall: (...args) => resourceTestServer(native.profile).call(...args),
  });
});
const digest = "a".repeat(64);
function imported(kind: "image" | "pdf" = "image"): MediaImportV1_Deserialize {
  return {
    kind: "imported",
    record: {
      id: "00000000000000000000000902",
      revision: "1",
      created_at: "1",
      updated_at: "1",
      trashed: false,
      draft: {
        related: [],
        title: "My image",
        pinned: false,
        content: {
          kind: "media",
          asset: {
            version: 1,
            kind,
            mime: kind === "image" ? "image/png" : "application/pdf",
            bytes: 100,
            digest,
            name: "image.png",
            origin: { kind: "imported" },
            width: 1600,
            height: 900,
          },
        },
      },
    },
  };
}
beforeEach(async () => {
  native.settings = {};
  native.newTabSave = null;
  native.profile = "00000000000000000000000901";
  native.import.mockReset().mockResolvedValue({ status: "ok", data: imported() });
  native.media.mockReset().mockReturnValue("/src/shared/sky/assets/sky-day.avif");
  native.decode.mockClear();
  native.blocked
    .mockReset()
    .mockResolvedValue({ status: "ok", data: { today: 0, last7Days: 0, days: [] } });
  native.time.mockReset().mockResolvedValue({ kind: "focus_days", days: [] });
  retryImage();
  await page.viewport(1280, 1000);
});
afterEach(() => {
  preferences.dispose();
  retryImage();
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
});
async function tab() {
  const { default: NewTab } = await loadNewTab();
  const screen = await render(NewTab, {
    search: createRawSnippet(() => ({ render: () => '<input aria-label="Search" />' })),
    oncustomize: () => {},
  });
  screen.container.style.cssText = "inline-size:1200px;block-size:800px";
  return screen;
}
async function chooseImage(screen: Awaited<ReturnType<typeof settingsScreen>>) {
  await screen.getByRole("button", { name: "Background", exact: true }).click();
  await page.getByRole("option", { name: "Your own image", exact: true }).click();
}

test("defaults do no image work, and every figure and wordmark updates live and resets", async () => {
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  await expect.poll(() => ntp.container.querySelectorAll(".figure").length).toBe(3);
  expect(ntp.container.querySelector(".mark")).not.toBeNull();
  expect(native.media).not.toHaveBeenCalled();
  expect(ntp.container.querySelector("img")).toBeNull();
  const settingsSwitch = (name: string) => settings.getByRole("switch", { name, exact: true });
  await settingsSwitch("Wordmark").click();
  await expect.poll(() => ntp.container.querySelector(".mark")).toBeNull();
  for (const [index, label] of [
    "Ads & trackers blocked",
    "Focused",
    "Show what's due on Tasks",
  ].entries()) {
    await settingsSwitch(label).click();
    await expect.poll(() => ntp.container.querySelectorAll(".figure").length).toBe(2 - index);
  }
  await expect.poll(() => ntp.container.querySelector(".figures")).toBeNull();
  await preferences.set("ui.newtab-greeting", "true");
  await preferences.set("ui.newtab-name", "true");
  await preferences.set("ui.newtab-clock-format", "24h");
  await preferences.set("ui.newtab-clock", "false");
  await preferences.set("search.engine", "google");
  await settings.getByRole("button", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => ntp.container.querySelectorAll(".figure").length).toBe(3);
  expect(ntp.container.querySelector(".mark")).not.toBeNull();
  expect(preferences.value("ui.newtab-greeting")).toBe("false");
  expect(preferences.value("ui.newtab-name")).toBe("false");
  expect(preferences.value("ui.newtab-clock")).toBe("true");
  expect(preferences.value("ui.newtab-clock-format")).toBe("system");
  expect(preferences.value("search.engine")).toBe("google");
});

test("Settings chooses between Home and the classic new tab, offers a plain ground, and resets both", async () => {
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  await settings.getByRole("button", { name: "New tabs open to", exact: true }).click();
  await expect.element(page.getByRole("option", { name: "Home", exact: true })).toBeVisible();
  await page.getByRole("option", { name: "Classic new tab", exact: true }).click();
  await expect.poll(() => native.settings["home.mode"]).toBe("classic");
  await settings.getByRole("button", { name: "Background", exact: true }).click();
  await page.getByRole("option", { name: "Plain", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector(".newtab.plain")).not.toBeNull();
  expect(ntp.container.querySelector(".sky")).toBeNull();
  expect(native.media).not.toHaveBeenCalled();
  await settings.getByRole("button", { name: "Background", exact: true }).click();
  await page.getByRole("option", { name: "Zephium sky", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector(".sky")).not.toBeNull();
  await settings.getByRole("button", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => preferences.value("home.mode")).toBe("home");
  expect(preferences.value("ui.newtab-background")).toBe("plain");
  await expect.poll(() => ntp.container.querySelector(".newtab.plain")).not.toBeNull();
  expect(ntp.container.querySelector(".sky")).toBeNull();
});

test("a custom background uses one sized local image, no sky decode or frost, and dims live", async () => {
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  await expect.poll(() => ntp.container.querySelector("img")?.naturalWidth ?? 0).toBeGreaterThan(0);
  expect(native.decode).not.toHaveBeenCalled();
  expect(native.media).toHaveBeenCalledTimes(1);
  expect(native.media.mock.calls[0]).toEqual([native.profile, digest, 2400]);
  expect(ntp.container.querySelector(".sky")).toBeNull();
  expect(
    ntp.container.querySelector<HTMLElement>(".newtab")!.style.getPropertyValue("--sky-frost"),
  ).toBe("");
  const image = ntp.container.querySelector("img")!;
  expect(getComputedStyle(image).objectFit).toBe("cover");
  expect(image.decoding).toBe("async");
  await settings.getByRole("switch", { name: "Dim", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector(".dim")).not.toBeNull();
  expect(ntp.container.querySelector("img")).toBe(image);
  expect(native.media).toHaveBeenCalledTimes(1);
  await settings.getByRole("button", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector(".newtab.plain")).not.toBeNull();
  expect(ntp.container.querySelector("img")).toBeNull();
  expect(preferences.value("ui.newtab-image")).toBe("");
  expect(preferences.value("ui.newtab-dim")).toBe("false");
});

test.each(["light", "dark"])(
  "custom-image figures follow the native material in %s",
  async (theme) => {
    native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
    document.documentElement.dataset.theme = theme;
    await preferences.init();
    const ntp = await tab();
    await expect
      .poll(() => ntp.container.querySelector("img")?.naturalWidth ?? 0)
      .toBeGreaterThan(0);
    const figures = [...ntp.container.querySelectorAll<HTMLElement>(".figure")];
    expect(figures).toHaveLength(3);
    const paint = document.createElement("canvas").getContext("2d")!;
    for (const material of [
      null,
      "none",
      "vibrancy",
      "liquid_glass",
      "acrylic",
      "mica",
      "mica_alt",
    ]) {
      if (material === null) delete document.documentElement.dataset.material;
      else document.documentElement.dataset.material = material;
      const translucent = material !== null && material !== "none";
      for (const figure of figures) {
        const style = getComputedStyle(figure);
        expect(style.backdropFilter, material ?? "bootstrap").toBe("none");
        const alpha = () => {
          paint.clearRect(0, 0, 1, 1);
          paint.fillStyle = getComputedStyle(figure).backgroundColor;
          paint.fillRect(0, 0, 1, 1);
          return paint.getImageData(0, 0, 1, 1).data[3]!;
        };
        if (translucent) {
          await expect.poll(alpha).toBeLessThan(255);
          expect(alpha()).toBeGreaterThan(0);
        } else await expect.poll(alpha).toBe(255);
        expect(style.transitionProperty).not.toContain("backdrop-filter");
      }
    }
    document.documentElement.dataset.material = "liquid_glass";
    const button = ntp.container.querySelector<HTMLButtonElement>("button.figure")!;
    // WebKit's Tab skips buttons by default, so focus it as the keyboard would.
    button.focus({ focusVisible: true } as FocusOptions);
    expect(document.activeElement).toBe(button);
    expect(button.matches(":focus-visible")).toBe(true);
    expect(getComputedStyle(button).outlineStyle).toBe("solid");
    await page.elementLocator(ntp.container).screenshot({
      path: `../../../../../target/newtab/custom-figures-${theme}.png`,
    });
    await preferences.set("ui.newtab-background", "sky");
    await expect.poll(() => ntp.container.querySelector(".sky")).not.toBeNull();
    for (const figure of figures) expect(getComputedStyle(figure).backdropFilter).toBe("none");
  },
);

test.each(["light", "dark"])(
  "custom-image figures stay readable on extreme wallpaper in %s",
  async (theme) => {
    native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
    const wallpaper = theme === "dark" ? [255, 255, 255] : [0, 0, 0];
    native.media.mockReturnValue(
      `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900"><rect width="1600" height="900" fill="${theme === "dark" ? "white" : "black"}"/></svg>`)}`,
    );
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.material = "liquid_glass";
    await preferences.init();
    const ntp = await tab();
    await expect
      .poll(() => ntp.container.querySelector("img")?.naturalWidth ?? 0)
      .toBeGreaterThan(0);
    const paint = document.createElement("canvas").getContext("2d")!;
    const rgba = (color: string) => {
      paint.clearRect(0, 0, 1, 1);
      paint.fillStyle = color;
      paint.fillRect(0, 0, 1, 1);
      return [...paint.getImageData(0, 0, 1, 1).data];
    };
    const over = (front: number[], back: number[]) => {
      const alpha = front[3]! / 255;
      return front
        .slice(0, 3)
        .map((channel, index) => channel * alpha + back[index]! * (1 - alpha));
    };
    const luminance = (rgb: number[]) => {
      const linear = rgb.map((channel) => {
        const value = channel / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
      });
      return linear[0]! * 0.2126 + linear[1]! * 0.7152 + linear[2]! * 0.0722;
    };
    const figures = [...ntp.container.querySelectorAll<HTMLElement>(".figure")];
    expect(figures).toHaveLength(3);
    for (const figure of figures) {
      for (const text of figure.querySelectorAll<HTMLElement>(".name, .value, .foot")) {
        await expect
          .poll(() => {
            const background = over(rgba(getComputedStyle(figure).backgroundColor), wallpaper);
            const foreground = over(rgba(getComputedStyle(text).color), background);
            const first = luminance(background);
            const second = luminance(foreground);
            return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
          })
          .toBeGreaterThanOrEqual(4.5);
      }
    }
  },
);

test("native image import commits only the admitted digest, and cancellation keeps the sky", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  native.import.mockResolvedValueOnce({ status: "ok", data: { kind: "cancelled" } });
  await chooseImage(settings);
  await expect.poll(() => native.import.mock.calls.length).toBe(1);
  expect(preferences.value("ui.newtab-background")).toBe("sky");
  expect(preferences.value("ui.newtab-image")).toBe("");
  await chooseImage(settings);
  await expect.poll(() => preferences.value("ui.newtab-background")).toBe("image");
  expect(native.import).toHaveBeenLastCalledWith(native.profile);
  expect(preferences.value("ui.newtab-image")).toBe(digest);
});

test("a refused wallpaper save can be retried when another preference write finishes", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  let finishImport!: () => void;
  native.import.mockReturnValueOnce(
    new Promise((resolve) => {
      finishImport = () => resolve({ status: "ok", data: imported() });
    }),
  );
  await chooseImage(settings);

  let finishSave!: () => void;
  native.newTabSave = new Promise((resolve) => (finishSave = resolve));
  const saving = preferences.set("tabs.new-page", "https://example.com/");
  try {
    expect(preferences.saving()).toBe(true);
    finishImport();
    await expect
      .poll(() => settings.container.querySelector(".failure")?.textContent, { timeout: 2000 })
      .toBe("This change could not be verified. Try again.");
    expect(preferences.saving()).toBe(true);
    expect(preferences.value("ui.newtab-background")).toBe("sky");
    expect(preferences.value("ui.newtab-image")).toBe("");
  } finally {
    finishSave();
    await saving;
  }

  await chooseImage(settings);
  await expect.poll(() => preferences.value("ui.newtab-background")).toBe("image");
  expect(preferences.value("ui.newtab-image")).toBe(digest);
  expect(settings.container.querySelector(".failure")).toBeNull();
});

test("non-images and failed imports keep the choice, and switching profile during the picker cannot apply it", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  native.import.mockResolvedValueOnce({ status: "ok", data: imported("pdf") });
  await chooseImage(settings);
  await expect.element(settings.getByRole("alert")).toBeVisible();
  expect(preferences.value("ui.newtab-image")).toBe("");
  native.import.mockRejectedValueOnce(new Error("unavailable"));
  await chooseImage(settings);
  await expect.element(settings.getByRole("alert")).toBeVisible();
  expect(preferences.value("ui.newtab-background")).toBe("sky");
  native.import.mockImplementationOnce(async () => {
    native.profile = "00000000000000000000000903";
    return { status: "ok", data: imported() };
  });
  await chooseImage(settings);
  await expect.poll(() => native.import.mock.calls.length).toBe(3);
  expect(preferences.value("ui.newtab-image")).toBe("");
});

test("a missing or broken image silently restores the sky, including its material eligibility", async () => {
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  native.media.mockReturnValue("/missing-newtab-image.png");
  await preferences.init();
  const ntp = await tab();
  await expect.poll(() => ntp.container.querySelector(".sky")).not.toBeNull();
  expect(newTabImage()).toBeNull();
  expect(ntp.container.querySelector("[role=alert]")).toBeNull();
  expect(ntp.container.querySelector("img")).toBeNull();
  await expect.poll(() => ntp.container.querySelector(".sky canvas")).not.toBeNull();
});

test("settings follow the existing dark and light surfaces", async () => {
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  await preferences.init();
  const settings = await settingsScreen();
  settings.container.style.cssText =
    "inline-size:760px;padding:24px;background:var(--color-canvas)";
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await page
      .elementLocator(settings.container)
      .screenshot({ path: `../../../../../target/newtab/customization-${theme}.png` });
  }
});

test("a later new tab shows its printed sky as it first appears", async () => {
  await preferences.init();
  const first = await tab();
  await expect
    .poll(() => first.container.querySelector<HTMLElement>(".newtab")!.dataset.ready)
    .toBe("true");
  first.unmount();

  const next = await tab();
  expect(next.container.querySelector<HTMLElement>(".newtab")!.dataset.ready).toBe("true");
  await expect.poll(() => next.container.querySelector(".sky canvas")).not.toBeNull();
});
