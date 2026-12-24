<script lang="ts">
  import { onDestroy, untrack, type Snippet } from "svelte";
  import {
    Alert02Icon,
    ArrowUpRight01Icon,
    Cancel01Icon,
    Download01Icon,
    FolderOpenIcon,
    PauseIcon,
    Tick02Icon,
  } from "@hugeicons/core-free-icons";
  import { commands, type DownloadCall, type DownloadIndicatorEntry } from "$shared/ipc/bindings";
  import { events } from "$shared/ipc/native-events";
  import { preferences } from "$domain/preferences";
  import { formatDownloadBytes } from "$domain/downloads";
  import { IS_WINDOWS } from "$shared/platform";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import {
    formatIndicatorMeta,
    indicatorPercent,
    middleTruncateFilename,
    NO_CANCELLING_IDS,
    pruneCancellingIds,
    withCancellingId,
    withoutCancellingId,
    type IndicatorMetaState,
  } from "../lib/indicator-format";

  /** The floating download pill over page views. Native clips the chrome
   *  WebView to the rectangles this component reports, so the pill stays
   *  above WebView2 while clicks outside it reach the page untouched. */
  let { profile, prompt }: { profile: string; prompt?: Snippet } = $props();

  type Display = "hidden" | "idle" | "downloading" | "completed" | "failed";
  type PillState =
    | "idle"
    | "starting"
    | "waiting"
    | "downloading"
    | "paused"
    | "held"
    | "completed"
    | "failed"
    | "cancelled"
    | "cancelling";
  type IndicatorRect = { x: number; y: number; width: number; height: number; radius: number };

  const POLL_MS = 220;
  const HOVER_CLOSE_MS = 160;
  const EXIT_MS = 160;
  const EDGE_INSET = 14;
  /** Must match zephium_core::layout::TOP_BAR_HEIGHT (two rows: 44 + 34). */
  const TOP_BAR_HEIGHT = 78;
  const PILL_RADIUS = 14;
  const PANEL_RADIUS = 18;
  const RING_RADIUS = 13.25;
  const RING_LENGTH = 2 * Math.PI * RING_RADIUS;
  const NAME_BUDGET = 26;

  const visibility = $derived(preferences.value("download-indicator.visibility"));
  const completion = $derived(preferences.value("download-indicator.completion"));
  const showPercentage = $derived(
    preferences.value("download-indicator.show-percentage") !== "false",
  );
  const showSpeed = $derived(preferences.value("download-indicator.show-speed") !== "false");
  const compact = $derived(preferences.value("download-indicator.style") === "compact");
  const position = $derived(preferences.value("download-indicator.position"));
  const topPosition = $derived(position === "top-right" || position === "top-left");
  const topBar = $derived(preferences.value("ui.tab-layout") === "horizontal");

  let snapshot = $state.raw<Awaited<ReturnType<typeof loadSnapshot>>>(null);
  let hovered = $state(false);
  let panelPinned = $state(false);
  let focused = $state(false);
  let captionHeight = $state(0);
  let holdExpiredKey = $state<string | null>(null);
  let dismissedKey = $state<string | null>(null);
  let actionBusy = $state(false);
  let cancellingIds = $state.raw<ReadonlySet<string>>(NO_CANCELLING_IDS);
  let shown = $state(false);
  let leaving = $state(false);

  let pillEl = $state<HTMLElement | null>(null);
  let panelEl = $state<HTMLElement | null>(null);
  let rootEl = $state<HTMLElement | null>(null);
  let promptHost = $state<HTMLElement | null>(null);

  async function loadSnapshot(profileId: string) {
    const response = await commands.downloadCall(profileId, { kind: "indicator" });
    return response.kind === "indicator" ? response.snapshot : null;
  }

  // --- Live snapshot: event-driven, plus a slow poll only while transferring.
  let disposed = false;
  let generation = 0;
  let refreshing = false;
  let refreshAgain = false;

  async function refresh() {
    if (disposed) return;
    if (refreshing) {
      refreshAgain = true;
      return;
    }
    refreshing = true;
    const started = generation;
    const target = profile;
    try {
      const next = await loadSnapshot(target);
      if (disposed || started !== generation) return;
      if (next) {
        snapshot = next;
        cancellingIds = pruneCancellingIds(cancellingIds, next.entries);
      }
    } catch {
      // Keep the last snapshot; the next event or poll retries.
    } finally {
      refreshing = false;
      if (refreshAgain && !disposed && started === generation) {
        refreshAgain = false;
        void refresh();
      }
    }
  }

  let phase = $derived(snapshot?.phase ?? "idle");

  $effect(() => {
    if (visibility === "off") return;
    if (phase !== "downloading") return;
    const timer = setInterval(() => void refresh(), POLL_MS);
    return () => clearInterval(timer);
  });

  // Turning the indicator back on reads the live state at once.
  $effect(() => {
    if (visibility === "off") return;
    untrack(() => void refresh());
  });

  $effect(() => {
    const currentProfile = profile;
    const myGeneration = ++generation;
    disposed = false;
    let cancelled = false;
    let stop: (() => void) | undefined;
    void (async () => {
      try {
        const unlisten = await events.downloadsChanged.listen(({ payload }) => {
          if (cancelled || payload.profile !== currentProfile) return;
          void refresh();
        });
        if (cancelled) unlisten();
        else stop = unlisten;
      } catch {
        // Without the event channel the active poll still keeps progress live.
      }
    })();
    void refresh();
    return () => {
      cancelled = true;
      stop?.();
      if (generation === myGeneration) generation++;
      snapshot = null;
      holdExpiredKey = null;
      dismissedKey = null;
      cancellingIds = NO_CANCELLING_IDS;
      holdFor = "";
      holdRemaining = 0;
      holdDeadline = 0;
      if (holdTimer !== undefined) {
        clearTimeout(holdTimer);
        holdTimer = undefined;
      }
    };
  });

  // --- Hold state for settled downloads: timed, hover-pausable, or manual.
  let settledKey = $derived(
    snapshot && (snapshot.phase === "completed" || snapshot.phase === "failed")
      ? `${snapshot.phase}:${snapshot.entries[0]?.id ?? ""}`
      : "",
  );
  let holdDuration = $derived.by<number | null>(() => {
    if (completion === "manual") return null;
    const seconds = Number(completion);
    return Number.isFinite(seconds) && seconds > 0 ? seconds * 1000 : 3000;
  });
  let settledVisible = $derived(
    settledKey !== "" && dismissedKey !== settledKey && holdExpiredKey !== settledKey,
  );
  let display = $derived.by<Display>(() => {
    if (visibility === "off" || !snapshot) return "hidden";
    if (snapshot.phase === "downloading") return "downloading";
    if (snapshot.phase === "completed" || snapshot.phase === "failed") {
      if (settledVisible) return snapshot.phase;
      return visibility === "always" ? "idle" : "hidden";
    }
    return visibility === "always" ? "idle" : "hidden";
  });

  // Smooth exit: keep the pill mounted for one short fade before unmounting.
  // While it fades it keeps the last visible look instead of snapping to idle.
  let exitTimer: ReturnType<typeof setTimeout> | undefined;
  let lastVisible = $state<Display>("idle");
  $effect(() => {
    const current = display;
    if (current !== "hidden") {
      if (exitTimer !== undefined) {
        clearTimeout(exitTimer);
        exitTimer = undefined;
      }
      lastVisible = current;
      leaving = false;
      shown = true;
    } else if (shown) {
      leaving = true;
      exitTimer = setTimeout(() => {
        exitTimer = undefined;
        shown = false;
        leaving = false;
      }, EXIT_MS);
    }
  });
  let viewDisplay = $derived<Display>(
    display !== "hidden" ? display : leaving ? lastVisible : "hidden",
  );

  let holdFor = "";
  let holdRemaining = 0;
  let holdDeadline = 0;
  let holdTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const key = settledKey;
    const duration = holdDuration;
    const paused = hovered || panelPinned || focused;
    const ago = snapshot?.settled_ago_ms ?? 0;
    if (holdTimer !== undefined) {
      clearTimeout(holdTimer);
      holdTimer = undefined;
    }
    if (!key || duration === null || holdExpiredKey === key || dismissedKey === key) return;
    if (holdFor !== key) {
      holdFor = key;
      holdRemaining = Math.max(0, duration - Math.max(0, ago));
      holdDeadline = 0;
    }
    if (paused) {
      if (holdDeadline > 0) {
        holdRemaining = Math.max(0, holdDeadline - performance.now());
        holdDeadline = 0;
      }
      return;
    }
    if (holdRemaining <= 0) {
      holdExpiredKey = key;
      return;
    }
    holdDeadline = performance.now() + holdRemaining;
    holdTimer = setTimeout(() => {
      holdTimer = undefined;
      holdDeadline = 0;
      holdRemaining = 0;
      holdExpiredKey = key;
    }, holdRemaining);
  });

  // --- Derived copy for the pill and list.
  const metaLabels = $derived({
    starting: m.download_indicator_starting(),
    waiting: m.download_indicator_waiting(),
    held: m.download_held(),
    paused: m.download_indicator_paused(),
  });

  let entries = $derived(snapshot?.entries ?? []);
  let activeEntries = $derived(
    entries.filter(
      (entry) =>
        entry.state === "starting" ||
        entry.state === "waiting" ||
        entry.state === "downloading" ||
        entry.state === "paused" ||
        entry.state === "held",
    ),
  );
  let primaryActive = $derived(
    activeEntries.find((entry) => entry.state === "downloading") ??
      activeEntries.find((entry) => entry.state === "starting") ??
      activeEntries[0] ??
      null,
  );
  let activeCount = $derived(snapshot?.active_count ?? 0);
  let multi = $derived(activeCount > 1);
  let settledEntry = $derived(
    viewDisplay === "completed" || viewDisplay === "failed"
      ? (entries.find(
          (entry) =>
            entry.state === "completed" || entry.state === "failed" || entry.state === "cancelled",
        ) ?? null)
      : null,
  );

  let pillState = $derived.by<PillState>(() => {
    if (viewDisplay === "idle") return "idle";
    if (viewDisplay === "completed") return "completed";
    if (viewDisplay === "failed")
      return settledEntry?.state === "cancelled" ? "cancelled" : "failed";
    if (viewDisplay !== "downloading") return "idle";
    if (!multi && primaryActive && cancellingIds.has(primaryActive.id)) return "cancelling";
    switch (primaryActive?.state) {
      case "starting":
        return "starting";
      case "waiting":
        return "waiting";
      case "paused":
        return "paused";
      case "held":
        return "held";
      case "downloading":
        return (primaryActive.received ?? 0) <= 0 && (primaryActive.speed_bps ?? 0) <= 0
          ? "starting"
          : "downloading";
      default:
        return "starting";
    }
  });

  let ringPercent = $derived.by<number | null>(() => {
    if (viewDisplay === "completed") return 100;
    if (viewDisplay !== "downloading" || pillState === "cancelling") return null;
    if (pillState === "starting" || pillState === "waiting") return null;
    if (multi) return indicatorPercent(snapshot?.percent ?? null);
    // Held files arrived in full and wait only for the person.
    if (pillState === "held") return 100;
    return indicatorPercent(primaryActive?.percent ?? null);
  });
  let ringOffset = $derived(ringPercent === null ? 0 : RING_LENGTH * (1 - ringPercent / 100));
  let ringSpinning = $derived(
    pillState === "starting" ||
      pillState === "waiting" ||
      (pillState === "downloading" && ringPercent === null),
  );

  let activeMeta = $derived.by(() => {
    if (viewDisplay !== "downloading") return "";
    if (multi) {
      const state: IndicatorMetaState =
        (snapshot?.received_total ?? 0) > 0 || (snapshot?.total_speed_bps ?? 0) > 0
          ? "downloading"
          : activeEntries.some((entry) => entry.state === "waiting")
            ? "waiting"
            : activeEntries.some((entry) => entry.state === "held")
              ? "held"
              : activeEntries.every((entry) => entry.state === "paused")
                ? "paused"
                : "starting";
      return formatIndicatorMeta({
        state,
        percent: snapshot?.percent ?? null,
        receivedBytes: Number(snapshot?.received_total ?? 0),
        receivedText: snapshot?.received_text ?? "0 B",
        speedBps: Number(snapshot?.total_speed_bps ?? 0),
        speedText: snapshot?.total_speed_text ?? "",
        showPercentage,
        showSpeed,
        labels: metaLabels,
      });
    }
    if (!primaryActive) return "";
    const state: IndicatorMetaState =
      primaryActive.state === "waiting" ||
      primaryActive.state === "paused" ||
      primaryActive.state === "held" ||
      primaryActive.state === "starting"
        ? primaryActive.state
        : "downloading";
    return formatIndicatorMeta({
      state,
      percent: primaryActive.percent,
      receivedBytes: Number(primaryActive.received ?? 0),
      receivedText: formatDownloadBytes(String(primaryActive.received ?? 0)),
      speedBps: Number(primaryActive.speed_bps ?? 0),
      speedText: primaryActive.speed_text ?? "",
      showPercentage,
      showSpeed,
      labels: metaLabels,
    });
  });

  let pillName = $derived.by(() => {
    if (viewDisplay === "downloading") {
      if (multi) return m.download_indicator_count({ count: activeCount });
      return primaryActive?.filename ?? m.download_indicator_label();
    }
    if (viewDisplay === "completed" || viewDisplay === "failed") {
      return settledEntry?.filename ?? m.download_indicator_label();
    }
    return m.download_indicator_label();
  });
  let pillNameText = $derived(middleTruncateFilename(pillName, NAME_BUDGET));
  let pillLine = $derived.by(() => {
    if (viewDisplay === "downloading") {
      return pillState === "cancelling" ? m.download_cancelling() : activeMeta;
    }
    if (viewDisplay === "completed") {
      const size = settledEntry ? formatDownloadBytes(String(settledEntry.received ?? 0)) : "";
      return size ? `${m.download_indicator_saved()} • ${size}` : m.download_indicator_saved();
    }
    if (viewDisplay === "failed") {
      return settledEntry?.state === "cancelled" ? m.download_cancelled() : m.download_failed();
    }
    return m.download_empty();
  });
  let compactPercent = $derived(
    pillState === "downloading" || pillState === "paused" || pillState === "held"
      ? ringPercent
      : null,
  );
  let cancelledSettled = $derived(settledEntry?.state === "cancelled");
  let dismissible = $derived(viewDisplay === "completed" || viewDisplay === "failed");

  function entryMeta(entry: DownloadIndicatorEntry): string {
    if (cancellingIds.has(entry.id)) return m.download_cancelling();
    if (entry.state === "completed") return formatDownloadBytes(String(entry.received ?? 0));
    if (entry.state === "failed") return m.download_failed();
    if (entry.state === "cancelled") return m.download_cancelled();
    return formatIndicatorMeta({
      state: entry.state,
      percent: entry.percent,
      receivedBytes: Number(entry.received ?? 0),
      receivedText: formatDownloadBytes(String(entry.received ?? 0)),
      speedBps: Number(entry.speed_bps ?? 0),
      speedText: entry.speed_text ?? "",
      showPercentage,
      showSpeed,
      labels: metaLabels,
    });
  }
  function entryRingPercent(entry: DownloadIndicatorEntry): number | null {
    if (entry.state === "completed") return 100;
    if (entry.state === "starting" || entry.state === "waiting") return null;
    if (entry.state === "held") return 100;
    return indicatorPercent(entry.percent);
  }
  function entrySpinning(entry: DownloadIndicatorEntry): boolean {
    return (
      entry.state === "starting" ||
      entry.state === "waiting" ||
      (entry.state === "downloading" && indicatorPercent(entry.percent) === null)
    );
  }

  // --- Interaction.
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  function enter() {
    if (leaveTimer !== undefined) {
      clearTimeout(leaveTimer);
      leaveTimer = undefined;
    }
    hovered = true;
  }
  function leave() {
    if (leaveTimer !== undefined) clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => {
      leaveTimer = undefined;
      hovered = false;
    }, HOVER_CLOSE_MS);
  }
  let open = $derived(shown && !leaving && display !== "hidden" && (hovered || panelPinned));

  function togglePanel() {
    panelPinned = !panelPinned;
  }
  function onKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    if (panelPinned) panelPinned = false;
  }
  function dismissSettled() {
    if (!settledKey) return;
    dismissedKey = settledKey;
    panelPinned = false;
  }
  async function act(call: DownloadCall) {
    if (actionBusy) return;
    const cancellingId = call.kind === "cancel" ? call.id : null;
    if (cancellingId && cancellingIds.has(cancellingId)) return;
    actionBusy = true;
    if (cancellingId) cancellingIds = withCancellingId(cancellingIds, cancellingId);
    const release = () => {
      if (cancellingId) cancellingIds = withoutCancellingId(cancellingIds, cancellingId);
    };
    try {
      const response = await commands.downloadCall(profile, call);
      if (response.kind === "error") release();
      await refresh();
    } catch {
      release();
    } finally {
      actionBusy = false;
    }
  }

  // --- Native cut rectangles: report each visual box plus a transparent
  // shadow margin so native keeps the corners and elevation intact.
  let lastRects = "";
  let measureFrame = 0;
  const round = (value: number) => Math.round(value * 100) / 100;

  // The cut matches the card exactly. The chrome document's own body wash is
  // translucent over the page, so any extra margin would paint a flat band
  // around the card instead of a fading shadow.
  function cutRect(box: DOMRect, radius: number): IndicatorRect {
    return {
      x: round(box.left),
      y: round(box.top),
      width: round(box.width),
      height: round(box.height),
      radius: round(radius),
    };
  }

  function measure() {
    measureFrame = 0;
    if (disposed) return;
    const rects: IndicatorRect[] = [];
    if (shown) {
      if (pillEl) {
        const box = pillEl.getBoundingClientRect();
        if (box.width > 0 && box.height > 0) {
          rects.push(cutRect(box, compact ? box.height / 2 : PILL_RADIUS));
        }
      }
      if (open && panelEl) {
        const box = panelEl.getBoundingClientRect();
        if (box.width > 0 && box.height > 0) rects.push(cutRect(box, PANEL_RADIUS));
      }
    }
    // The floating download-permission card is also chrome over the page.
    const promptCard = promptHost?.querySelector<HTMLElement>(".download-request");
    if (promptCard) {
      const box = promptCard.getBoundingClientRect();
      if (box.width > 0 && box.height > 0) rects.push(cutRect(box, PANEL_RADIUS));
    }
    const key = JSON.stringify(rects);
    if (key === lastRects) return;
    lastRects = key;
    void commands.downloadIndicatorRects(rects).catch(() => {});
  }
  function scheduleMeasure() {
    if (measureFrame || disposed) return;
    measureFrame = requestAnimationFrame(measure);
  }

  $effect(() => {
    // Reading these subscribes the measurement pass to every layout input.
    const inputs = [shown, leaving, open, compact, position, captionHeight, topBar, snapshot];
    if (inputs.length > 0) scheduleMeasure();
  });

  $effect(() => {
    if (!rootEl) return;
    const observer = new ResizeObserver(scheduleMeasure);
    observer.observe(rootEl);
    window.addEventListener("resize", scheduleMeasure);
    window.visualViewport?.addEventListener("resize", scheduleMeasure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", scheduleMeasure);
      window.visualViewport?.removeEventListener("resize", scheduleMeasure);
    };
  });

  // The permission card loads lazily and changes with the active tab's
  // request; its cut rectangle follows every child change.
  $effect(() => {
    if (!promptHost) return;
    const observer = new MutationObserver(scheduleMeasure);
    observer.observe(promptHost, { childList: true, subtree: true });
    scheduleMeasure();
    return () => observer.disconnect();
  });

  // DPI or text-scale changes move the CSS-px to physical-px mapping; re-send
  // the same rectangles so the native cut uses the new scale.
  $effect(() => {
    if (typeof window === "undefined") return;
    let media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    const changed = () => {
      lastRects = "";
      scheduleMeasure();
      media.removeEventListener("change", changed);
      media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      media.addEventListener("change", changed);
    };
    media.addEventListener("change", changed);
    return () => media.removeEventListener("change", changed);
  });

  $effect(() => {
    if (!IS_WINDOWS) return;
    const moved = (event: Event) => {
      const detail = (event as CustomEvent<{ shown?: boolean; height?: number }>).detail;
      if (typeof detail?.shown !== "boolean") return;
      captionHeight = detail.shown ? Math.max(0, Number(detail.height) || 0) : 0;
    };
    window.addEventListener("zephium:caption", moved);
    void commands.captionReplay().catch(() => {});
    return () => window.removeEventListener("zephium:caption", moved);
  });

  onDestroy(() => {
    disposed = true;
    generation++;
    if (leaveTimer !== undefined) clearTimeout(leaveTimer);
    if (holdTimer !== undefined) clearTimeout(holdTimer);
    if (exitTimer !== undefined) clearTimeout(exitTimer);
    if (measureFrame) cancelAnimationFrame(measureFrame);
    void commands.downloadIndicatorRects([]).catch(() => {});
  });
