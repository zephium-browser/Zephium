import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { PrismJobView, PrismSettings } from "$shared/ipc/bindings";
import "$styles/global.css";
import PrismDownloads from "../components/PrismDownloads.svelte";
import PrismDownloadSettings from "../components/PrismDownloadSettings.svelte";
import QualityPicker from "../components/QualityPicker.svelte";
import { prism } from "../lib/prism.svelte";

type Listener = (event: { payload: unknown }) => void;
const native = vi.hoisted(() => ({
  listeners: new Map<string, Listener>(),
  tools: vi.fn(),
  list: vi.fn(),
  save: vi.fn(),
  probe: vi.fn(),
  fallback: vi.fn(),
  check: vi.fn(),
  upstream: vi.fn(),
  update: vi.fn(),
  thumbnail: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    airspaceCuts: () => Promise.resolve(null as never),
    prismToolsStatus: native.tools,
    prismDownloadsList: native.list,
    prismSettingsSave: native.save,
    prismMediaProbe: native.probe,
    prismFallbackDownload: native.fallback,
    prismToolsCheckUpdates: native.check,
    prismUpstreamStatus: native.upstream,
    prismToolUpdate: native.update,
    prismThumbnail: native.thumbnail,
  });
});
vi.mock("$shared/ipc/native-events", () => {
  const event = (name: string) => ({
    listen: (listener: Listener) => {
      native.listeners.set(name, listener);
      return Promise.resolve(() => native.listeners.delete(name));
    },
  });
  return {
    events: {
      prismJobChanged: event("job"),
      prismToolsChanged: event("tools"),
      prismMediaDetected: event("media"),
      prismPickerRequested: event("picker"),
      prismNotice: event("notice"),
    },
  };
});

const tool = (version: string) => ({
  available: true,
  managed: true,
  version,
  latest_version: null,
  update_available: false,
});
const ready = {
  ready: true,
  yt_dlp: tool("2026.11.01"),
  ffmpeg: tool("7.1"),
  ffprobe: tool("7.1"),
};
const settings: PrismSettings = {
  max_connections: 8,
  max_concurrent: 3,
  speed_limit_kib: 0,
  accelerate_browser_downloads: true,
  accelerate_min_mib: 8,
  default_video_quality: "best_mp4_1080p",
  auto_download_on_button_click: true,
  use_space_cookies_for_media: true,
  youtube_space_cookies: false,
  floating_button: true,
  subtitles: false,
  fallback_api_enabled: false,
  fallback_api_base_url: "https://api.neoxr.eu",
  has_fallback_api_key: false,
};
const PROFILE = "01J000000000000000000000SP";
const job = (patch: Partial<PrismJobView>): PrismJobView => ({
  id: "a",
  kind: "file",
  url: "https://example.com/a.bin",
  file_name: "a.bin",
  dir: "C:\\Downloads",
  status: "completed",
  bytes_done: 10,
  total_bytes: 10,
  speed_bps: 0,
  eta_secs: null,
  active_connections: 0,
  segments: [],
  storage_profile: PROFILE,
  media_site: null,
  thumbnail_url: null,
  page_title: null,
  format_preset: null,
  error: null,
  error_detail: null,
  via_fallback: false,
  created_at: 1,
  ...patch,
});
const listed = (patch: { jobs?: PrismJobView[]; settings?: PrismSettings } = {}) => ({
  space_id: "01J000000000000000000000S1",
  space_name: "Work",
  storage_profile: PROFILE,
  settings: patch.settings ?? settings,
  jobs: patch.jobs ?? [],
  folder: "C:\\Downloads",
});

beforeEach(() => {
  native.list.mockResolvedValue(listed());
  native.tools.mockResolvedValue(ready);
  native.thumbnail.mockResolvedValue(null);
  prism.init();
});

afterEach(() => {
  prism.closePicker();
  prism.dismissNotice();
  prism.dispose();
  native.listeners.clear();
  vi.clearAllMocks();
});

