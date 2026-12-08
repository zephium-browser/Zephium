<script lang="ts">
  import { untrack } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type {
    WorkContextItemKind,
    WorkContextPurpose,
    WorkContextSelectionV1,
    WorkFailureV1,
  } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { observe } from "$shared/lib/observe";
  import Icon from "$shared/ui/Icon";
  import {
    Alert02Icon,
    BrowserIcon,
    Cancel01Icon,
    CheckListIcon,
    CubeIcon,
    Doc01Icon,
    GlobalIcon,
    Note01Icon,
    Target01Icon,
  } from "../../lib/icons";
  import * as m from "$shared/i18n/messages";
  let {
    profile,
    selection,
    purpose,
    onreview,
    onremove,
  }: {
    profile: string;
    selection: WorkContextSelectionV1;
    purpose: WorkContextPurpose;
    /** Whether the admitted selection needs the reviewed-plan route. */
    onreview?: (required: boolean) => void;
    /** Takes one object, or with no id the whole selection, out of the request. */
    onremove?: (element?: string) => void;
  } = $props();
  const SHOWN = 2;
  type Item = { element: string; kind: WorkContextItemKind; title: string };
  let preview = $state.raw<
    | { kind: "pending" }
    | { kind: "admitted"; items: Item[]; review: boolean }
    | { kind: "refused"; error: WorkFailureV1 | "transport" }
  >({ kind: "pending" });
  const key = $derived(JSON.stringify([profile, purpose, selection]));
  $effect(() => {
    void key;
    const [owner, currentPurpose, current] = untrack(() => [profile, purpose, selection] as const);
    const lifetime = new AbortController();
    preview = { kind: "pending" };
    void (async () => {
      const result = await observe(
        Promise.resolve().then(() => commands.workContextPreview(owner, currentPurpose, current)),
        6000,
        lifetime.signal,
      );
      if (lifetime.signal.aborted) return;
      if (result.state !== "received") {
        preview = { kind: "refused", error: "transport" };
        onreview?.(false);
        return;
      }
      const value = result.value;
      if (value.kind !== "admitted") {
        preview = value;
        onreview?.(false);
        return;
      }
      const all = value.disclosure.items;
      const required = all.some((item) => item.visibility === "private");
      preview = {
        kind: "admitted",
        items: all
          .filter((item) => !item.implicit)
          .map(({ element, kind, title }) => ({ element, kind, title })),
        review: required && currentPurpose === "public_read",
      };
      onreview?.(required);
    })();
    return () => lifetime.abort();
  });
  const marks: Record<WorkContextItemKind, IconSvgElement> = {
    note: Note01Icon,
    task: CheckListIcon,
    object: CubeIcon,
    tab: BrowserIcon,
    objective: Target01Icon,
    artifact: Doc01Icon,
    subject: Target01Icon,
    finding: Doc01Icon,
    source: GlobalIcon,
    decision: CheckListIcon,
  };
  const items = $derived(preview.kind === "admitted" ? preview.items : []);
  const note = $derived(
    preview.kind === "admitted" && preview.review ? m.work_context_review_note() : undefined,
  );
  const rest = $derived(items.slice(SHOWN));
  const named = (item: Item) => item.title || m.work_env_untitled_tab();
  const failure = $derived.by(() => {
    if (preview.kind !== "refused") return null;
    switch (preview.error) {
      case "conflict":
        return m.work_context_stale();
      case "capacity":
        return m.work_context_too_large();
      default:
        return m.work_context_unavailable();
    }
  });
</script>

{#snippet chip(label: string, mark: IconSvgElement, element?: string)}
  <span class="chip" class:review={!!note} title={note ? `${label}. ${note}` : label}>
    <span class="mark" aria-hidden="true"><Icon icon={mark} size={14} /></span>
    <span class="label" dir="auto">{label}</span>
    {#if onremove}<button
        type="button"
        class="remove"
        aria-label={m.field_remove({ name: label })}
        onpointerdown={(event) => event.preventDefault()}
        onclick={() => onremove?.(element)}
        ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
      >{/if}
  </span>
{/snippet}

<!-- What goes with the ask: each object a chip, its mark and its name. -->
{#if failure || items.length}
  <span
    class="context-manifest"
    role="list"
    aria-label={items.length === 1
      ? m.work_context_using_one()
      : m.work_context_using({ count: items.length })}
  >
    {#if failure}
      <span role="listitem" class="failed">{@render chip(failure, Alert02Icon)}</span>
    {:else}
      {#each items.slice(0, SHOWN) as item (item.element)}
        <span role="listitem">{@render chip(named(item), marks[item.kind], item.element)}</span>
      {/each}
      {#if rest.length}<span role="listitem" class="more" title={rest.map(named).join(", ")}
          >+{rest.length}</span
        >{/if}
    {/if}
  </span>
{/if}

<style>
  .context-manifest {
    display: inline-flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
  }

  .context-manifest > span {
    display: inline-flex;
    min-inline-size: 0;
  }

  .chip {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    box-sizing: border-box;
    min-inline-size: 0;
    max-inline-size: 168px;
    block-size: 24px;
    padding-inline: 7px 9px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .failed .chip {
    max-inline-size: 260px;
  }

  .chip .mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 14px;
    block-size: 14px;
    transition: opacity var(--motion-instant) var(--ease-out);
  }

  .chip.review .mark,
  .failed .chip .mark {
    color: var(--color-warning);
  }

  .label {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The cross takes the mark's place, so nothing moves when it shows. */
  .chip .remove {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 4px;
    display: grid;
    place-items: center;
    inline-size: 20px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-swatch);
    background: transparent;
    color: var(--color-text);
    opacity: 0;
    cursor: default;
    transition: opacity var(--motion-instant) var(--ease-out);
  }

  .chip .remove:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  .chip:hover .remove,
  .chip .remove:focus-visible {
    opacity: 1;
  }

  .chip:hover:has(.remove) .mark,
  .chip:has(.remove:focus-visible) .mark {
    opacity: 0;
  }

  .more {
    flex: none;
    align-items: center;
    block-size: 24px;
    padding-inline: 7px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  @media (prefers-reduced-motion: reduce) {
    .chip .mark,
    .chip .remove {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.chip .mark, .chip .remove) {
    transition: none;
  }

  @media (forced-colors: active) {
    .chip,
    .more {
      border: 1px solid CanvasText;
    }
  }
</style>
