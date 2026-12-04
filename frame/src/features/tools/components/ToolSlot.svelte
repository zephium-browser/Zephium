<script lang="ts">
  import { untrack, type Component } from "svelte";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import type { ToolKind } from "$session/tools.svelte";
  import { tools, type PanelHostProps } from "../components/tool-views";
  import { toolSession, editTool, type ToolViewState } from "$session/tool-drafts.svelte";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import "./tools.css";
  let {
    tool,
    profile,
    profileName,
    onclose,
  }: {
    tool: ToolKind;
    profile: string;
    profileName?: string;
    onclose: () => void;
  } = $props();
  let view = $state<Component<PanelHostProps> | null>(null);
  let session = $state<ToolViewState | null>(null);
  let failed = $state(false);
  let attempt = $state(0);
  /** Account, Needs you and Automations keep no drafts: they open on what is true now. */
  const own = $state<ToolViewState>({
    query: "",
    filter: "all",
    title: "",
    draft: "",
    composing: false,
    submitted: false,
    scrollTop: 0,
  });
  $effect(() => {
    const kind = tool;
    const owner = profile;
    void attempt;
    let live = true;
    view = null;
    failed = false;
    session = untrack(() =>
      kind === "account" || kind === "inbox" || kind === "automations"
        ? own
        : toolSession(owner, kind),
    );
    void tools[kind]
      .load()
      .then((module) => {
        // Each view is drawn only for its own kind.
        if (live) view = module.default as Component<PanelHostProps>;
      })
      .catch(() => {
        if (live) failed = true;
      });
    return () => {
      live = false;
    };
  });
  const meta = $derived(tools[tool]);
</script>

{#if view && session}{@const View = view}<View
    {tool}
    {profile}
    state={session}
    {profileName}
    {onclose}
    edit={(patch: Partial<ToolViewState>) => {
      if (session) editTool(session, patch);
    }}
  />
{:else}<section class="shared-tool" data-tool={tool} aria-label={meta.title()} aria-busy={!failed}>
    <!-- The header is there at once; the body waits at its final height. -->
    <header class="shared-tool-header">
      <span class="shared-tool-icon"><Icon icon={meta.icon} size={16} /></span>
      <h2>{meta.title()}</h2>
      <IconButton icon={Cancel01Icon} label={m.tool_close()} onclick={onclose} />
    </header>
    {#if failed}<div class="tool-load-state" role="alert">
        <p>{m.tool_load_failed()}</p>
        <button type="button" data-tool-focus onclick={() => attempt++}>{m.panel_retry()}</button>
      </div>
    {:else}<div class="tool-skeleton" role="status" aria-label={m.panel_loading()}>
        {#each [72, 56, 64, 48, 60, 52] as width, index (index)}<span
            class="tool-skeleton-row"
            style:--row={`${width}%`}
          ></span>{/each}
      </div>{/if}
  </section>{/if}

<style>
  .tool-load-state p {
    margin: 0;
  }

  .tool-load-state button {
    justify-self: center;
    padding: 6px 12px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    cursor: default;
  }

  .tool-load-state button:hover {
    background: var(--color-fill-hover);
  }

  .tool-load-state button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  /* Rows at the height the list will have, still: nothing shimmers. */
  .tool-skeleton {
    display: grid;
    align-content: start;
    gap: 4px;
    padding: 4px 12px;
    animation: tool-skeleton-in var(--motion-fast) var(--ease-out) both;
  }

  .tool-skeleton-row {
    display: block;
    block-size: 36px;
    border-radius: var(--radius-row);
    background: linear-gradient(to right, var(--color-fill) var(--row), transparent var(--row));
    opacity: 0.6;
  }

  @keyframes tool-skeleton-in {
    from {
      opacity: 0;
    }
  }
</style>
