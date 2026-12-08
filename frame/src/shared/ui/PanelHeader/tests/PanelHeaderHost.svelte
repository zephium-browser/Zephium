<script lang="ts">
  import type { MenuEntry } from "$shared/ui/Menu";
  import { TooltipLayer } from "$shared/ui/Tooltip";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import PanelHeader from "../PanelHeader.svelte";

  let {
    more = [],
    back = false,
    onselect = () => {},
    onclose = () => {},
    onprimary = () => {},
    onback = () => {},
    onescape,
  }: {
    more?: MenuEntry[];
    back?: boolean;
    onselect?: (id: string) => void;
    onclose?: () => void;
    onprimary?: () => void;
    onback?: () => void;
    onescape?: () => void;
  } = $props();

  let query = $state("");
  const views: MenuEntry[] = [
    { kind: "item", id: "inbox", label: "Inbox" },
    { kind: "item", id: "today", label: "Today" },
  ];
</script>

<div
  role="presentation"
  style="inline-size: 360px; padding: 20px;"
  onkeydown={(event) => event.key === "Escape" && onclose()}
>
  <TooltipLayer>
    <PanelHeader
      title="Tasks"
      views={{ label: "Show", entries: views, onselect }}
      primary={{ icon: Add01Icon, label: "New task", shortcut: "⌘N", onclick: onprimary }}
      more={more.length ? { label: "More", entries: more, onselect } : undefined}
      {onclose}
      onback={back ? onback : undefined}
      backLabel="All notes"
      search={{
        label: "Search tasks",
        value: query,
        oninput: (value) => (query = value),
        onescape,
      }}
    />
  </TooltipLayer>
</div>
