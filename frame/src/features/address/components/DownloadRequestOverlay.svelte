<script lang="ts">
  import type { Component } from "svelte";
  import { preferences } from "$domain/preferences";
  import { tabs } from "$domain/tabs";
  import { isCompact, isHidden } from "$session/sidebar-mode.svelte";
  import type { PageRequestView } from "$shared/ipc/bindings";

  /** The download permission card lives under the address field, which is
   *  out of view while the sidebar is hidden or folded to its rail, and has no
   *  room below it in the top bar, where it would spill over the tab row. In
   *  those shapes this centred copy keeps the question in front of the page
   *  until answered. */
  let RequestCard = $state.raw<Component<{
    tab: string;
    serial: number;
    request: PageRequestView;
  }> | null>(null);
  let request = $derived(tabs.activeTab()?.page_request ?? null);
  let serial = $derived(tabs.activeTab()?.page_request_serial ?? 0);
  let download = $derived(request?.kind === "download" ? request : null);
  let topBar = $derived(preferences.value("ui.tab-layout") === "horizontal");
  let show = $derived(download !== null && (topBar || isHidden() || isCompact()));

  $effect(() => {
    if (show && RequestCard === null)
      void import("./PageRequestCard.svelte").then(
        (module) => (RequestCard = module.default),
        () => {},
      );
  });
</script>

{#if show && download && RequestCard}
  <div class="download-request">
    {#key `${tabs.activeId()}:${serial}:${JSON.stringify(download)}`}
      <RequestCard tab={tabs.activeId()!} {serial} request={download} />
    {/key}
  </div>
{/if}

<style>
  .download-request {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: 85;
    width: min(380px, calc(100vw - 32px));
    padding: 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-card);
    background: var(--color-surface);
    box-shadow: var(--shadow-raise);
    transform: translate(-50%, -50%);
    animation: request-in var(--motion-base) var(--ease-emphasized) backwards;
  }

  .download-request :global(.page-request) {
    margin-block-start: 0;
    padding: 0;
    border-radius: 0;
    background: transparent;
  }

  @keyframes request-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .download-request {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .download-request {
    animation: none;
  }
</style>
