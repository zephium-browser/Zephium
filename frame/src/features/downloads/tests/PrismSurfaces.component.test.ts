import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { MediaProbeView, PrismJobView, PrismSettings } from "$shared/ipc/bindings";
import "$styles/global.css";
import QualityPicker from "../components/QualityPicker.svelte";
import PrismDownloads from "../components/PrismDownloads.svelte";
import PrismChrome from "../components/PrismChrome.svelte";
import { prism } from "../lib/prism.svelte";

type Listener = (event: { payload: unknown }) => void;
const native = vi.hoisted(() => ({
  listeners: new Map<string, Listener>(),
  tools: vi.fn(),
  install: vi.fn(),
  probe: vi.fn(),
  download: vi.fn(),
  list: vi.fn(),
  action: vi.fn(),
  bulk: vi.fn(),
  start: vi.fn(),
  quick: vi.fn(),
  save: vi.fn(),
  thumbnail: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    airspaceCuts: () => Promise.resolve(null as never),
    prismToolsStatus: native.tools,
    prismToolsInstallOrUpdate: native.install,
    prismMediaProbe: native.probe,
    prismMediaDownload: native.download,
    prismDownloadsList: native.list,
    prismDownloadAction: native.action,
    prismDownloadsBulk: native.bulk,
    prismDownloadStart: native.start,
    prismMediaQuickDownload: native.quick,
    prismSettingsSave: native.save,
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

const ready = {
  ready: true,
  yt_dlp: { available: true, managed: true, version: "2026.11.01" },
  ffmpeg: { available: true, managed: true, version: "7.1" },
  ffprobe: { available: true, managed: true, version: "7.1" },
};
const missing = {
  ...ready,
  ready: false,
  yt_dlp: { available: false, managed: true, version: null },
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
};
const probe: MediaProbeView = {
  url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
  title: "A very good video",
  site: "youtube",
  uploader: "Channel",
  duration_secs: 212,
  thumbnail_url: null,
  has_subtitles: true,
  choices: [
    {
      id: "137",
      audio: false,
      label: "1080p",
      detail: "",
      height: 1080,
      est_bytes: 52_428_800,
      container: "mp4",
    },
  ],
};
const job = (patch: Partial<PrismJobView>): PrismJobView => ({
  id: "01J0000000000000000000000A",
  kind: "file",
  url: "https://example.com/setup.exe",
  file_name: "setup.exe",
  dir: "C:\\Downloads",
  status: "downloading",
  bytes_done: 50,
  total_bytes: 200,
  speed_bps: 1024,
  eta_secs: 12,
  active_connections: 4,
  segments: [
    { start: 0, end: 100, pos: 40, status: "active" },
    { start: 100, end: 200, pos: 110, status: "active" },
  ],
  storage_profile: "01J000000000000000000000SP",
  media_site: null,
  thumbnail_url: null,
  page_title: null,
  format_preset: null,
  error: null,
  error_detail: null,
  created_at: 2,
  ...patch,
});

const media = {
  url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
  site: "youtube" as const,
  title: "A very good video",
  thumbnail_url: null,
};

beforeEach(() => {
  native.list.mockResolvedValue({
    space_id: "01J000000000000000000000S1",
    space_name: "Work",
    storage_profile: "01J000000000000000000000SP",
    settings,
    jobs: [],
    folder: "C:\\Users\\me\\Downloads",
  });
  native.tools.mockResolvedValue(ready);
  native.probe.mockResolvedValue({ kind: "found", probe });
  native.install.mockResolvedValue(true);
  native.action.mockResolvedValue(true);
  native.bulk.mockResolvedValue(true);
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

test("the picker reads qualities and downloads the chosen preset", async () => {
  await prism.load();
  native.download.mockResolvedValue({ kind: "started", job: job({ kind: "media" }) });
  render(QualityPicker);
  prism.openPicker(media, "tab-1");
  await expect.element(page.getByRole("dialog", { name: "Download video" })).toBeVisible();
  await expect.element(page.getByText(/^~\d/).first()).toBeVisible();
  expect(native.probe).toHaveBeenCalledWith({
    space_id: null,
    tab_id: "tab-1",
    url: media.url,
    // Public YouTube videos read best signed out.
    use_space_cookies: false,
  });
  await userEvent.click(page.getByRole("radio", { name: "MP4, 720p" }));
  await userEvent.click(page.getByRole("button", { name: "Download", exact: true }));
  expect(native.download).toHaveBeenCalledWith(
    expect.objectContaining({ url: media.url, preset: "mp4_720p", make_default: false }),
  );
  await expect
    .element(page.getByRole("dialog", { name: "Download video" }))
    .not.toBeInTheDocument();
});

test("the picker offers audio presets and the default option", async () => {
  await prism.load();
  native.download.mockResolvedValue({ kind: "started", job: job({ kind: "media" }) });
  render(QualityPicker);
  prism.openPicker(media, null);
  await userEvent.click(page.getByRole("radio", { name: "Audio" }));
  await expect.element(page.getByRole("radio", { name: "MP3, 320 kbps" })).toBeChecked();
  await userEvent.click(page.getByRole("checkbox", { name: "Use for one-click Download" }));
  await userEvent.click(page.getByRole("button", { name: "Download", exact: true }));
  expect(native.download).toHaveBeenCalledWith(
    expect.objectContaining({ preset: "mp3_320k", make_default: true }),
  );
});

test("missing tools show the install banner and reading continues once installed", async () => {
  native.tools.mockResolvedValue(missing);
  await prism.load();
  render(QualityPicker);
  prism.openPicker(media, null);
  await userEvent.click(page.getByRole("button", { name: "Install media tools" }));
  expect(native.install).toHaveBeenCalledOnce();
  expect(native.probe).not.toHaveBeenCalled();
  native.listeners.get("tools")?.({
    payload: { status: ready, progress: null, installing: false, failed: false },
  });
  await expect.poll(() => native.probe.mock.calls.length).toBe(1);
  await expect.element(page.getByText("Install media tools")).not.toBeInTheDocument();
});

test("a protected video is refused with a reason", async () => {
  native.probe.mockResolvedValue({ kind: "refused", reason: "drm" });
  await prism.load();
  render(QualityPicker);
  prism.openPicker(media, null);
  await expect.element(page.getByRole("alert")).toHaveTextContent("protected");
  await expect.element(page.getByRole("button", { name: "Download", exact: true })).toBeDisabled();
});

test("the manager lists the Space's jobs with counts, filters and actions", async () => {
  native.list.mockResolvedValue({
    space_id: "01J000000000000000000000S1",
    space_name: "Work",
    storage_profile: "01J000000000000000000000SP",
    settings,
    folder: null,
    jobs: [
      job({}),
      job({
        id: "b",
        kind: "media",
        status: "completed",
        file_name: "clip.mp4",
        page_title: "Clip",
        media_site: "youtube",
        segments: [],
      }),
      job({ id: "c", status: "failed", error: "network", file_name: "big.iso", segments: [] }),
    ],
  });
  render(PrismDownloads, { profile: "01J000000000000000000000SP" });
  await expect.element(page.getByText("Downloads in Work")).toBeVisible();
  await expect.element(page.getByRole("radio", { name: "All 3" })).toBeVisible();
  await expect
    .element(page.getByRole("progressbar", { name: "Connections of setup.exe" }))
    .toBeVisible();

  await userEvent.click(page.getByRole("button", { name: "Pause setup.exe" }));
  expect(native.action).toHaveBeenCalledWith({
    space_id: "01J000000000000000000000S1",
    id: "01J0000000000000000000000A",
    action: "pause",
  });
  await userEvent.click(page.getByRole("button", { name: "Retry big.iso" }));
  expect(native.action).toHaveBeenLastCalledWith(
    expect.objectContaining({ id: "c", action: "resume" }),
  );

  await userEvent.click(page.getByRole("radio", { name: "Videos & audio 1" }));
  await expect.element(page.getByText("Clip")).toBeVisible();
  await expect.element(page.getByText("setup.exe")).not.toBeInTheDocument();

  await userEvent.click(page.getByRole("button", { name: "Pause all" }));
  expect(native.bulk).toHaveBeenCalledWith("01J000000000000000000000S1", "pause_all");
});

test("the manager starts a pasted file link, and a video link one-click", async () => {
  native.start.mockResolvedValue({ kind: "started", job: job({ id: "n" }) });
  native.quick.mockResolvedValue({ kind: "needs_tools" });
  render(PrismDownloads, { profile: "01J000000000000000000000SP" });
  const field = page.getByRole("textbox", { name: "Link to download" });
  await userEvent.fill(field, "https://example.com/big.zip");
  await userEvent.click(page.getByRole("button", { name: "Download", exact: true }));
  expect(native.start).toHaveBeenCalledWith({
    space_id: "01J000000000000000000000S1",
    url: "https://example.com/big.zip",
  });
  await userEvent.fill(field, "https://youtu.be/dQw4w9WgXcQ");
  await userEvent.click(page.getByRole("button", { name: "Download", exact: true }));
  expect(native.quick).toHaveBeenCalledWith(
    expect.objectContaining({ url: "https://youtu.be/dQw4w9WgXcQ" }),
  );
});

test("job events of another Space never enter this Space's list", async () => {
  render(PrismDownloads, { profile: "01J000000000000000000000SP" });
  await expect.element(page.getByText("Downloads in Work")).toBeVisible();
  native.listeners.get("job")?.({
    payload: {
      job: job({ id: "x", file_name: "other.zip", storage_profile: "01J00000000000000000OTHER0" }),
    },
  });
  native.listeners.get("job")?.({
    payload: { job: job({ id: "y", file_name: "mine.zip" }) },
  });
  await expect.element(page.getByText("mine.zip")).toBeVisible();
  await expect.element(page.getByText("other.zip")).not.toBeInTheDocument();
});

const PIXEL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

test("the picker shows the thumbnail fetched natively, never the remote address", async () => {
  native.thumbnail.mockResolvedValue(PIXEL);
  native.probe.mockResolvedValue({
    kind: "found",
    probe: { ...probe, thumbnail_url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg" },
  });
  await prism.load();
  render(QualityPicker);
  prism.openPicker(media, "tab-1");
  await expect
    .poll(() => document.querySelector(".quality-picker img")?.getAttribute("src"))
    .toBe(PIXEL);
  expect(native.thumbnail).toHaveBeenCalledWith({
    space_id: "01J000000000000000000000S1",
    url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
  });
  expect(document.querySelector('img[src^="https:"]')).toBeNull();
});

test("Instagram, TikTok and Facebook read with the Space's sign-in by default", async () => {
  await prism.load();
  render(QualityPicker);
  for (const site of ["instagram", "tiktok", "facebook"] as const) {
    native.probe.mockClear();
    const url = `https://www.${site}.com/p/abc${site}`;
    prism.openPicker({ url, site, title: null, thumbnail_url: null }, "tab-2");
    await expect.poll(() => native.probe.mock.calls.length).toBe(1);
    expect(native.probe).toHaveBeenCalledWith(
      expect.objectContaining({ url, use_space_cookies: true }),
    );
    prism.closePicker();
  }
});

test("a failed read says what the video tool said and can be tried again", async () => {
  native.probe.mockResolvedValue({
    kind: "refused",
    reason: "failed",
    detail: "[youtube] dQw4w9WgXcQ: Requested format is not available",
  });
  await prism.load();
  render(QualityPicker);
  prism.openPicker(media, null);
  const alert = page.getByRole("alert");
  await expect.element(alert).toHaveTextContent("Requested format is not available");
  await expect.element(page.getByText("Reading available qualities")).not.toBeInTheDocument();
  native.probe.mockResolvedValue({ kind: "found", probe });
  await userEvent.click(page.getByRole("button", { name: "Try again" }));
  await expect.poll(() => native.probe.mock.calls.length).toBe(2);
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
});

test("a failed job shows the tool's reason on the Downloads page", async () => {
  native.list.mockResolvedValue({
    space_id: "01J000000000000000000000S1",
    space_name: "Work",
    storage_profile: "01J000000000000000000000SP",
    settings,
    folder: null,
    jobs: [
      job({
        id: "f",
        kind: "media",
        status: "failed",
        error: "tool_failed",
        error_detail: "HTTP Error 403: Forbidden",
        file_name: "clip.mp4",
        segments: [],
      }),
    ],
  });
  render(PrismDownloads, { profile: "01J000000000000000000000SP" });
  await expect.element(page.getByText("Video tool: HTTP Error 403: Forbidden")).toBeVisible();
});

test("the start notice's Open Downloads hands over to the Downloads page", async () => {
  const onopen = vi.fn();
  render(PrismChrome, { onopen });
  native.listeners.get("notice")?.({
    payload: { kind: "media_started", site: "youtube", title: "Clip", job_id: "j" },
  });
  await userEvent.click(page.getByRole("button", { name: "Open Downloads" }));
  expect(onopen).toHaveBeenCalledOnce();
});

test("a TikTok photo post with no fallback API says how to save it", async () => {
  render(PrismChrome, { onopen: vi.fn() });
  native.listeners.get("notice")?.({
    payload: { kind: "fallback_off", site: "tiktok", title: null, job_id: "j" },
  });
  await expect
    .element(page.getByText(/turn on the fallback API in Settings → Downloads/i))
    .toBeVisible();
  await expect.element(page.getByText(/download button on the TikTok page/)).toBeVisible();
  expect(prism.notice()?.tone).toBe("danger");
});
