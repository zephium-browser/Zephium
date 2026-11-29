<script lang="ts">
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { keyOf, optionFor, verbsFor, type Row } from "../lib/model";
  import type { InboxTriage } from "../lib/triage.svelte";
  import { allLabel, groupTitle } from "../lib/words";

  let {
    row,
    triage,
    current,
  }: {
    row: Extract<Row, { kind: "group" }>;
    triage: InboxTriage;
    current: boolean;
  } = $props();

  const uid = $props.id();
  let title = $derived(groupTitle(row.group, row.members));
  // The title already names who asks; the line under it only says what about.
  let about = $derived(row.members[0]?.task_title ?? row.members[0]?.area_name ?? null);
  let busy = $derived(row.members.some((item) => triage.sending(item) || triage.held(keyOf(item))));
  let selected = $derived(row.members.every((item) => triage.selected.has(keyOf(item))));
  // A group answers as one: each member by its own option of that kind. Native
  // re-checks every member and leaves the dangerous ones to be answered alone.
  let verbs = $derived(
    verbsFor(row.members).filter((verb) => verb !== "dismiss" || row.section !== "needs_you"),
  );
  let affirm = $derived(optionFor(row.members, "affirm"));
  let negate = $derived(optionFor(row.members, "negate"));

  let element: HTMLElement;
  $effect(() => {
    if (current && element && !element.contains(document.activeElement)) {
      const active = document.activeElement;
      if (!active || active === document.body || active.closest("[data-inbox-list]"))
        element.focus({ preventScroll: true });
      element.scrollIntoView({ block: "nearest" });
    }
  });
</script>

<div
  bind:this={element}
  class="group"
  role="group"
  aria-labelledby="{uid}-title"
  data-current={current || undefined}
  data-selected={selected || undefined}
  data-tool-focus={current || undefined}
  tabindex="-1"
  onfocusin={() => triage.point(row.key)}
  onpointerdown={() => triage.point(row.key)}
>
  <button
    type="button"
    class="fold"
    aria-expanded={row.open}
    aria-label={row.open ? m.inbox_group_collapse() : m.inbox_group_expand()}
    onclick={() => triage.fold(row)}
  >
    <span class="chevron" data-open={row.open || undefined}
      ><Icon icon={ArrowRight01Icon} size={13} /></span
    >
  </button>
  <div class="body">
    <h4 class="title" id="{uid}-title">{title}</h4>
    {#if about}<p class="source">{about}</p>{/if}
    {#if verbs.length}<div class="answers">
        {#if verbs.includes("affirm") && affirm}<Button
            size="compact"
            variant="primary"
            disabled={busy}
            onclick={() => void triage.batch("affirm", row.members)}>{allLabel(affirm)}</Button
          >{/if}
        {#if verbs.includes("negate") && negate}<Button
            size="compact"
            disabled={busy}
            onclick={() => void triage.batch("negate", row.members)}>{allLabel(negate)}</Button
          >{/if}
        {#if verbs.includes("dismiss")}<Button
            size="compact"
            variant="ghost"
            disabled={busy}
            onclick={() => void triage.batch("dismiss", row.members)}
            >{m.inbox_all({ label: m.inbox_option_dismiss() })}</Button
          >{/if}
      </div>{/if}
  </div>
</div>

<style>
  .group {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr);
    gap: 10px;
    padding: 10px 12px 10px 10px;
    border-radius: var(--radius-row);
    outline: none;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .group:hover {
    background: var(--row-hover);
  }

  .group[data-current] {
    background: var(--color-fill);
  }

  .group[data-selected] {
    background: var(--color-accent-soft);
  }

  .group:focus-visible {
    outline: none;
  }

  .fold {
    display: grid;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
    margin-block-start: -2px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--color-fill);
    color: var(--color-muted);
    cursor: default;
  }

  .fold:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .fold:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .chevron {
    display: grid;
    transition: rotate var(--motion-fast) var(--ease-out);
  }

  .chevron[data-open] {
    rotate: 90deg;
  }

  .chevron:dir(rtl) {
    scale: -1 1;
  }

  .body {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
  }

  .title {
    margin: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 550;
    line-height: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .source {
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .answers {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-block-start: 8px;
  }

  @media (forced-colors: active) {
    .group[data-current],
    .group[data-selected] {
      outline: 1px solid Highlight;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .group,
    .chevron {
      transition: none;
    }
  }
</style>
