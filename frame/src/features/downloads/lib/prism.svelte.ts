import * as m from "$shared/i18n/messages";
import {
  commands,
  type DetectedMediaView,
  type MediaProbeView,
  type MediaRefusal,
  type PrismJobAction,
  type PrismFallbackRefusal,
  type PrismJobView,
  type PrismNotice,
  type PrismSettings,
  type PrismStartResult,
  type ToolInstallProgress,
  type ToolsView,
  type VideoPreset,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { cachedThumbnail } from "./thumbnails";

/** Jobs of the shown Space, keyed by id, plus its preferences. */
let jobs = $state<Record<string, PrismJobView>>({});
let settings = $state<PrismSettings | null>(null);
let spaceName = $state("");
let spaceId = $state<string | null>(null);
/** Job events of other Spaces are not this list's. */
let spaceProfile: string | null = null;
let folder = $state<string | null>(null);
let loading = $state(false);
let failed = $state(false);

let tools = $state<ToolsView | null>(null);
let toolsInstalling = $state(false);
let toolsFailed = $state(false);
let toolsProgress = $state<ToolInstallProgress | null>(null);

/** Videos the page of each tab shows. */
const detected = $state<Record<string, DetectedMediaView[]>>({});
/** The video the Quality Picker is open for. */
let picker = $state<{ tabId: string | null; media: DetectedMediaView } | null>(null);
let notice = $state<{
  message: string;
  tone: "neutral" | "success" | "danger";
  jobId: string | null;
} | null>(null);

let stops: Array<() => void> = [];
let initialized = false;

const FINISHED = new Set(["completed", "failed", "cancelled"]);
const MEDIA_SITES: Record<string, () => string> = {
  youtube: () => "YouTube",
  tiktok: () => "TikTok",
  instagram: () => "Instagram",
  facebook: () => "Facebook",
  video: m.prism_site_video,
};

export const siteName = (site: string | null | undefined) =>
  site ? (MEDIA_SITES[site]?.() ?? m.prism_site_video()) : m.prism_site_video();

const isFinished = (job: PrismJobView) => FINISHED.has(job.status);

function noticeFor(payload: PrismNotice): string {
  const site = siteName(payload.site);
  switch (payload.kind) {
    case "media_started":
      return m.prism_notice_media_started({ site });
    case "file_taken_over":
      return m.prism_notice_file_taken_over({ name: payload.title ?? "" });
    case "needs_tools":
      return m.prism_notice_needs_tools();
    case "fallback_started":
      return m.prism_notice_fallback_started({ site });
    case "fallback_failed":
      return m.prism_notice_fallback_failed({ site });
    case "fallback_off":
      return m.prism_notice_fallback_off({ site });
    default:
      return m.prism_notice_refused();
  }
}

function listen<T>(
  event: { listen: (f: (e: { payload: T }) => void) => Promise<() => void> },
  handler: (payload: T) => void,
) {
  let live = true;
  void event
    .listen(({ payload }) => handler(payload))
    .then((stop) => {
      if (live) stops.push(stop);
      else stop();
    });
  stops.push(() => {
    live = false;
  });
}

function applyStart(result: PrismStartResult): boolean {
  if (result.kind === "started") {
    jobs[result.job.id] = result.job;
    return true;
  }
  if (result.kind === "needs_tools") {
    notice = { message: m.prism_notice_needs_tools(), tone: "neutral", jobId: null };
    return true;
  }
  notice = { message: m.prism_notice_refused(), tone: "danger", jobId: null };
  return false;
}

export const prism = {
  jobs: () =>
    Object.values(jobs).toSorted(
      (a, b) => (b.created_at ?? 0) - (a.created_at ?? 0) || a.id.localeCompare(b.id),
    ),
  settings: () => settings,
  spaceName: () => spaceName,
  folder: () => folder,
  loading: () => loading,
  failed: () => failed,
  tools: () => tools,
  toolsInstalling: () => toolsInstalling,
  toolsFailed: () => toolsFailed,
  toolsProgress: () => toolsProgress,
  detected: (tabId: string | null | undefined) => (tabId ? (detected[tabId] ?? []) : []),
  picker: () => picker,
  notice: () => notice,

  /** Subscribes to native events once for the chrome's lifetime. */
  init() {
    if (initialized) return;
    initialized = true;
    listen(events.prismJobChanged, ({ job }) => {
      if (spaceProfile !== null && job.storage_profile === spaceProfile) jobs[job.id] = job;
    });
    listen(events.prismToolsChanged, (payload) => {
      if (payload.status) tools = payload.status;
      toolsInstalling = payload.installing;
      toolsFailed = payload.failed;
      toolsProgress = payload.progress;
    });
    listen(events.prismMediaDetected, ({ tab_id, media }) => {
      if (media.length) detected[tab_id] = media;
      else delete detected[tab_id];
    });
    listen(events.prismPickerRequested, ({ tab_id, media }) => {
      picker = { tabId: tab_id, media };
    });
    listen(events.prismNotice, (payload) => {
      notice = {
        message: noticeFor(payload),
        tone:
          payload.kind === "refused" ||
          payload.kind === "fallback_failed" ||
          payload.kind === "fallback_off"
            ? "danger"
            : "neutral",
        jobId: payload.job_id,
      };
    });
  },

  dispose() {
    for (const stop of stops) stop();
    stops = [];
    initialized = false;
  },

  async load(space: string | null = null) {
    loading = true;
    try {
      const view = await commands.prismDownloadsList(space);
      failed = view === null;
      if (view) {
        spaceId = view.space_id;
        spaceProfile = view.storage_profile;
        spaceName = view.space_name;
        settings = view.settings;
        folder = view.folder;
        jobs = Object.fromEntries(view.jobs.map((job) => [job.id, job]));
      }
    } catch {
      failed = true;
    } finally {
      loading = false;
    }
    void this.refreshTools();
  },

  async refreshTools() {
    try {
      tools = await commands.prismToolsStatus();
    } catch {
      tools = null;
    }
  },

  async installTools() {
    toolsFailed = false;
    toolsInstalling = await commands.prismToolsInstallOrUpdate().catch(() => false);
  },

  /** Updates yt-dlp, or ffmpeg with ffprobe; progress arrives as events. */
  async updateTool(tool: "yt_dlp" | "ffmpeg") {
    toolsFailed = false;
    toolsInstalling = await commands.prismToolUpdate(tool).catch(() => false);
  },

  async startFile(url: string) {
    return applyStart(await commands.prismDownloadStart({ space_id: spaceId, url }));
  },

  async quickMedia(url: string, title: string | null, tabId: string | null = null) {
    return applyStart(
      await commands.prismMediaQuickDownload({
        space_id: null,
        tab_id: tabId,
        url,
        page_title: title,
      }),
    );
  },

  async probe(
    url: string,
    tabId: string | null,
    useSpaceCookies: boolean,
  ): Promise<
    | { probe: MediaProbeView }
    | { reason: MediaRefusal; detail: string | null; fallbackAvailable: boolean }
  > {
    const result = await commands.prismMediaProbe({
      space_id: null,
      tab_id: tabId,
      url,
      use_space_cookies: useSpaceCookies,
    });
    return result.kind === "found"
      ? { probe: result.probe }
      : {
          reason: result.reason,
          detail: result.detail,
          fallbackAvailable: result.fallback_available,
        };
  },

  /** Asks the Space's fallback REST API for a TikTok or Instagram post
   *  yt-dlp could not read; `null` once its files are queued. */
  async tryFallback(url: string, title: string | null): Promise<PrismFallbackRefusal | null> {
    const result = await commands
      .prismFallbackDownload({ space_id: spaceId, url, title })
      .catch(() => ({ kind: "refused" as const, reason: "unreachable" as const }));
    if (result.kind === "started") {
      jobs[result.job.id] = result.job;
      notice = {
        message: m.prism_notice_fallback_started({ site: siteName(result.job.media_site) }),
        tone: "neutral",
        jobId: result.job.id,
      };
      return null;
    }
    return result.reason;
  },

  /** A thumbnail as a `data:` URL, fetched natively (the frame's CSP has no
   *  remote images); `null` when there is none to show. Cached per address. */
  thumbnail(url: string | null | undefined): Promise<string | null> {
    if (!url) return Promise.resolve(null);
    if (url.startsWith("data:")) return Promise.resolve(url);
    return cachedThumbnail(spaceId, url, () =>
      commands.prismThumbnail({ space_id: spaceId, url }).then((data) => data ?? null),
    );
  },

  async downloadMedia(input: {
    url: string;
    tabId: string | null;
    preset: VideoPreset;
    title: string | null;
    thumbnail: string | null;
    subtitles: boolean;
    useSpaceCookies: boolean;
    makeDefault: boolean;
  }) {
    const result = await commands.prismMediaDownload({
      space_id: null,
      tab_id: input.tabId,
      url: input.url,
      preset: input.preset,
      title: input.title,
      thumbnail_url: input.thumbnail,
      subtitles: input.subtitles,
      use_space_cookies: input.useSpaceCookies,
      make_default: input.makeDefault,
    });
    if (result.kind === "started") {
      notice = {
        message: m.prism_notice_media_started({ site: siteName(result.job.media_site) }),
        tone: "neutral",
        jobId: result.job.id,
      };
    }
    return applyStart(result);
  },

  async act(id: string, action: PrismJobAction) {
    const ok = await commands
      .prismDownloadAction({ space_id: spaceId, id, action })
      .catch(() => false);
    if (ok && action === "remove") delete jobs[id];
    return ok;
  },

  async bulk(action: "pause_all" | "resume_all" | "clear_finished") {
    const ok = await commands.prismDownloadsBulk(spaceId, action).catch(() => false);
    if (ok && action === "clear_finished") {
      for (const job of Object.values(jobs)) if (isFinished(job)) delete jobs[job.id];
    }
    return ok;
  },

  /** Saves the Space's preferences. The fallback key is only ever sent
   *  here, typed: `key` replaces the stored one, `keepKey: false` with no
   *  key forgets it, and the native side never sends it back. */
  async saveSettings(
    next: PrismSettings,
    fallbackKey: { key: string | null; keepKey: boolean } = {
      key: null,
      keepKey: true,
    },
  ) {
    const saved = await commands
      .prismSettingsSave(spaceId, next, fallbackKey.key, fallbackKey.keepKey)
      .catch(() => null);
    if (saved) settings = saved;
    return saved !== null;
  },

  openPicker(media: DetectedMediaView, tabId: string | null) {
    picker = { tabId, media };
  },
  closePicker() {
    picker = null;
  },
  dismissNotice() {
    notice = null;
  },
};
