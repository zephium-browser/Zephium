<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { CheckListIcon, ZapIcon } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { InboxBadge, InboxSession } from "$domain/inbox";
  import type { TodayCounts } from "$domain/tasks";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";

  let {
    current = null,
    rail = false,
    tasks = true,
    automations = { count: 0, needs: false },
    ontasks,
    onautomations,
  }: {
    /** Which of the two is open in the main view. */
    current?: "tasks" | "automations" | null;
    /** The folded column: icons alone, the dot on the icon. */
    rail?: boolean;
    /** The task layer is on. */
    tasks?: boolean;
    automations?: { count: number; needs: boolean };
    ontasks: () => void;
    onautomations: () => void;
  } = $props();

  // The counts native carries with each change; a private window has none, and
  // neither model loads before the column has drawn.
  let badge = $state.raw<InboxBadge | null>(null);
  let today = $state.raw<TodayCounts | null>(null);
  const owner = $derived(tabs.profile()?.kind === "incognito" ? null : tabs.profile()?.id);
  $effect(() => {
    const profile = owner;
    if (!profile) return;
    return untrack(() => {
      let live = true;
      let heard: { dispose: () => void }[] = [];
      void Promise.all([import("$domain/inbox"), import("$domain/tasks")])
        .then(([{ InboxBadge }, { TodayCounts }]) => {
          if (!live) return;
          const inbox = new InboxBadge(profile);
          const day = new TodayCounts(profile);
          heard = [inbox, day];
          badge = inbox;
          today = day;
          void inbox.start();
          void day.start();
        })
        .catch(() => {});
      return () => {
        live = false;
        for (const one of heard) one.dispose();
        badge = null;
        today = null;
      };
    });
  });
  // What waits on the person comes to Tasks: a decision is the dot, the day's
  // tasks the quiet count.
  const needs = $derived(badge?.value?.needs_you ?? 0);
  const due = $derived(today?.value ? today.value.today + today.value.overdue : 0);
  // Which of those decisions are automations', read only while there are any.
  const anyNeeds = $derived(needs > 0);
  let held = $state.raw<InboxSession | null>(null);
  $effect(() => {
    const profile = owner;
    if (!profile || !anyNeeds) return;
    return untrack(() => {
      let live = true;
      let session: InboxSession | null = null;
      void import("$domain/inbox")
        .then(({ InboxSession }) => {
          if (!live) return;
          session = new InboxSession(profile, "needs_you");
          held = session;
          void session.start();
        })
        .catch(() => {});
      return () => {
        live = false;
        session?.dispose();
        held = null;
      };
    });
  });
  const automationsWait = $derived(
    automations.needs || !!held?.items.some((item) => item.reason?.kind === "automation_run"),
  );
  const tasksLabel = $derived(
    [
      m.left_tasks(),
      needs ? m.left_waiting_on_you({ count: String(needs) }) : "",
      due ? m.left_tasks_due({ count: String(due) }) : "",
    ]
      .filter(Boolean)
      .join(", "),
  );
  const automationsLabel = $derived(
    [
      m.left_automations(),
      automationsWait ? m.left_automation_needs() : "",
      automations.count ? m.left_automations_count({ count: String(automations.count) }) : "",
    ]
      .filter(Boolean)
      .join(", "),
  );
</script>

{#snippet row(
  id: "tasks" | "automations",
  icon: IconSvgElement,
  name: string,
  label: string,
  count: number,
  dot: boolean,
  open: () => void,
)}
  {#if rail}<button
      type="button"
      class="rail-item system-glyph"
      data-plate
      title={label}
      aria-label={label}
      aria-current={current === id ? "page" : undefined}
      data-state={current === id ? "open" : undefined}
      onclick={open}
      ><Icon {icon} size={16} />{#if dot}<span class="dot" aria-hidden="true"></span>{/if}</button
    >{:else}<button
      type="button"
      class="system-row"
      data-left-row
      data-current={current === id || undefined}
      aria-label={label}
      aria-current={current === id ? "page" : undefined}
      onclick={open}
    >
      <span class="glyph" aria-hidden="true"><Icon {icon} size={16} /></span>
      <span class="name">{name}</span>
      <span class="end" aria-hidden="true"
        >{#if dot}<span class="dot"></span>{/if}{#if count}{#key count}<span class="count"
              >{count}</span
            >{/key}{/if}</span
      >
    </button>{/if}
{/snippet}

<div class="system" data-rail={rail || undefined} role="group" aria-label={m.left_system()}>
  {#if tasks}{@render row(
      "tasks",
      CheckListIcon,
      m.left_tasks(),
      tasksLabel,
      due,
      needs > 0,
      ontasks,
    )}{/if}
  {@render row(
    "automations",
    ZapIcon,
    m.left_automations(),
    automationsLabel,
    automations.count,
    automationsWait,
    onautomations,
  )}
</div>

<style>
  .system {
    display: flex;
    flex-direction: column;
    gap: var(--sidebar-row-gap);
  }

  .system[data-rail] {
    display: contents;
  }

  .system-row {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    block-size: 32px;
    padding-inline: 8px 6px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .system-row:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .system-row:active {
    background: var(--row-pressed);
  }

  .system-row[data-current] {
    background: var(--row-active);
    color: var(--color-row-current, var(--color-text));
    font-weight: var(--sidebar-row-weight-current);
  }

  .system-row:focus-visible {
    outline-offset: -2px;
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 16px;
    color: var(--color-muted);
  }

  .system-row[data-current] .glyph {
    color: var(--color-text);
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The slot is held, so the name never shifts when a count arrives. */
  .end {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    gap: 7px;
    min-inline-size: 20px;
  }

  .count {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    animation: arrive var(--motion-fast) var(--ease-out) both;
  }

  .dot {
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
  }

  .system-glyph {
    position: relative;
  }

  .system-glyph .dot {
    position: absolute;
    inset-block-start: 7px;
    inset-inline-end: 7px;
    box-shadow: 0 0 0 1.5px var(--sidebar-card, transparent);
  }

  @keyframes arrive {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .system-row {
      transition: none;
    }

    .count {
      animation: none;
    }
  }

  @media (forced-colors: active) {
    .dot {
      background: Highlight;
    }
  }
</style>
