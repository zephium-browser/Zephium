<script lang="ts">
  import {
    Cancel01Icon,
    Delete02Icon,
    Download04Icon,
    FolderOpenIcon,
    MusicNote01Icon,
    PauseIcon,
    PlayIcon,
    Refresh01Icon,
    DashboardSpeed01Icon,
    Settings02Icon,
    Video01Icon,
  } from "@hugeicons/core-free-icons";
  import { untrack } from "svelte";
  import type { PrismJobAction, PrismJobView, VideoPreset } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import EmptyState from "$shared/ui/EmptyState";
  import Field from "$shared/ui/Field";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import SearchField from "$shared/ui/SearchField";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import * as m from "$shared/i18n/messages";
  import FileGlyph from "./FileGlyph.svelte";
  import SegmentStrip from "./SegmentStrip.svelte";
  import Thumbnail from "./Thumbnail.svelte";
  import { prism, siteName } from "../lib/prism.svelte";
  import {
    PRISM_FILTERS,
    filterCounts,
    formatBytes,
    isAudioPreset,
    isRunning,
    jobLine,
    matchesFilter,
    matchesSearch,
    type PrismFilter,
  } from "../lib/prism-format";

  /** The Space whose downloads show; changing it reloads the list.
   *  `openSettings` opens Settings → Downloads. */
  let { profile, openSettings }: { profile: string; openSettings?: () => void } = $props();

  $effect(() => {
    void profile;
    prism.init();
    void prism.load();
  });

  let filter = $state<PrismFilter>("all");
  let query = $state("");
  let link = $state("");
  let linkBusy = $state(false);

  let all = $derived(prism.jobs());
  let counts = $derived(filterCounts(all));
  let shown = $derived(
    all.filter((job) => matchesFilter(job, filter) && matchesSearch(job, query)),
  );
  let anyRunning = $derived(all.some(isRunning));
  let anyPaused = $derived(all.some((job) => job.status === "paused"));
  let anyFinished = $derived(
    all.some((job) => ["completed", "failed", "cancelled"].includes(job.status)),
  );
  let tools = $derived(prism.tools());

  // ── Live speed: the Space's running jobs together ─────────────────────
  const SAMPLES = 48;
  const SAMPLE_MS = 1000;
  let running = $derived(all.filter(isRunning));
  let speed = $derived(running.reduce((sum, job) => sum + (job.speed_bps || 0), 0));
  let limit = $derived(prism.settings()?.speed_limit_kib ?? 0);
  let samples = $state<number[]>([]);
  let lastSample = 0;
  $effect(() => {
    const current = speed;
    untrack(() => {
      const now = Date.now();
      if (now - lastSample < SAMPLE_MS && samples.length) return;
      lastSample = now;
      samples = [...samples.slice(-(SAMPLES - 1)), current];
    });
  });
  /** A smooth line through the samples, and its filled area, in a 100×32 box. */
  let spark = $derived.by(() => {
    if (samples.length < 2) return null;
    const top = Math.max(...samples, 1);
    // The newest sample at the right edge; the line fills the width.
    const xs = samples.map((_, i) => (i / (samples.length - 1)) * 100);
    const ys = samples.map((value) => 30 - (value / top) * 24);
    const at = (list: number[], i: number) => (list[i] ?? 0).toFixed(2);
    let line = `M${at(xs, 0)} ${at(ys, 0)}`;
    for (let i = 1; i < samples.length; i += 1) {
      const mid = (((xs[i - 1] ?? 0) + (xs[i] ?? 0)) / 2).toFixed(2);
      line += ` C${mid} ${at(ys, i - 1)} ${mid} ${at(ys, i)} ${at(xs, i)} ${at(ys, i)}`;
    }
    const area = `${line} L${at(xs, samples.length - 1)} 32 L${at(xs, 0)} 32 Z`;
    return { line, area };
  });
  const rate = (bps: number) => `${formatBytes(bps)}/s`;
  /** "68.2" and "MB/s": the number set large, its unit small beside it. */
  function rateParts(bps: number) {
    const text = formatBytes(bps);
    const cut = text.lastIndexOf(" ");
    return cut < 0
      ? { value: text, unit: "/s" }
      : { value: text.slice(0, cut), unit: `${text.slice(cut + 1)}/s` };
  }
  let peak = $derived(Math.max(0, ...samples));

  const filterLabels: Record<PrismFilter, () => string> = {
    all: m.prism_filter_all,
    active: m.prism_filter_active,
    media: m.prism_filter_media,
    completed: m.prism_filter_completed,
    stopped: m.prism_filter_stopped,
  };

  const MEDIA_HOSTS =
    /(^|\.)(youtube\.com|youtu\.be|tiktok\.com|instagram\.com|facebook\.com|fb\.watch)$/i;
  function isMediaLink(raw: string) {
    try {
      return MEDIA_HOSTS.test(new URL(raw).hostname);
    } catch {
      return false;
    }
  }

  async function submitLink(event?: SubmitEvent) {
    event?.preventDefault();
    const url = link.trim();
    if (!url || linkBusy) return;
    linkBusy = true;
    try {
      const ok = isMediaLink(url) ? await prism.quickMedia(url, null) : await prism.startFile(url);
      if (ok) link = "";
    } finally {
      linkBusy = false;
    }
  }

  function chooseQuality() {
    const url = link.trim();
    if (!url) return;
    prism.openPicker({ url, site: "video", title: null, thumbnail_url: null }, null);
  }

  function act(job: PrismJobView, action: PrismJobAction) {
    void prism.act(job.id, action);
  }

  const nameOf = (job: PrismJobView) => job.page_title || job.file_name;
