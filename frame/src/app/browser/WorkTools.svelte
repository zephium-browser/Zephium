<script lang="ts">
  import { onMount } from "svelte";
  import { layout } from "$domain/layout";
  import { preferences } from "$domain/preferences";
  import { loadToolSlot } from "$features/tools";
  import type { ToolKind } from "$shared/ipc/bindings";
  import { isComposing } from "$shared/lib/keyboard";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";

  let { profile }: { profile: string } = $props();

  // Tasks already has a panel on the canvas.
  const titles = {
    notes: m.tool_notes,
    ai: m.tool_zephium,
    bookmarks: m.tool_bookmarks,
    history: m.browser_history_title,
    downloads: m.browser_downloads_title,
    time: m.tool_time,
  } satisfies Record<Exclude<ToolKind, "tasks">, () => string>;
  type Panel = keyof typeof titles;
  const isPanel = (kind: unknown): kind is Panel =>
    typeof kind === "string" && Object.hasOwn(titles, kind);
  let panel = $state<Panel | null>(null);
  let host = $state<HTMLElement>();
  let previous: HTMLElement | null = null;

  function requested(event: Event) {
    const kind = (event as CustomEvent<unknown>).detail;
    if (kind === "tasks") {
      previous = null;
      panel = null;
      return;
    }
    if (!isPanel(kind) || !preferences.commandOffered(`tool.${kind}`)) return;
    if (!panel && document.activeElement instanceof HTMLElement) previous = document.activeElement;
    panel = kind;
  }
  onMount(() => {
    window.addEventListener("zephium:work-tool", requested);
    return () => window.removeEventListener("zephium:work-tool", requested);
  });
  $effect(() => {
    if (panel && !preferences.commandOffered(`tool.${panel}`)) close();
  });

  function close() {
    if (host?.contains(document.activeElement) && previous?.isConnected)
      previous.focus({ preventScroll: true });
    panel = null;
    previous = null;
  }
  function keydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || isComposing(event)) return;
    // The assistant handles Escape in its own sheet and composer first.
    if (host?.querySelector('[data-assist], [aria-haspopup][aria-expanded="true"]')) return;
    event.preventDefault();
    close();
  }
  function focus(node: HTMLElement) {
    node.focus({ preventScroll: true });
  }
</script>

<!-- A native pane sits above the frame. Wait for it to leave before taking focus. -->
{#if panel && !layout.workPane()}
  {@const kind = panel}
  {#key kind}
    <div
      class="work-tool"
      role="dialog"
      aria-label={titles[kind]()}
      tabindex="-1"
      bind:this={host}
      use:focus
      onkeydown={keydown}
    >
      <LazyView
        loader={loadToolSlot}
        loadingLabel={m.panel_loading()}
        failureLabel={m.panel_load_failed()}
        retryLabel={m.surface_retry()}
        >{#snippet children(Slot)}
          <Slot tool={kind} {profile} onclose={close} />
        {/snippet}</LazyView
      >
    </div>
  {/key}
{/if}

<style>
  .work-tool {
    position: absolute;
    z-index: 20;
    inset-block: 48px 80px;
    inset-inline-start: 8px;
    inline-size: min(372px, calc(100% - 16px));
    display: flex;
    min-inline-size: 0;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background: var(--color-chrome);
    box-shadow: var(--shadow-overlay);
    color: var(--color-text);
  }
</style>
