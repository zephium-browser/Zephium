<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import {
    CheckListIcon,
    Download01Icon,
    HourglassIcon,
    Note01Icon,
    ZapIcon,
  } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import * as tools from "$session/tools.svelte";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import IconButton from "$shared/ui/IconButton";

  let {
    automations,
    automationsOpen = false,
    system = true,
  }: {
    /** Automations opens as a page of its own. */
    automations?: () => void;
    automationsOpen?: boolean;
    /** Tasks and Automations belong to the system; a private window has neither. */
    system?: boolean;
  } = $props();

  type Entry = {
    id: string;
    icon: IconSvgElement;
    label: string;
    command?: string;
    open: (event: Event) => void;
    current: boolean;
  };
  const toggle = (kind: tools.ToolKind) => (event: Event) =>
    tools.toggle(kind, { opener: event.currentTarget as HTMLElement });

  const keysFor = (command: string | undefined) => {
    if (!command) return undefined;
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
  };

  const entries = $derived.by((): Entry[] => {
    const active = tools.activeTool();
    const list: Entry[] = [];
    if (system && preferences.enabled("tasks"))
      list.push({
        id: "tasks",
        icon: CheckListIcon,
        label: m.tool_tasks(),
        command: "tool.tasks",
        open: toggle("tasks"),
        current: active === "tasks",
      });
    if (system && automations)
      list.push({
        id: "automations",
        icon: ZapIcon,
        label: m.left_automations(),
        open: () => automations?.(),
        current: automationsOpen,
      });
    if (preferences.enabled("notes"))
      list.push({
        id: "notes",
        icon: Note01Icon,
        label: m.tool_notes(),
        command: "tool.notes",
        open: toggle("notes"),
        current: active === "notes",
      });
    if (preferences.enabled("time"))
      list.push({
        id: "time",
        icon: HourglassIcon,
        label: m.tool_time_focus(),
        command: "tool.time",
        open: toggle("time"),
        current: active === "time",
      });
    list.push({
      id: "downloads",
      icon: Download01Icon,
      label: m.menu_downloads(),
      command: "tool.downloads",
      open: toggle("downloads"),
      current: active === "downloads",
    });
    return list;
  });
</script>

<!-- The tools, one press from anywhere: each opens beside the left side. -->
<div class="tool-strip" role="toolbar" aria-label={m.shell_tools()}>
  {#each entries as entry (entry.id)}
    <IconButton
      icon={entry.icon}
      label={entry.label}
      shortcut={keysFor(entry.command)}
      size={16}
      buttonSize={30}
      active={entry.current}
      aria-pressed={entry.current}
      data-tool={entry.id}
      onclick={entry.open}
    />
  {/each}
</div>

<style>
  .tool-strip {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: space-between;
    min-inline-size: 0;
    color: var(--color-muted);
  }
</style>
