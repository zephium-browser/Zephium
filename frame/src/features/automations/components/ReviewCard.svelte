<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onMount } from "svelte";
  import Button from "$shared/ui/Button";
  import Chip from "$shared/ui/Chip";
  import Field from "$shared/ui/Field";
  import TextArea from "$shared/ui/TextArea";
  import Icon from "$shared/ui/Icon";
  import type { AutomationDraft, TriggerV1 } from "$shared/ipc/bindings";
  import { NAME_LIMIT, watchable, type AutomationProposal } from "$domain/automations";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import { GLYPHS } from "../lib/glyph";
  import { reachWords, triggerWords } from "../lib/words";
  import RunPlace from "./RunPlace.svelte";
  import WhenEditor from "./WhenEditor.svelte";

  let {
    proposal,
    desks,
    desk = null,
    mode = "new",
    enabled = true,
    busy = false,
    refusal = null,
    onconfirm,
    oncancel,
  }: {
    proposal: AutomationProposal;
    desks: readonly { id: string; label: string }[];
    /** The desk it runs on unless the person picks another. */
    desk?: string | null;
    mode?: "new" | "edit";
    /** Whether an edited automation stays on; a new one is turned on by this card. */
    enabled?: boolean;
    busy?: boolean;
    /** Why native refused the last confirm, in words. */
    refusal?: string | null;
    onconfirm: (draft: AutomationDraft) => void;
    oncancel: () => void;
  } = $props();

  const uid = $props.id();
  // svelte-ignore state_referenced_locally
  let name = $state(proposal.name);
  // svelte-ignore state_referenced_locally
  let trigger = $state.raw<TriggerV1>(proposal.trigger.trigger);
  // svelte-ignore state_referenced_locally
  let instruction = $state(proposal.recipe.instruction);
  // svelte-ignore state_referenced_locally
  let chosen = $state(
    desks.some((one) => one.id === proposal.recipe.desk)
      ? proposal.recipe.desk
      : (desk ?? desks[0]?.id ?? ""),
  );
  let editing = $state(false);
  let card = $state<HTMLElement>();

  const when = $derived(triggerWords(trigger));
  const reach = $derived(reachWords(trigger, proposal.grants));
  const missing = $derived(
    !name.trim()
      ? m.automation_missing_name()
      : !instruction.trim()
        ? m.automation_missing_what()
        : !desks.some((one) => one.id === chosen)
          ? m.automation_missing_desk()
          : trigger.kind === "page_change" && !watchable(trigger.url)
            ? m.automation_page_invalid()
            : null,
  );

  onMount(() => card?.focus({ preventScroll: true }));

  function confirm() {
    if (missing || busy) return;
    onconfirm({
      name: name.trim().slice(0, NAME_LIMIT),
      enabled: mode === "new" ? true : enabled,
      trigger: { version: "v1", trigger },
      recipe: { version: "v1", instruction: instruction.trim(), desk: chosen },
      location: "local",
      grants: proposal.grants,
    });
  }

  function keydown(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event)) return;
    if (event.key === "Enter" && (IS_MAC ? event.metaKey : event.ctrlKey)) {
      event.preventDefault();
      confirm();
    } else if (event.key === "Escape") {
      event.preventDefault();
      oncancel();
    }
  }
</script>

<!-- Nothing it describes starts until the person turns it on: this card is the approval. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="review"
  aria-labelledby={`${uid}-title`}
  tabindex="-1"
  bind:this={card}
  onkeydown={keydown}
