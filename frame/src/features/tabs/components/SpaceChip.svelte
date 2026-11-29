<script lang="ts">
  import "$shared/ui/Menu/surface.css";
  import * as m from "$shared/i18n/messages";
  import { ArrowDown01Icon, Layers01Icon } from "@hugeicons/core-free-icons";
  import { uiCommands as ui } from "$domain/ui-commands";
  import Icon from "$shared/ui/Icon";
  import { tick, untrack } from "svelte";
  import SpaceGlyph from "./SpaceGlyph.svelte";
  import SpaceFlowBody from "./SpaceFlowBody.svelte";
  import * as requests from "../lib/space-requests.svelte";
  import { SpaceFlow } from "../lib/space-flow.svelte";

  let {
    glyphOnly = false,
    compact = false,
    onOpenChange,
  }: {
    glyphOnly?: boolean;
    compact?: boolean;
    onOpenChange?: (open: boolean) => void;
  } = $props();

  let loaded = $state(false);
  const load = () => (loaded = true);
  $effect(() => {
    if (!compact && flow.open) load();
  });

  let panel = $state<HTMLElement>();
  let chip = $state<HTMLButtonElement>();
  const flow = new SpaceFlow(
    (restore) => {
      if (!restore) return;
      chip?.focus();
      void tick().then(() => {
        if (!chip?.isConnected)
          document.querySelector<HTMLElement>(".browser-sidebar .space-chip")?.focus();
      });
    },
    () => !compact,
  );
  $effect(() => {
    onOpenChange?.(flow.open);
    return () => onOpenChange?.(false);
  });

  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "space.new" && command.id !== "space.edit") return;
    untrack(() => {
      if (!requests.claim(command.seq)) return;
      const kind = command.id === "space.new" ? "new" : "edit";
      if (compact) requests.openInColumn(kind);
      else requests.ask(kind);
    });
  });

  // Closing on the press, as every panel in the column does: a press anywhere
  // but the panel and the chip that toggles it, the rest of the bar included.
  $effect(() => {
    if (!flow.open) return;
    const outside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node) || !(panel?.contains(target) || chip?.contains(target)))
        flow.dismiss();
    };
    const away = () => flow.dismiss();
    // WebKit does not focus a pressed button, so Escape is heard window-wide.
    const escape = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.isComposing ||
        event.keyCode === 229 ||
        event.defaultPrevented
      )
        return;
      // The panel owns Escape ahead of the selection beneath it, regardless
      // of the order in which the window listeners were installed.
      event.preventDefault();
      event.stopPropagation();
      flow.escape();
    };
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("blur", away);
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("blur", away);
      window.removeEventListener("keydown", escape);
    };
  });
</script>

<div class="space-corner" data-under-panel role="presentation">
  <button
    bind:this={chip}
    type="button"
    class="space-chip"
    aria-haspopup="dialog"
    aria-expanded={flow.open}
    aria-label={m.space_open_switcher({ name: flow.active?.name ?? "" })}
    data-state={flow.open ? "open" : "closed"}
    title={flow.active?.name}
    data-glyph-only={glyphOnly}
    onpointerenter={load}
    onfocus={load}
    onclick={async () => {
      if (compact) return requests.openInColumn("list");
      if (flow.open) return flow.dismiss();
      flow.show();
      await tick();
      panel?.focus();
    }}
  >
    {#if flow.active?.icon}<SpaceGlyph
        icon={flow.active.icon}
        color={flow.active.color}
        size={18}
      />{:else}<Icon icon={Layers01Icon} size={18} />{/if}
    {#if !glyphOnly}<span class="space-name">{flow.active?.name ?? ""}</span>
      <span class="space-chevron"><Icon icon={ArrowDown01Icon} size={12} strokeWidth={2} /></span
      >{/if}
  </button>
  {#if !compact}<div
      bind:this={panel}
      class="ui-menu ui-disclosure-panel ui-popover space-panel sidebar-softens"
      role="dialog"
      tabindex="-1"
      aria-label={flow.editing
        ? m.space_edit_label({ name: flow.editing.name })
        : m.space_switcher()}
      data-open={flow.open}
      data-editing={flow.editing !== null || undefined}
      inert={!flow.open}
    >
      {#if loaded}<div class="space-panel-body"><SpaceFlowBody {flow} /></div>{/if}
    </div>{/if}
</div>

<style>
  .space-corner {
    position: relative;
    z-index: 21;
    flex: none;
  }

  .space-chip {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 36px;
    padding-inline: 10px 7px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: 600;
    letter-spacing: -0.01em;
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .space-chip:hover,
  .space-chip:focus-visible,
  .space-chip[data-state="open"] {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .space-chip:focus-visible {
    box-shadow: var(--row-rim);
  }

  .space-name {
    max-inline-size: 112px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .space-chevron {
    display: grid;
    flex: none;
    margin-inline-start: -3px;
    color: var(--color-faint);
    place-items: center;
    rotate: 180deg;
  }

  .space-chip[data-glyph-only="true"] {
    justify-content: center;
    inline-size: 36px;
    padding: 0;
  }

  .space-panel {
    inset-block: auto calc(100% + 8px);
    inset-inline: -52px auto;
    inline-size: calc(var(--sidebar-width, 320px) - 16px);
    min-width: 0;
    padding: 0;
    transform-origin: bottom center;
    background: var(--color-float);
    backdrop-filter: none;
  }

  /* The list scrolls inside the still material when it runs long; the
     editor keeps its own actions in view and scrolls only its body. */
  .space-panel-body {
    display: flex;
    flex-direction: column;
    max-height: min(560px, calc(100vh - 200px));
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: var(--menu-pad);
  }

  .space-panel[data-editing] .space-panel-body {
    overflow: hidden;
    padding: 0;
  }
</style>
