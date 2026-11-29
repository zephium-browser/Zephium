<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Delete02Icon } from "@hugeicons/core-free-icons";
  import type { AreaV1_Serialize as Area, SpaceView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import AreaGlyph from "$shared/ui/AreaGlyph";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import { choiceReady, disposalOf, holdsWork, type Choice } from "../lib/disposal";

  let {
    space,
    area,
    others,
    projects,
    system,
    desks,
    oncancel,
  }: {
    space: SpaceView;
    area: Area | null;
    /** The areas that could take what this one holds. */
    others: SpaceView[];
    /** Its live projects, or null while they are read or when the system is off. */
    projects: number | null;
    system: boolean;
    /** Desks are on, so deleting removes the area's desks too. */
    desks: boolean;
    oncancel: () => void;
  } = $props();

  let choice = $state<Choice>(null);
  let phase = $state<"choosing" | "deleting" | "finishing" | "refused" | "unknown">("choosing");
  const holding = $derived({
    tasks: system ? (area?.counts.open ?? 0) : 0,
    projects: projects ?? 0,
    pages: space.tabs,
  });
  const ready = $derived(choiceReady(choice, space.id, others));
  const target = $derived.by(() => {
    const picked = choice;
    return picked?.kind === "move" ? (others.find((one) => one.id === picked.to) ?? null) : null;
  });
  const busy = $derived(phase === "deleting" || phase === "finishing");

  const count = (n: number, one: () => string, many: (v: { count: string }) => string) =>
    n === 1 ? one() : many({ count: String(n) });
  const holds = $derived.by(() => {
    const parts = [
      holding.tasks ? count(holding.tasks, m.area_holds_task_one, m.area_holds_tasks) : null,
      holding.projects
        ? count(holding.projects, m.area_holds_project_one, m.area_holds_projects)
        : null,
      holding.pages ? count(holding.pages, m.area_holds_page_one, m.area_holds_pages) : null,
    ].filter((part) => part !== null);
    if (!parts.length) return m.area_holds_nothing();
    const list = new Intl.ListFormat(undefined, { type: "conjunction" }).format(parts);
    return m.area_holds({ list });
  });
  const confirmLabel = $derived(
    target
      ? m.area_delete_confirm_move({ name: target.name })
      : choice?.kind === "trash" && holdsWork(holding)
        ? m.area_delete_confirm_trash()
        : m.area_delete_confirm_plain(),
  );

  async function confirm() {
    const disposal = disposalOf(choice);
    if (!ready || !disposal || busy) return;
    phase = "deleting";
    const result = await tabs.deleteSpace(space.id, disposal);
    // Accepted is not gone: the editor leaves once the area leaves the list.
    if (result.outcome === "applied" || result.outcome === "no_op") phase = "deleting";
    else if (result.outcome === "deferred") phase = "finishing";
    else phase = result.outcome === "rejected" ? "refused" : "unknown";
  }

  const pick = (next: Choice) => {
    if (busy) return;
    choice = next;
    if (phase === "refused" || phase === "unknown") phase = "choosing";
  };
</script>

<div class="view-body">
  <p class="holds">{holds}</p>
  <p class="close">{desks ? m.area_delete_pages_desks() : m.area_delete_pages()}</p>

  <fieldset class="where" disabled={busy}>
    <legend class="where-head">{m.area_delete_where()}</legend>
    <div class="choices">
      {#each others as other (other.id)}
        <label
          class="choice"
          data-on={(choice?.kind === "move" && choice.to === other.id) || undefined}
        >
          <input
            type="radio"
            name="area-disposal"
            value={other.id}
            data-view-focus={other === others[0] || undefined}
            checked={choice?.kind === "move" && choice.to === other.id}
            onchange={() => pick({ kind: "move", to: other.id })}
          />
          <span class="choice-mark"
            >{#if other.icon}<AreaGlyph
                icon={other.icon}
                color={other.color}
                size={14}
              />{:else}<span class="choice-dot" data-space-hue={other.color}></span>{/if}</span
          >
          <span class="choice-name">{m.area_delete_move_to({ name: other.name })}</span>
        </label>
      {/each}
      <label class="choice" data-on={choice?.kind === "trash" || undefined}>
        <input
          type="radio"
          name="area-disposal"
          value="trash"
          checked={choice?.kind === "trash"}
          onchange={() => pick({ kind: "trash" })}
        />
        <span class="choice-mark"><Icon icon={Delete02Icon} size={14} /></span>
        <span class="choice-text">
          <span class="choice-name">{m.area_delete_trash()}</span>
          <span class="choice-hint">{m.area_delete_trash_hint()}</span>
        </span>
      </label>
    </div>
  </fieldset>

  <div aria-live="polite" class="status">
    {#if phase === "finishing"}<p class="quiet">{m.area_delete_finishing()}</p>
    {:else if phase === "refused"}<p class="problem">
        {m.area_delete_refused({ name: space.name })}
      </p>
    {:else if phase === "unknown"}<p class="problem">
        {m.area_delete_unknown({ name: space.name })}
      </p>{/if}
  </div>
</div>

<div class="foot">
  <Button size="compact" variant="secondary" disabled={busy} onclick={oncancel}
    >{m.space_cancel()}</Button
  >
  <Button
    size="compact"
    variant="danger"
    pending={busy}
    disabled={!ready}
    onclick={() => void confirm()}>{ready ? confirmLabel : m.area_delete_choose()}</Button
  >
</div>

<style>
  .view-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 6px 12px 8px;
  }

  .holds {
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 18px;
  }

  .close {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .where {
    min-width: 0;
    margin: 8px 0 0;
    padding: 0;
    border: 0;
  }

  .where-head {
    padding: 0 2px 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .choices {
    display: flex;
    flex-direction: column;
    max-block-size: 220px;
    overflow-y: auto;
    margin-inline: -4px;
  }

  .choice {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 32px;
    padding: 4px 8px;
    border-radius: var(--radius-inset);
    color: var(--color-text);
    font-size: var(--text-body);
    transition: background-color var(--motion-instant) var(--ease-out);
  }

  .choice:hover {
    background: var(--row-hover);
  }

  .choice[data-on] {
    background: var(--row-active);
  }

  .choice:has(input:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  /* The row is the control; the input stays for the keyboard and the reader. */
  .choice input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
  }

  .choice-mark {
    display: grid;
    flex: none;
    inline-size: 16px;
    color: var(--color-muted);
    place-items: center;
  }

  .choice-dot {
    inline-size: 8px;
    block-size: 8px;
    border-radius: 50%;
    background: var(--space-hue);
  }

  .choice-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .choice-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .choice-hint {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 15px;
  }

  .status:empty {
    display: none;
  }

  .quiet {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .problem {
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .foot {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
    padding: 10px 12px 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .choice {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .choice[data-on] {
      outline: 2px solid Highlight;
    }
  }
</style>