>
  <header>
    <span class="glyph"><Icon icon={GLYPHS[trigger.kind]} size={16} /></span>
    <div class="heading">
      <h2 id={`${uid}-title`}>
        {mode === "new" ? m.automation_review_new() : m.automation_review_edit()}
      </h2>
      <p>{mode === "new" ? m.automation_review_lede() : m.automation_review_edit_lede()}</p>
    </div>
  </header>

  <dl>
    <div class="row">
      <dt>{m.automation_name()}</dt>
      <dd class="name">
        <Field label={m.automation_name()} labelHidden maxlength={NAME_LIMIT} bind:value={name} />
      </dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_when()}</dt>
      <dd>
        <div class="value">
          <span class="sentence">{when}</span>
          <Button
            variant="ghost"
            size="compact"
            aria-expanded={editing}
            aria-controls={`${uid}-when`}
            onclick={() => (editing = !editing)}
            >{editing ? m.automation_done() : m.automation_when_change()}</Button
          >
        </div>
        {#if editing}<div id={`${uid}-when`} class="editor">
            <WhenEditor {trigger} onchange={(next) => (trigger = next)} />
          </div>{/if}
      </dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_what()}</dt>
      <dd class="what">
        <TextArea
          label={m.automation_row_what()}
          labelHidden
          rows={2}
          dir="auto"
          maxlength={4096}
          bind:value={instruction}
        />
      </dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_where()}</dt>
      <dd>
        {#if desks.length}<div class="desk" role="group" aria-label={m.automation_desk()}>
            {#each desks as one (one.id)}<Chip
                size="compact"
                label={one.label}
                selected={one.id === chosen}
                onclick={() => (chosen = one.id)}
              />{/each}
          </div>{:else}<p class="quiet">{m.automation_no_desk()}</p>{/if}
      </dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_can()}</dt>
      <dd>
        <ul class="reach">
          {#each reach as line (line)}<li>{line}</li>{/each}
        </ul>
      </dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_results()}</dt>
      <dd><p>{m.automation_results_where()}</p></dd>
    </div>
    <div class="row">
      <dt>{m.automation_row_runs()}</dt>
      <dd><RunPlace /></dd>
    </div>
  </dl>

  <footer>
    <p class="note" role={refusal ? "alert" : undefined} class:refused={!!refusal}>
      {refusal ?? missing ?? (mode === "new" ? m.automation_nothing_yet() : "")}
    </p>
    <div class="actions">
      <Button variant="ghost" onclick={oncancel}>{m.automation_cancel()}</Button>
      <Button
        variant="primary"
        disabled={!!missing}
        pending={busy}
        shortcut={IS_MAC ? ["⌘", "↩"] : ["Ctrl", "Enter"]}
        aria-keyshortcuts={IS_MAC ? "Meta+Enter" : "Control+Enter"}
        onclick={confirm}>{mode === "new" ? m.automation_turn_on() : m.automation_save()}</Button
      >
    </div>
  </footer>
</section>

<style>
  .review {
    display: grid;
    gap: 4px;
    padding: 16px 16px 12px;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-card);
    outline: none;
    container-type: inline-size;
    animation: review-in var(--motion-base) var(--ease-out);
  }

  .review:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  header {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding-block-end: 8px;
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-row);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }

  .heading {
    display: grid;
    gap: 2px;
  }

  h2 {
    margin: 0;
    font-size: var(--text-card-title);
    font-weight: 600;
    line-height: 20px;
  }

  header p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  dl {
    display: grid;
    margin: 0;
  }

  .row {
    display: grid;
    grid-template-columns: 112px minmax(0, 1fr);
    gap: 12px;
    align-items: baseline;
    padding-block: 10px;
    border-block-start: 1px solid var(--color-border);
  }

  @container (max-width: 400px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
      gap: 6px;
    }
  }

  dt {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 500;
  }

  dd {
    display: grid;
    gap: 10px;
    min-inline-size: 0;
    margin: 0;
    font-size: var(--text-body);
    line-height: 19px;
  }

  dd p {
    margin: 0;
  }

  .name {
    align-self: center;
  }

  .value {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-block: -4px;
  }

  .sentence {
    font-weight: 500;
  }

  .editor {
    padding: 10px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .what {
    margin-block: -6px;
  }

  .desk {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-block: -2px;
  }

  .quiet {
    color: var(--color-muted);
  }

  .reach {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 16px;
    padding-block-start: 12px;
    border-block-start: 1px solid var(--color-border);
  }

  .note {
    flex: 1 1 200px;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .note.refused {
    color: var(--color-danger);
  }

  .actions {
    display: flex;
    gap: 6px;
    margin-inline-start: auto;
  }

  @media (width <= 520px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
      gap: 6px;
    }
  }

  @keyframes review-in {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .review {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .review {
    animation: none;
  }
</style>