test("the speed card shows the Space's total speed, its limit and its peak", async () => {
  native.list.mockResolvedValue(
    listed({
      jobs: [
        job({ id: "1", status: "downloading", speed_bps: 3 * 1024 * 1024, total_bytes: 100 }),
        job({ id: "2", status: "downloading", speed_bps: 1024 * 1024, total_bytes: 100 }),
      ],
    }),
  );
  render(PrismDownloads, { profile: PROFILE });
  const card = page.getByRole("region", { name: "Total speed" });
  await expect.element(card).toBeVisible();
  await expect.element(card).toHaveTextContent(/4(\.0)? MB/);
  await expect.element(card).toHaveTextContent("MB/s");
  await expect.element(card).toHaveTextContent("Limit");
  await expect.element(card).toHaveTextContent("Off");
  await expect.element(card).toHaveTextContent("Peak");
  // Solid, never see-through: the card paints its own surface.
  const surface = getComputedStyle(card.element()).backgroundColor;
  expect(surface).not.toBe("rgba(0, 0, 0, 0)");
});

test("rows carry their platform's pill and the fallback's own badge", async () => {
  native.list.mockResolvedValue(
    listed({
      jobs: [
        job({ id: "y", media_site: "youtube", page_title: "A YouTube video", created_at: 2 }),
        job({ id: "t", media_site: "tiktok", page_title: "A TikTok post", via_fallback: true }),
      ],
    }),
  );
  const screen = await render(PrismDownloads, { profile: PROFILE });
  await expect.element(page.getByText("A TikTok post")).toBeVisible();
  const pills = [...screen.container.querySelectorAll<HTMLElement>(".site")];
  expect(pills.map((pill) => pill.dataset.site)).toEqual(["youtube", "tiktok", "fallback"]);
  await expect.element(page.getByText("Fallback API")).toBeVisible();
});

test("a finished video whose thumbnail cannot be fetched keeps its glyph, never a blank tile", async () => {
  native.thumbnail.mockResolvedValue(null);
  native.list.mockResolvedValue(
    listed({
      jobs: [
        job({
          id: "ig",
          kind: "media",
          media_site: "instagram",
          page_title: "Video by eniimoo_",
          file_name: "Video by eniimoo_.mp4",
          thumbnail_url: "https://scontent.cdninstagram.com/v/t51/expired.jpg",
        }),
      ],
    }),
  );
  const screen = await render(PrismDownloads, { profile: PROFILE });
  await expect.element(page.getByText("Video by eniimoo_")).toBeVisible();
  await vi.waitFor(() => expect(native.thumbnail).toHaveBeenCalled());
  const tile = screen.container.querySelector<HTMLElement>(".tile")!;
  await vi.waitFor(() => expect(tile.querySelector("svg")).not.toBeNull());
  expect(tile.querySelector("img")).toBeNull();
});

test("a fetched thumbnail replaces the glyph", async () => {
  native.thumbnail.mockResolvedValue("data:image/png;base64,iVBORw0KGgo=");
  native.list.mockResolvedValue(
    listed({
      jobs: [
        job({
          id: "yt",
          kind: "media",
          media_site: "youtube",
          page_title: "A YouTube video",
          thumbnail_url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
        }),
      ],
    }),
  );
  const screen = await render(PrismDownloads, { profile: PROFILE });
  await expect.element(page.getByText("A YouTube video")).toBeVisible();
  const tile = screen.container.querySelector<HTMLElement>(".tile")!;
  await vi.waitFor(() => expect(tile.querySelector("img")).not.toBeNull());
  expect(tile.querySelector("svg")).toBeNull();
});

test("Download settings opens Settings → Downloads", async () => {
  const openSettings = vi.fn();
  render(PrismDownloads, { profile: PROFILE, openSettings });
  await userEvent.click(page.getByRole("button", { name: "Download settings" }));
  expect(openSettings).toHaveBeenCalledOnce();
});