</script>

<svelte:window onblur={() => (panelPinned = false)} onkeydown={onKeydown} />

{#if shown}
  <!-- Hover reveals the list; the pointer bridge between pill and list keeps it open. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={rootEl}
    class="download-indicator"
    data-position={position}
    data-display={viewDisplay}
    data-leaving={leaving || undefined}
    data-style={compact ? "compact" : "detailed"}
    style:top={topPosition
      ? `${EDGE_INSET + (topBar ? TOP_BAR_HEIGHT : captionHeight)}px`
      : undefined}
    onpointerenter={enter}
    onpointerleave={leave}
  >
    <div
      bind:this={pillEl}
      class="pill"
      data-state={pillState}
      data-cancelled={cancelledSettled || undefined}
      onpointerenter={enter}
      onpointerleave={leave}
      onanimationend={scheduleMeasure}
    >
      <button
        type="button"
        class="pill-main"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={compact ? m.download_show_status() : undefined}
        onclick={togglePanel}
        onfocusin={() => (focused = true)}
        onfocusout={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) focused = false;
        }}
      >
        <span class="disc" data-state={pillState} data-cancelled={cancelledSettled || undefined}>
          {#if pillState !== "idle" && pillState !== "failed" && pillState !== "cancelled" && pillState !== "cancelling"}
            <svg class="progress-ring" viewBox="0 0 32 32" aria-hidden="true">
              <circle class="progress-track" cx="16" cy="16" r={RING_RADIUS} />
              {#if ringPercent !== null}
                <circle
                  class="progress-fill"
                  cx="16"
                  cy="16"
                  r={RING_RADIUS}
                  stroke-dasharray={RING_LENGTH}
                  style:stroke-dashoffset={ringOffset}
                />
              {/if}
              {#if ringSpinning}
                <circle
                  class="progress-spin"
                  cx="16"
                  cy="16"
                  r={RING_RADIUS}
                  stroke-dasharray={`${RING_LENGTH * 0.2} ${RING_LENGTH}`}
                />
              {/if}
            </svg>
          {/if}
          {#if compact && compactPercent !== null && (pillState === "downloading" || pillState === "paused" || pillState === "held")}
            <span class="compact-percent">{compactPercent}%</span>
          {:else}
            <span class="disc-glyph">
              {#if pillState === "completed"}
                <Icon icon={Tick02Icon} size={15} strokeWidth={2.6} />
              {:else if pillState === "paused"}
                <Icon icon={PauseIcon} size={14} strokeWidth={2.2} />
              {:else if pillState === "waiting" || pillState === "held"}
                <Icon icon={Alert02Icon} size={14} strokeWidth={2} />
              {:else if pillState === "failed"}
                <Icon icon={Alert02Icon} size={14} strokeWidth={2.2} />
              {:else if pillState === "cancelled" || pillState === "cancelling"}
                <Icon icon={Cancel01Icon} size={14} strokeWidth={2.2} />
              {:else}
                <Icon icon={Download01Icon} size={14} strokeWidth={2} />
              {/if}
            </span>
          {/if}
        </span>

        {#if !compact}
          <span class="copy">
            <span class="name" title={pillName}>{pillNameText}</span>
            {#if pillLine}<span class="line"><span class="line-text">{pillLine}</span></span>{/if}
          </span>
        {/if}
      </button>

      {#if dismissible}
        <button
          type="button"
          class="pill-dismiss"
          aria-label={m.download_dismiss()}
          title={m.download_dismiss()}
          onclick={dismissSettled}
        >
          <Icon icon={Cancel01Icon} size={10} strokeWidth={2.4} />
        </button>
      {/if}
    </div>

    {#if open}
      <div
        bind:this={panelEl}
        class="panel"
        role="dialog"
        tabindex="-1"
        aria-label={m.download_indicator_label()}
        onpointerenter={enter}
        onpointerleave={leave}
        onanimationend={scheduleMeasure}
      >
        {#if entries.length === 0}
          <p class="empty">{m.download_empty()}</p>
        {:else}
          <ul class="list">
            {#each entries as entry (entry.id)}
              {@const cancelling = cancellingIds.has(entry.id)}
              <li class="row" data-state={entry.state} data-cancelling={cancelling || undefined}>
                <span
                  class="row-disc"
                  data-state={entry.state}
                  data-cancelling={cancelling || undefined}
                >
                  {#if entry.state !== "failed" && entry.state !== "cancelled" && !cancelling}
                    <svg class="progress-ring" viewBox="0 0 32 32" aria-hidden="true">
                      <circle class="progress-track" cx="16" cy="16" r={RING_RADIUS} />
                      {#if entryRingPercent(entry) !== null}
                        <circle
                          class="progress-fill"
                          cx="16"
                          cy="16"
                          r={RING_RADIUS}
                          stroke-dasharray={RING_LENGTH}
                          style:stroke-dashoffset={RING_LENGTH *
                            (1 - Math.max(0, Math.min(100, entryRingPercent(entry) ?? 0)) / 100)}
                        />
                      {/if}
                      {#if entrySpinning(entry)}
                        <circle
                          class="progress-spin"
                          cx="16"
                          cy="16"
                          r={RING_RADIUS}
                          stroke-dasharray={`${RING_LENGTH * 0.2} ${RING_LENGTH}`}
                        />
                      {/if}
                    </svg>
                  {/if}
                  <span class="disc-glyph">
                    {#if cancelling}
                      <Icon icon={Cancel01Icon} size={12} strokeWidth={2.2} />
                    {:else if entry.state === "completed"}
                      <Icon icon={Tick02Icon} size={13} strokeWidth={2.6} />
                    {:else if entry.state === "paused"}
                      <Icon icon={PauseIcon} size={12} strokeWidth={2.2} />
                    {:else if entry.state === "waiting" || entry.state === "held"}
                      <Icon icon={Alert02Icon} size={12} strokeWidth={2} />
                    {:else if entry.state === "cancelled"}
                      <Icon icon={Cancel01Icon} size={12} strokeWidth={2.2} />
                    {:else if entry.state === "failed"}
                      <Icon icon={Alert02Icon} size={12} strokeWidth={2.2} />
                    {:else}
                      <Icon icon={Download01Icon} size={12} strokeWidth={2} />
                    {/if}
                  </span>
                </span>
                <span class="row-copy">
                  <span class="row-name" title={entry.filename}
                    >{middleTruncateFilename(entry.filename, 34)}</span
                  >
                  {#if entry.state === "held"}<span class="row-ask"
                      >{m.download_held_ask({
                        name: middleTruncateFilename(entry.filename, 28),
                      })}</span
                    >{:else}<span class="row-line">{entryMeta(entry)}</span>{/if}
                </span>
                <span class="row-actions" data-decision={entry.state === "held" || undefined}>
                  {#if entry.state === "held"}
                    <button
                      type="button"
                      class="text-btn"
                      aria-label={m.download_discard_named({ name: entry.filename })}
                      disabled={actionBusy}
                      onclick={() => void act({ kind: "discard", id: entry.id })}
                      >{m.download_discard_file()}</button
                    >
                    <button
                      type="button"
                      class="text-btn keep"
                      aria-label={m.download_keep_named({ name: entry.filename })}
                      disabled={actionBusy}
                      onclick={() => void act({ kind: "keep", id: entry.id })}
                      >{m.download_keep()}</button
                    >
                  {:else}
                    {#if entry.can_cancel}
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={m.download_cancel()}
                        title={m.download_cancel()}
                        disabled={actionBusy || cancelling}
                        aria-busy={cancelling || undefined}
                        onclick={() => void act({ kind: "cancel", id: entry.id })}
                      >
                        <Icon icon={Cancel01Icon} size={12} strokeWidth={2.2} />
                      </button>
                    {/if}
                    {#if entry.can_open}
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={m.download_open()}
                        title={m.download_open()}
                        disabled={actionBusy}
                        onclick={() => void act({ kind: "open", id: entry.id })}
                      >
                        <Icon icon={ArrowUpRight01Icon} size={13} strokeWidth={2} />
                      </button>
                    {/if}
                    {#if entry.can_reveal}
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={m.download_reveal()}
                        title={m.download_reveal()}
                        disabled={actionBusy}
                        onclick={() => void act({ kind: "reveal", id: entry.id })}
                      >
                        <Icon icon={FolderOpenIcon} size={13} strokeWidth={2} />
                      </button>
                    {/if}
                    {#if compact && entry.id === settledEntry?.id && (entry.state === "completed" || entry.state === "failed" || entry.state === "cancelled")}
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={m.download_dismiss()}
                        title={m.download_dismiss()}
                        onclick={dismissSettled}
                      >
                        <Icon icon={Cancel01Icon} size={12} strokeWidth={2.2} />
                      </button>
                    {/if}
                  {/if}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  </div>
{/if}
{#if prompt}
  <div class="prompt-host" bind:this={promptHost}>{@render prompt()}</div>
{/if}

<style>
  .prompt-host {
    display: contents;
  }

  .download-indicator {
    position: fixed;
    z-index: 80;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    pointer-events: none;
    color: var(--indicator-text);
    font-family: var(--font-sans);
    -webkit-font-smoothing: antialiased;
  }

  .download-indicator[data-position="top-right"] {
    right: var(--indicator-inset);
  }

  .download-indicator[data-position="top-left"] {
    left: var(--indicator-inset);
    align-items: flex-start;
  }

  .download-indicator[data-position="bottom-right"] {
    right: var(--indicator-inset);
    bottom: var(--indicator-inset);
    flex-direction: column-reverse;
  }

  .download-indicator[data-position="bottom-left"] {
    left: var(--indicator-inset);
    bottom: var(--indicator-inset);
    align-items: flex-start;
    flex-direction: column-reverse;
  }

  .download-indicator[data-leaving] {
    animation: indicator-out 160ms var(--ease-exit) forwards;
  }

  .pill,
  .panel {
    pointer-events: auto;
  }

  .pill {
    position: relative;
    display: flex;
    align-items: center;
    min-width: 196px;
    max-width: min(268px, calc(100vw - 32px));
    padding: 10px;
    border: 1px solid var(--indicator-border);
    border-radius: var(--radius-control);
    background: var(--indicator-surface);
    box-shadow: var(--indicator-highlight);
    transition:
      border-color var(--motion-base) var(--ease-out),
      background-color var(--motion-base) var(--ease-out);
    animation: indicator-in var(--motion-base) var(--ease-emphasized) backwards;
  }

  .pill:has(.pill-main:focus-visible) {
    box-shadow: inset 0 0 0 2px var(--indicator-ring-focus);
  }

  .pill[data-state="downloading"],
  .pill[data-state="starting"] {
    border-color: var(--indicator-border-active);
  }

  .pill[data-state="completed"] {
    border-color: var(--indicator-border-complete);
  }

  .pill[data-state="waiting"],
  .pill[data-state="paused"],
  .pill[data-state="held"],
  .pill[data-state="cancelled"],
  .pill[data-state="cancelling"] {
    border-color: var(--indicator-border-warning);
  }

  .pill[data-state="failed"] {
    border-color: var(--indicator-border-danger);
  }

  .download-indicator[data-style="compact"] .pill {
    justify-content: center;
    width: 40px;
    height: 40px;
    min-width: 0;
    padding: 0;
    border-radius: var(--radius-capsule);
  }

  .pill-main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    outline: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
    -webkit-tap-highlight-color: transparent;
  }

  .pill-main:focus {
    outline: none;
  }

  .pill-main:focus-visible {
    outline: none;
  }

  .download-indicator[data-style="compact"] .pill-main {
    justify-content: center;
    gap: 0;
    border-radius: var(--radius-capsule);
  }

  .pill-dismiss {
    display: grid;
    flex: none;
    place-items: center;
    width: 22px;
    height: 22px;
    margin-inline-start: 4px;
    padding: 0;
    border: 1px solid var(--indicator-border);
    border-radius: 50%;
    outline: none;
    background: var(--indicator-hover);
    color: var(--indicator-muted);
    cursor: pointer;
    transition:
      color var(--motion-base) var(--ease-out),
      background-color var(--motion-base) var(--ease-out);
  }

  .pill-dismiss:hover {
    background: var(--indicator-hover);
    color: var(--indicator-text);
  }

  .pill-dismiss:focus-visible {
    outline: 2px solid var(--indicator-ring-focus);
    outline-offset: -2px;
  }

  .download-indicator[data-style="compact"] .pill-dismiss {
    display: none;
  }

  .disc {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: 50%;
    outline: none;
    box-shadow: none;
    color: var(--indicator-muted);
    background: var(--indicator-hover);
  }

  .disc[data-state="downloading"],
  .disc[data-state="starting"] {
    color: var(--indicator-green);
    background: var(--indicator-green-fill);
  }

  .disc[data-state="waiting"],
  .disc[data-state="paused"],
  .disc[data-state="held"],
  .disc[data-state="cancelled"],
  .disc[data-state="cancelling"] {
    color: var(--indicator-amber);
    background: var(--indicator-amber-fill);
  }

  .disc[data-state="completed"] {
    color: var(--indicator-blue);
    background: var(--indicator-blue-fill);
  }

  .disc[data-state="failed"] {
    color: var(--indicator-red);
    background: var(--indicator-red-fill);
  }

  .disc-glyph {
    display: grid;
    place-items: center;
    line-height: 0;
  }

  .disc[data-state="completed"] .disc-glyph {
    animation: check-pop var(--motion-slow) var(--ease-emphasized) backwards;
  }

  .compact-percent {
    color: var(--indicator-text);
    font-size: 9.5px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    line-height: 1;
    letter-spacing: -0.02em;
  }

  .progress-ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    transform: rotate(-90deg);
  }

  .progress-ring circle {
    fill: none;
    stroke-width: 2.5;
    shape-rendering: geometricprecision;
  }

  .progress-track {
    stroke: var(--indicator-track);
  }

  .progress-fill {
    stroke: currentcolor;
    stroke-linecap: round;
    transition: stroke-dashoffset var(--motion-base) var(--ease-smooth);
  }

  .progress-spin {
    stroke: currentcolor;
    stroke-linecap: round;
    transform-origin: 16px 16px;
    will-change: transform;
    animation: ring-turn 1.05s linear infinite;
  }

  .copy {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }

  .name {
    overflow: hidden;
    color: var(--indicator-text);
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.25;
    letter-spacing: -0.005em;
    white-space: nowrap;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    color: var(--indicator-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.25;
    white-space: nowrap;
  }

  .line-text {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .panel {
    width: min(308px, calc(100vw - 32px));
    max-height: min(340px, calc(100vh - 88px));
    overflow: hidden;
    border: 1px solid var(--indicator-border);
    border-radius: var(--radius-control-large);
    background: var(--indicator-panel);
    box-shadow: var(--indicator-highlight);
    animation: panel-in var(--motion-base) var(--ease-emphasized) backwards;
  }

  .empty {
    margin: 0;
    padding: 18px 16px;
    color: var(--indicator-muted);
    font-size: 11.5px;
    line-height: 1.45;
    text-align: center;
  }

  .list {
    margin: 0;
    padding: 6px;
    overflow-y: auto;
    max-height: inherit;
    list-style: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 46px;
    padding: 6px 6px 6px 8px;
    border-radius: var(--radius-control-compact);
  }

  .row:hover {
    background: var(--indicator-hover);
  }

  .row-disc {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    color: var(--indicator-muted);
    background: var(--indicator-hover);
  }

  .row-disc[data-state="downloading"],
  .row-disc[data-state="starting"] {
    color: var(--indicator-green);
    background: var(--indicator-green-fill);
  }

  .row-disc[data-state="waiting"],
  .row-disc[data-state="paused"],
  .row-disc[data-state="held"],
  .row-disc[data-state="cancelled"],
  .row-disc[data-cancelling] {
    color: var(--indicator-amber);
    background: var(--indicator-amber-fill);
  }

  .row-disc[data-state="completed"] {
    color: var(--indicator-blue);
    background: var(--indicator-blue-fill);
  }

  .row-disc[data-state="failed"] {
    color: var(--indicator-red);
    background: var(--indicator-red-fill);
  }

  .row-copy {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }

  .row-name {
    overflow: hidden;
    color: var(--indicator-text);
    font-size: 12.5px;
    font-weight: 550;
    line-height: 1.25;
    white-space: nowrap;
  }

  .row-line {
    overflow: hidden;
    color: var(--indicator-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.25;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .row[data-cancelling] .row-line {
    color: var(--indicator-amber);
  }

  /* A held file asks first: the question in full, its two answers below. */
  .row[data-state="held"] {
    flex-wrap: wrap;
  }

  .row-ask {
    color: var(--indicator-text);
    font-size: 11.5px;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .row-actions[data-decision] {
    justify-content: flex-end;
    gap: 6px;
    width: 100%;
    padding-inline-start: 38px;
  }

  .text-btn {
    min-height: 26px;
    padding: 0 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-capsule);
    outline: none;
    background: transparent;
    color: var(--indicator-text);
    font: inherit;
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
    transition: background-color var(--motion-base) var(--ease-out);
  }

  .text-btn.keep {
    border-color: transparent;
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .text-btn:focus-visible {
    outline: 2px solid var(--indicator-ring-focus);
    outline-offset: 1px;
  }

  .text-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .text-btn:hover:not(:disabled) {
    background: var(--indicator-hover);
  }

  .text-btn.keep:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }

  .row-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .icon-btn {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    outline: none;
    background: transparent;
    color: var(--indicator-muted);
    cursor: pointer;
    transition:
      color var(--motion-base) var(--ease-out),
      background-color var(--motion-base) var(--ease-out);
  }

  .icon-btn:focus-visible {
    outline: 2px solid var(--indicator-ring-focus);
    outline-offset: 1px;
  }

  .icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--indicator-hover);
    color: var(--indicator-text);
  }

  @keyframes ring-turn {
    to {
      transform: rotate(360deg);
    }
  }

  @keyframes indicator-in {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.98);
    }
  }

  @keyframes indicator-out {
    to {
      opacity: 0;
      transform: translateY(-4px) scale(0.98);
    }
  }

  @keyframes panel-in {
    from {
      opacity: 0;
      transform: translateY(-4px) scale(0.985);
    }
  }

  @keyframes check-pop {
    from {
      opacity: 0;
      transform: scale(0.6);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .download-indicator[data-leaving],
    .pill,
    .panel,
    .disc[data-state="completed"] .disc-glyph,
    .progress-spin {
      animation: none;
    }

    .pill,
    .pill-dismiss,
    .icon-btn,
    .progress-fill {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .download-indicator[data-leaving],
  :global(:root[data-reduce-motion="true"]) .pill,
  :global(:root[data-reduce-motion="true"]) .panel,
  :global(:root[data-reduce-motion="true"]) .disc[data-state="completed"] .disc-glyph,
  :global(:root[data-reduce-motion="true"]) .progress-spin {
    animation: none;
  }

  :global(:root[data-reduce-motion="true"]) .pill,
  :global(:root[data-reduce-motion="true"]) .pill-dismiss,
  :global(:root[data-reduce-motion="true"]) .icon-btn,
  :global(:root[data-reduce-motion="true"]) .progress-fill {
    transition: none;
  }
</style>
