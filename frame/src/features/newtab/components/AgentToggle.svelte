<script lang="ts">
  import AgentMark from "$shared/ui/AgentMark";
  import * as m from "$shared/i18n/messages";

  let { on, onchange }: { on: boolean; onchange: (on: boolean) => void } = $props();
</script>

<!-- The agent, at the field's end, named: pressed, what is typed goes to the
     agent rather than to a search, and its mark moves into the field. Tab in
     the field does the same. -->
<button
  type="button"
  class="toggle"
  tabindex="-1"
  aria-pressed={on}
  aria-label={m.desk_agent_ask()}
  aria-keyshortcuts="Tab"
  title={on ? m.desk_agent_search_key() : m.desk_agent_ask_key()}
  onpointerdown={(event) => event.preventDefault()}
  onclick={() => onchange(!on)}
>
  {#if !on}<AgentMark size={14} quiet />{/if}<span>{m.desk_field_agent()}</span>
</button>

<style>
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    block-size: 28px;
    padding-inline: 9px 11px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.01em;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .toggle:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  /* Pressed, it is tinted by the agent's own colour, never rimmed. */
  .toggle[aria-pressed="true"] {
    padding-inline: 12px;
    background: color-mix(in oklab, var(--color-agent-mark-deep) 34%, var(--color-fill));
    color: var(--color-text);
  }

  .toggle[aria-pressed="true"]:hover {
    background: color-mix(in oklab, var(--color-agent-mark-deep) 44%, var(--color-fill));
  }

  @media (prefers-reduced-motion: reduce) {
    .toggle {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .toggle {
    transition: none;
  }

  @media (forced-colors: active) {
    .toggle[aria-pressed="true"] {
      border: 1px solid CanvasText;
    }
  }
</style>
