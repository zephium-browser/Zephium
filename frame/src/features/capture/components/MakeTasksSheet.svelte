<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onMount, tick, untrack } from "svelte";
  import { AreasSession } from "$domain/areas";
  import { ProjectsSession, TaskWrites } from "$domain/tasks";
  import * as m from "$shared/i18n/messages";
  import type { MakeTasksSource, ResourceError } from "$shared/ipc/bindings";
  import { IS_MAC } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import Checkbox from "$shared/ui/Checkbox";
  import Select from "$shared/ui/Select";
  import { itemsFrom, makeTasksIntent, type Home } from "../lib/make-tasks";
  import { failureWords } from "../lib/words";

  let {
    profile,
    titles,
    source,
    home: initial = { area: null, project: null },
    related = [],
    onclose,
    ondone,
  }: {
    profile: string;
    /** The list items Rust extracted from the result, in order. */
    titles: readonly string[];
    source: MakeTasksSource;
    /** Defaults to the source task's own area and project. */
    home?: Home;
    related?: readonly string[];
    onclose: () => void;
    ondone?: (count: number) => void;
  } = $props();

  const uid = $props.id();
  let items = $state(untrack(() => itemsFrom(titles)));
  let home = $state<Home>(untrack(() => ({ ...initial })));
  let owner = $state<"you" | "agent">("you");
  let phase = $state<
    | { kind: "idle" }
    | { kind: "saving" }
    | { kind: "unconfirmed" }
    | { kind: "failed"; error: ResourceError }
  >({ kind: "idle" });
  let count = $derived(items.filter((item) => item.on && item.title.trim()).length);
  const areas = untrack(() => new AreasSession(profile));
  const projects = untrack(() => new ProjectsSession(profile));
  const writes = untrack(() => new TaskWrites(profile));

  let places = $derived([
    { value: "", label: m.capture_inbox() },
    ...areas.areas.flatMap((area) => [
      { value: area.space.id, label: area.space.name },
      ...projects.inArea(area.space.id).map((one) => ({
        value: `${area.space.id}/${one.project.id}`,
        label: `${area.space.name} › ${one.project.title}`,
      })),
    ]),
  ]);
  let place = $derived(
    home.area ? (home.project ? `${home.area}/${home.project}` : home.area) : "",
  );

  function choose(value: string) {
    const [area = "", project = ""] = value.split("/");
    home = { area: area || null, project: project || null };
    if (!home.area) owner = "you";
  }

  async function make() {
    if (phase.kind === "saving") return;
    const intent = makeTasksIntent(items, home, owner, source, related);
    if (!intent) return;
    phase = { kind: "saving" };
    const outcome = await writes.run(`make:${uid}`, intent).catch(() => null);
    if (!outcome) phase = { kind: "failed", error: "unavailable" };
    else if (outcome.kind === "created" || outcome.kind === "applied" || outcome.kind === "settled")
      ondone?.(count);
    else if (outcome.kind === "pending") phase = { kind: "unconfirmed" };
    else if (outcome.kind === "refused") phase = { kind: "failed", error: outcome.error };
    else ondone?.(count);
  }

  async function rowKey(event: KeyboardEvent, index: number) {
    if (isComposing(event)) return;
    const mod = IS_MAC ? event.metaKey : event.ctrlKey;
    if (event.key === "Enter") {
      event.preventDefault();
      if (mod) return void make();
      await tick();
      document.getElementById(`${uid}-item-${index + 1}`)?.focus();
    }
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape" && phase.kind !== "saving") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    }
  }

  onMount(() => {
    void areas.start();
    void projects.start();
    void tick().then(() => document.getElementById(`${uid}-item-0`)?.focus());
    return () => {
      areas.dispose();
      projects.dispose();
    };
  });
</script>

<div class="sheet" role="dialog" aria-labelledby={`${uid}-title`} tabindex="-1" onkeydown={keydown}>
  <h2 id={`${uid}-title`}>{m.capture_make_title()}</h2>
  {#if items.length}
    <ul>
      {#each items as item, index (index)}
        <li data-off={!item.on}>
          <Checkbox
            label={m.capture_make_include({
              title: item.title || m.capture_make_item({ index: index + 1 }),
            })}
            labelHidden
            checked={item.on}
            disabled={phase.kind === "saving"}
            onchange={(on) => (item.on = on)}
          />
          <input
            id={`${uid}-item-${index}`}
            aria-label={m.capture_make_item({ index: index + 1 })}
            maxlength={200}
            readonly={phase.kind === "saving"}
            bind:value={item.title}
            onkeydown={(event) => void rowKey(event, index)}
          />
        </li>
      {/each}
    </ul>
  {:else}<p class="empty">{m.capture_make_empty()}</p>{/if}

  <div class="fields">
    <div class="field">
      <span>{m.capture_make_where()}</span>
      <Select
        label={m.capture_make_where()}
        labelHidden
        options={places}
        value={place}
        disabled={phase.kind === "saving"}
        onchange={choose}
      />
    </div>
    <div class="field">
      <span>{m.capture_make_owner()}</span>
      <Select
        label={m.capture_make_owner()}
        labelHidden
        options={[
          { value: "you", label: m.capture_make_you() },
          { value: "agent", label: m.capture_choose_agent(), disabled: !home.area },
        ]}
        value={owner}
        disabled={phase.kind === "saving"}
        onchange={(value) => (owner = value === "agent" ? "agent" : "you")}
      />
    </div>
  </div>

  <footer>
    <p class="status" role="status" aria-live="polite">
      {#if phase.kind === "saving"}{m.capture_saving()}{:else if phase.kind === "unconfirmed"}{m.capture_unconfirmed()}{:else if phase.kind === "failed"}{failureWords(
          phase.error,
        )}{/if}
    </p>
    <Button variant="ghost" disabled={phase.kind === "saving"} onclick={onclose}
      >{m.capture_make_cancel()}</Button
    >
    <Button
      variant="primary"
      disabled={!count || phase.kind === "saving"}
      onclick={() => void make()}
      >{count === 1 ? m.capture_make_one() : m.capture_make_count({ count })}</Button
    >
  </footer>
</div>

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-sizing: border-box;
    width: 100%;
    max-width: 520px;
    padding: 16px;
    border-radius: var(--radius-panel);
    background: var(--color-raised);
    box-shadow: var(--shadow-sheet);
    color: var(--color-text);
  }

  h2 {
    margin: 0;
    font-size: var(--text-card-title);
    font-weight: 600;
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 360px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 0 8px;
    border-radius: var(--radius-card);
    transition: opacity var(--motion-fast) var(--ease-smooth);
  }

  li:focus-within {
    background: var(--color-fill);
  }

  li[data-off="true"] {
    opacity: 0.55;
  }

  li input {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: var(--text-body);
    outline: none;
  }

  .empty {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-body);
  }

  .fields {
    display: flex;
    gap: 12px;
  }

  .field {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .status {
    flex: 1;
    min-width: 0;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  @media (prefers-reduced-motion: reduce) {
    li {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