</script>

<section class="prism" aria-label={m.prism_manager_title()} aria-busy={prism.loading()}>
  {#if prism.failed() && !prism.loading()}
    <p class="notice" role="status">{m.prism_manager_unavailable()}</p>
  {:else}
    <div class="bento">
      <section class="card speed" aria-label={m.prism_speed_title()} data-live={running.length > 0}>
        <h2 class="speed-label">{m.prism_speed_title()}</h2>
        <p class="rate">
          <span class="rate-value">{rateParts(speed).value}</span>
          <span class="rate-unit">{rateParts(speed).unit}</span>
        </p>
        <svg class="spark" viewBox="0 0 100 32" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id="prism-spark-fill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" class="spark-stop-top" />
              <stop offset="1" class="spark-stop-bottom" />
            </linearGradient>
          </defs>
          {#if spark}<path class="spark-area" d={spark.area} /><path
              class="spark-line"
              d={spark.line}
            />{:else}<path class="spark-line idle" d="M0 31 L100 31" />{/if}
        </svg>
        <footer class="speed-foot">
          <span class="foot-item"
            ><Icon icon={DashboardSpeed01Icon} size={13} />{m.prism_speed_limit()}
            <strong>{limit ? rate(limit * 1024) : m.prism_speed_off()}</strong></span
          >
          <span class="foot-item">{m.prism_speed_peak()} <strong>{rate(peak)}</strong></span>
        </footer>
      </section>

      <section class="card grab" aria-label={m.prism_grab_title()}>
        <header class="card-head">
          <h2>{m.prism_grab_title()}</h2>
          <span class="tools" data-ready={tools?.ready === true}
            >{tools?.ready ? m.prism_tools_ready() : m.prism_tools_missing()}</span
          >
        </header>
        <form class="paste" onsubmit={(event) => void submitLink(event)}>
          <Field
            label={m.prism_paste_label()}
            labelHidden
            type="url"
            placeholder={m.prism_paste_placeholder()}
            spellcheck={false}
            autocomplete="off"
            bind:value={link}
          />
          <Button type="submit" variant="primary" pending={linkBusy} disabled={!link.trim()}
            >{m.prism_paste_download()}</Button
          >
        </form>
        <div class="grab-actions">
          <Button size="compact" disabled={!link.trim()} onclick={chooseQuality}
            >{m.prism_paste_quality()}</Button
          >
          {#if anyRunning}<Button
              size="compact"
              variant="ghost"
              onclick={() => void prism.bulk("pause_all")}>{m.prism_pause_all()}</Button
            >{/if}
          {#if anyPaused}<Button
              size="compact"
              variant="ghost"
              onclick={() => void prism.bulk("resume_all")}>{m.prism_resume_all()}</Button
            >{/if}
          <span class="spacer"></span>
          {#if openSettings}<Button size="compact" variant="ghost" onclick={openSettings}
              ><Icon icon={Settings02Icon} size={14} />{m.prism_download_settings()}</Button
            >{/if}
        </div>
      </section>
    </div>

    <section class="card queue" aria-label={m.prism_queue_title()}>
      <header class="card-head">
        <hgroup>
          <h2>{m.prism_queue_title()}</h2>
          {#if prism.spaceName()}<p class="queue-space">
              {m.prism_manager_space({ space: prism.spaceName() })}
            </p>{/if}
        </hgroup>
        {#if anyFinished}<Button
            size="compact"
            variant="ghost"
            onclick={() => void prism.bulk("clear_finished")}>{m.prism_clear_finished()}</Button
          >{/if}
      </header>
      <div class="filters">
        <SegmentedControl
          label={m.prism_filter_label()}
          size="compact"
          value={filter}
          options={PRISM_FILTERS.map((value) => ({
            value,
            label: `${filterLabels[value]()} ${counts[value]}`,
          }))}
          onchange={(value) => (filter = value as PrismFilter)}
        />
        <span class="search"
          ><SearchField label={m.prism_search()} size="page" bind:value={query} /></span
        >
      </div>

      {#if !shown.length && !prism.loading()}
        {#if all.length}<p class="notice" role="status">{m.prism_empty_filtered()}</p>
        {:else}<EmptyState title={m.prism_empty_title()} description={m.prism_empty()}>
            {#snippet icon()}<Icon icon={Download04Icon} size={22} />{/snippet}
          </EmptyState>{/if}
      {/if}

      <ul class="jobs">
        {#each shown as job (job.id)}
          {@const name = nameOf(job)}
          {@const audio = job.format_preset
            ? isAudioPreset(job.format_preset as VideoPreset)
            : false}
          <li data-status={job.status}>
            <span class="tile" aria-hidden="true">
              {#snippet glyph()}{#if job.kind === "media"}<Icon
                    icon={audio ? MusicNote01Icon : Video01Icon}
                    size={18}
                  />{:else}<FileGlyph
                    filename={job.file_name}
                    alert={job.status === "failed"}
                  />{/if}{/snippet}
              {#if job.thumbnail_url}<Thumbnail
                  url={job.thumbnail_url}
                  fallback={glyph}
                />{:else}{@render glyph()}{/if}
            </span>
            <span class="copy">
              <span class="name" title={name}>{name}</span>
              <span class="line">
                {#if job.media_site}<span class="site" data-site={job.media_site}
                    >{siteName(job.media_site)}</span
                  >{/if}{#if job.via_fallback}<span class="site" data-site="fallback"
                    >{m.prism_fallback_badge()}</span
                  >{/if}{jobLine(job)}
              </span>
              {#if job.status === "failed" && job.error_detail}<span
                  class="detail callout"
                  title={job.error_detail}
                  >{m.prism_job_error_detail({ detail: job.error_detail })}</span
                >{/if}
              {#if job.status !== "completed" && job.status !== "cancelled"}<SegmentStrip
                  {job}
                />{/if}
            </span>
            <span class="actions">
              {#if isRunning(job)}<IconButton
                  icon={PauseIcon}
                  label={m.prism_action_pause({ name })}
                  size={14}
                  buttonSize={26}
                  onclick={() => act(job, "pause")}
                />{/if}
              {#if job.status === "paused"}<IconButton
                  icon={PlayIcon}
                  label={m.prism_action_resume({ name })}
                  size={14}
                  buttonSize={26}
                  onclick={() => act(job, "resume")}
                />{/if}
              {#if job.status === "failed"}<IconButton
                  icon={Refresh01Icon}
                  label={m.prism_action_retry({ name })}
                  size={14}
                  buttonSize={26}
                  onclick={() => act(job, "resume")}
                />{/if}
              {#if isRunning(job) || job.status === "paused"}<IconButton
                  icon={Cancel01Icon}
                  label={m.prism_action_cancel({ name })}
                  size={14}
                  buttonSize={26}
                  onclick={() => act(job, "cancel")}
                />{/if}
              {#if job.status === "completed"}<IconButton
                  icon={Download04Icon}
                  label={m.prism_action_open({ name })}
                  size={14}
                  buttonSize={26}
                  onclick={() => act(job, "open_file")}
                /><IconButton
                  icon={FolderOpenIcon}
                  label={m.prism_action_reveal({ name })}
                  size={15}
                  buttonSize={26}
                  onclick={() => act(job, "show_in_folder")}
                />{/if}
              {#if !isRunning(job)}<IconButton
                  icon={Delete02Icon}
                  label={m.prism_action_remove({ name })}
                  size={15}
                  buttonSize={26}
                  onclick={() => act(job, "remove")}
                />{/if}
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</section>

<style>
  .prism {
    display: grid;
    align-content: start;
    gap: 12px;
    min-width: 0;
    margin-block-end: 24px;
  }

  .bento {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 12px;
  }

  /* Solid cards: the page shows through nothing. */
  .card {
    position: relative;
    display: grid;
    align-content: start;
    gap: 10px;
    min-width: 0;
    padding: 14px;
    overflow: hidden;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    background: var(--color-card);
  }

  .card-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .card-head h2 {
    flex: 1;
    margin: 0;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 600;
  }

  .speed {
    gap: 6px;
    padding-block-end: 12px;
  }

  .speed-label {
    margin: 0;
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  /* The page's one live number, set large; its unit small beside it. */
  .rate {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .rate-value {
    color: var(--color-text);
    font-size: 30px;
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 1.1;
  }

  .rate-unit {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .spark {
    display: block;
    width: 100%;
    height: 64px;
    margin-block: 4px 2px;
    overflow: visible;
  }

  .spark-stop-top {
    stop-color: var(--color-accent);
    stop-opacity: 0.38;
  }

  .spark-stop-bottom {
    stop-color: var(--color-accent);
    stop-opacity: 0;
  }

  .spark-area {
    fill: url("#prism-spark-fill");
  }

  .spark-line {
    fill: none;
    stroke: var(--color-accent);
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }

  .spark-line.idle {
    stroke: var(--color-border-strong);
  }

  .speed-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .foot-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-variant-numeric: tabular-nums;
  }

  .foot-item strong {
    color: var(--color-text);
    font-weight: 550;
  }

  .card-head hgroup {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .queue-space {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .grab-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .grab-actions :global(.ui-button) {
    gap: 6px;
  }

  .tools {
    padding: 2px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .tools[data-ready="true"] {
    background: var(--color-soft-mint-wash);
    color: var(--color-soft-mint-ink);
  }

  .spacer {
    flex: 1;
  }

  .paste {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .paste :global(.ui-field) {
    flex: 1;
    min-width: 0;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .search {
    flex: 1;
    min-width: 160px;
  }

  .notice {
    margin: 0;
    padding: 10px 8px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .jobs {
    display: grid;
    min-width: 0;
    gap: 1px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
    padding: 8px 6px 8px 8px;
    border-radius: var(--radius-row);
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  li:hover,
  li:focus-within {
    background: var(--row-hover);
  }

  .tile {
    display: grid;
    flex: none;
    place-items: center;
    width: 56px;
    height: 32px;
    overflow: hidden;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .copy {
    display: grid;
    flex: 1;
    gap: 3px;
    min-width: 0;
  }

  .name {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 500;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  li:is([data-status="failed"], [data-status="cancelled"]) .name {
    color: var(--color-muted);
  }

  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  li[data-status="failed"] .line {
    color: var(--color-danger);
  }

  .detail {
    overflow: hidden;
    color: var(--color-muted);
    font-family: var(--font-mono);
    font-size: 11px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .site {
    flex: none;
    padding: 0 6px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-capsule);
    background: var(--color-raised);
    color: var(--color-text);
    font-weight: 550;
  }

  .site[data-site="youtube"] {
    border-color: var(--color-soft-rose-edge);
    background: var(--color-soft-rose-wash);
    color: var(--color-soft-rose-ink);
  }

  .site[data-site="instagram"] {
    border-color: var(--color-soft-lilac-edge);
    background: var(--color-soft-lilac-wash);
    color: var(--color-soft-lilac-ink);
  }

  .site[data-site="tiktok"] {
    border-color: var(--color-soft-sky-edge);
    background: var(--color-soft-sky-wash);
    color: var(--color-soft-sky-ink);
  }

  .site[data-site="fallback"] {
    border-color: var(--color-soft-lemon-edge);
    background: var(--color-soft-lemon-wash);
    color: var(--color-soft-lemon-ink);
  }

  /* What failed, said once and plainly under the row. */
  .callout {
    padding: 4px 8px;
    border-inline-start: 2px solid var(--color-danger);
    border-radius: var(--radius-inset);
    background: var(--color-raised);
    white-space: normal;
  }

  .actions {
    display: flex;
    flex: none;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--motion-instant) var(--ease-smooth);
  }

  li:hover .actions,
  li:focus-within .actions,
  li:is([data-status="downloading"], [data-status="paused"], [data-status="failed"]) .actions {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    li,
    .actions {
      transition: none;
    }
  }
</style>
