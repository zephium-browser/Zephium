<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import type { Automation, AutomationRun, AutomationState } from "$domain/automations";
  import * as m from "$shared/i18n/messages";
  import { GLYPHS } from "../lib/glyph";
  import { nextWords, summaryWords, triggerWords } from "../lib/words";

  let {
    automation,
    phase,
    last,
    next,
    now,
    onopen,
  }: {
    automation: Automation;
    phase: AutomationState;
    last: AutomationRun | null;
    /** When Rust runs it next, once its list said. */
    next?: number | null;
    now: Date;
    onopen: () => void;
  } = $props();

  const trigger = $derived(automation.draft.trigger.trigger);
  const line = $derived(
    !last
      ? m.automation_not_run()
      : last.status === "waiting_on_you"
        ? m.automation_needs_answer()
        : summaryWords(last.summary),
  );
  const status = $derived(nextWords(trigger, phase, now, next));
</script>

<ListRow
  label={automation.draft.name}
  description={`${triggerWords(trigger)} · ${line}`}
  data-automation={automation.id}
  data-state={phase}
  aria-label={`${automation.draft.name}, ${triggerWords(trigger)}, ${status}`}
  onclick={onopen}
>
  {#snippet leading()}<span class="glyph" data-state={phase}
      ><Icon icon={GLYPHS[trigger.kind]} size={15} /></span
    >{/snippet}
  {#snippet trailing()}<span class="state" data-state={phase}>{status}</span>{/snippet}
</ListRow>

<style>
  .glyph {
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .glyph[data-state="paused"] {
    opacity: 0.6;
  }

  .state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .state[data-state="waiting"] {
    color: var(--color-accent);
    font-weight: 550;
  }

  .state[data-state="running"] {
    color: var(--color-text);
  }

  .state[data-state="paused"] {
    color: var(--color-faint);
  }
</style>
