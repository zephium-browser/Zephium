<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { untrack } from "svelte";
  import {
    CheckListIcon,
    Download01Icon,
    HourglassIcon,
    Note01Icon,
    ZapIcon,
  } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { InboxBadge } from "$domain/inbox";
  import * as tools from "$session/tools.svelte";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { tabs } from "$domain/tabs";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import IconButton from "$shared/ui/IconButton";

  let {
    system = true,
  }: {
    /** Tasks and Automations belong to the system; a private window has neither. */
    system?: boolean;
  } = $props();

  type Entry = {
    id: tools.ToolKind;
    icon: IconSvgElement;
    label: string;
    command?: string;
    /** Tools that open under it: Tasks holds what needs you. */
    holds?: tools.ToolKind;
  };

  const keysFor = (command: string | undefined) => {
    if (!command) return undefined;
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
  };

  const entries = $derived.by((): Entry[] => {
    const list: Entry[] = [];
    if (system && preferences.enabled("tasks"))
      list.push({
        id: "tasks",
        icon: CheckListIcon,
        label: m.tool_tasks(),
        command: "tool.tasks",
        holds: "inbox",
      });
    if (system) list.push({ id: "automations", icon: ZapIcon, label: m.left_automations() });
    if (preferences.enabled("notes"))
      list.push({ id: "notes", icon: Note01Icon, label: m.tool_notes(), command: "tool.notes" });
    if (preferences.enabled("time"))
      list.push({
        id: "time",
        icon: HourglassIcon,
        label: m.tool_time_focus(),
        command: "tool.time",
      });
    list.push({
      id: "downloads",
      icon: Download01Icon,
      label: m.menu_downloads(),
      command: "tool.downloads",
    });
    return list;
  });

  // What waits on the person, as native counts it with each Inbox change.
  let badge = $state.raw<InboxBadge | null>(null);
  const owner = $derived(
    system && tabs.profile()?.kind !== "incognito" ? tabs.profile()?.id : undefined,
  );
  $effect(() => {
    const profile = owner;
    if (!profile) return;
    return untrack(() => {
      let live = true;
      let heard: InboxBadge | null = null;
      void import("$domain/inbox")
        .then(({ InboxBadge }) => {
          if (!live) return;
          heard = badge = new InboxBadge(profile);
          void heard.start();
        })
        .catch(() => {});
      return () => {
        live = false;
        heard?.dispose();
        badge = null;
      };
    });
  });
  const waiting = $derived(badge?.value?.needs_you ?? 0);
  const waitingWords = $derived(
    waiting === 1 ? m.shell_needs_you_one() : m.shell_needs_you_many({ count: String(waiting) }),
  );
  const isCurrent = (entry: Entry, active: tools.ToolKind | null) =>
    active !== null && (active === entry.id || active === entry.holds);

  function open(entry: Entry, event: MouseEvent) {
    const opener = event.currentTarget as HTMLElement;
    const active = tools.activeTool();
    if (isCurrent(entry, active)) tools.close();
    else tools.open(entry.id, { opener });
  }
</script>

<!-- The tools, one press from anywhere: each opens in the sidebar's place. -->
<div class="tool-strip" role="toolbar" aria-orientation="vertical" aria-label={m.shell_tools()}>
  {#each entries as entry (entry.id)}
    {@const current = isCurrent(entry, tools.activeTool())}
    {@const count = entry.holds ? waiting : 0}
    {@const keys = keysFor(entry.command)}
    <span class="tool" data-morph={`tool:${entry.id}`}>
      <IconButton
        icon={entry.icon}
        label={count > 0 ? `${entry.label}, ${waitingWords}` : entry.label}
        title={[entry.label, keys && `(${keys})`, count > 0 && `· ${waitingWords}`]
          .filter(Boolean)
          .join(" ")}
        size={17}
        buttonSize={34}
        active={current}
        data-tool={entry.id}
        onclick={(event) => open(entry, event)}
      />
      {#if count > 0}<span class="count" aria-hidden="true">{count > 99 ? "99+" : count}</span>{/if}
    </span>
  {/each}
</div>

<style>
  .tool-strip {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    color: var(--color-muted);
  }

  .tool {
    position: relative;
    display: grid;
  }

  /* A quiet count on the tool's corner, in the column's own ink. */
  .count {
    position: absolute;
    inset-block-start: 1px;
    inset-inline-end: -2px;
    min-inline-size: 15px;
    block-size: 15px;
    padding-inline: 4px;
    box-sizing: border-box;
    border-radius: var(--radius-capsule);
    background: var(--color-text);
    color: var(--color-page);
    font-size: 10px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    line-height: 15px;
    text-align: center;
    pointer-events: none;
  }

  @media (forced-colors: active) {
    .count {
      border: 1px solid CanvasText;
    }
  }
</style>