test("a refused TikTok read offers the fallback API, which queues the post", async () => {
  await prism.load();
  native.probe.mockResolvedValue({
    kind: "refused",
    reason: "failed",
    detail: "HTTP Error 403: Forbidden",
    fallback_available: true,
  });
  native.fallback.mockResolvedValue({
    kind: "started",
    job: job({ id: "f", media_site: "tiktok", via_fallback: true, status: "queued" }),
  });
  render(QualityPicker);
  prism.openPicker(
    {
      url: "https://www.tiktok.com/@a/video/7350000000000000123",
      site: "tiktok",
      title: "A post",
      thumbnail_url: null,
    },
    null,
  );
  await userEvent.click(page.getByRole("button", { name: "Try via fallback API" }));
  expect(native.fallback).toHaveBeenCalledWith({
    space_id: "01J000000000000000000000S1",
    url: "https://www.tiktok.com/@a/video/7350000000000000123",
    title: "A post",
  });
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});

test("without a key the picker never offers the fallback", async () => {
  await prism.load();
  native.probe.mockResolvedValue({
    kind: "refused",
    reason: "failed",
    detail: "HTTP Error 403: Forbidden",
    fallback_available: false,
  });
  render(QualityPicker);
  prism.openPicker(
    { url: "https://www.tiktok.com/@a/video/1", site: "tiktok", title: null, thumbnail_url: null },
    null,
  );
  await expect.element(page.getByRole("alert")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Try via fallback API" }))
    .not.toBeInTheDocument();
});

test("the download settings show their four cards", async () => {
  render(PrismDownloadSettings, { profile: PROFILE });
  for (const title of [
    "Prism engine & speed",
    "In-page video & social",
    "Tools & engine updates",
    "Fallback REST API",
  ])
    await expect.element(page.getByRole("heading", { name: title })).toBeVisible();
});

test("the fallback key is only ever sent, and the switch waits for one", async () => {
  native.save.mockResolvedValue({ ...settings, has_fallback_api_key: true });
  render(PrismDownloadSettings, { profile: PROFILE });
  const toggle = page.getByRole("switch", { name: "Use the fallback API" });
  await expect.element(toggle).toBeDisabled();
  await userEvent.fill(page.getByLabelText("API key"), "  test-key  ");
  await userEvent.click(page.getByRole("button", { name: "Save key" }));
  expect(native.save).toHaveBeenCalledWith(
    "01J000000000000000000000S1",
    expect.objectContaining({ has_fallback_api_key: false }),
    "test-key",
    true,
  );
  await expect.element(page.getByText("Key saved")).toBeVisible();
  await expect.element(page.getByLabelText("API key")).toHaveValue("");
  await expect.element(toggle).toBeEnabled();
});

test("checking for updates names the newer yt-dlp and Prism releases", async () => {
  native.check.mockResolvedValue({
    ...ready,
    yt_dlp: { ...ready.yt_dlp, latest_version: "2026.12.20", update_available: true },
  });
  native.upstream.mockResolvedValue({
    pinned_version: "1.4.1",
    pinned_commit: "8de30b32",
    latest_version: "v1.4.2",
    update_available: true,
    release_notes_url: "https://github.com/FortoGraphy/prism-download-manager/releases/tag/v1.4.2",
    sync_command: "cargo xtask sync-prism v1.4.2",
  });
  render(PrismDownloadSettings, { profile: PROFILE });
  await userEvent.click(page.getByRole("button", { name: "Check for updates" }));
  native.listeners.get("tools")?.({
    payload: {
      status: {
        ...ready,
        yt_dlp: { ...ready.yt_dlp, latest_version: "2026.12.20", update_available: true },
      },
      progress: null,
      installing: false,
      failed: false,
    },
  });
  await expect.element(page.getByText("2026.11.01 · 2026.12.20 is out")).toBeVisible();
  await expect.element(page.getByText("1.4.1 (8de30b32) · v1.4.2 is out")).toBeVisible();
  await expect.element(page.getByRole("link", { name: "Release notes" })).toBeVisible();
  native.update.mockResolvedValue(true);
  await userEvent.click(page.getByRole("button", { name: "Update" }).first());
  expect(native.update).toHaveBeenCalledWith("yt_dlp");
});
