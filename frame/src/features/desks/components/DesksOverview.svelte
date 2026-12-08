<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onDestroy, onMount, tick } from "svelte";
  import { MoreHorizontalIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import EmptyState from "$shared/ui/EmptyState";
  import FocusView from "$shared/ui/Focus/FocusView.svelte";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import ListRow from "$shared/ui/ListRow";
  import type { MenuEntry } from "$shared/ui/Menu";
  import SearchField from "$shared/ui/SearchField";
  import { holdChromeModal } from "$domain/surface";
  import { sessions } from "$domain/sessions";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks, since, TITLE_BYTES, type DeskCard } from "$domain/desks";
  import { deskState, Overview } from "../lib/overview.svelte";
  import DeskMiniature from "./DeskMiniature.svelte";

  let {
    bounds,
    origin = null,
    behind = null,
    onclose,
  }: {
    bounds: DOMRect;
    origin?: DOMRect | null;
    behind?: HTMLElement | null;
    onclose: () => void;
  } = $props();
  const agentsOn = (desk: string) =>
    sessions
      .tiles(tabs.profile()?.id ?? "", desk)
      .flatMap((tile) => (tile.desk === desk ? [tile.state] : []));

  let view = $state<FocusView>();
  const overview = new Overview(() => view?.close());
  onDestroy(() => overview.dispose());
  $effect(() => holdChromeModal());

  let field = $state<HTMLInputElement>();
  let grid = $state<HTMLElement>();
  let now = $state(Date.now());
  onMount(() => {
    overview.active = desks.current?.id ?? overview.stops[0]?.id ?? null;
    void overview.read();
    void tick().then(() => field?.focus());
    const clock = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(clock);
  });

  const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "long" });
  function when(desk: DeskCard) {
    if (!desk.used) return "";
    const { value, unit } = since(desk.used, now);
    return relative.format(-value, unit);
  }
  const count = $derived(desks.listed.length);
  const keysFor = (index: number) => (IS_MAC && index < 9 ? ["⌃", "⌥", String(index + 1)] : null);

  const loadMenu = () => import("$shared/ui/Menu");
  let menuFor = $state<string | null>(null);
  function entries(desk: DeskCard): MenuEntry[] {
    const others = desks.listed.filter((one) => one.id !== desk.id);
    return [
      { kind: "item", id: "rename", label: m.desks_rename(), hint: "F2" },
      { kind: "item", id: "archive", label: m.desks_archive() },
      others.length
        ? {
            kind: "submenu",
            label: m.desks_merge_into(),
            entries: others.map((one) => ({
              kind: "item" as const,
              id: `merge:${one.id}`,
              label: deskLabel(one),
            })),
          }
        : { kind: "item", id: "merge", label: m.desks_merge_into(), disabled: true },
    ];
  }
  function chose(desk: DeskCard, action: string) {
    menuFor = null;
    if (action === "rename") overview.renaming = desk.id;
    else if (action === "archive") void overview.archive(desk);
    else if (action.startsWith("merge:")) {
      const into = desks.listed.find((one) => one.id === action.slice("merge:".length));
      if (into) void overview.merge(desk, into);
    }
  }

  /** How many tiles stand in a row of the grid, as laid out now. */
  function columns() {
    if (!grid) return 1;
    return Math.max(
      1,
      getComputedStyle(grid).gridTemplateColumns.split(" ").filter(Boolean).length,
    );
  }
  function keys(event: KeyboardEvent) {
    if (isComposing(event)) return;
    const rtl = getComputedStyle(event.currentTarget as Element).direction === "rtl";
    const inGrid = overview.shown.some((one) => one.id === overview.active);
    const across = inGrid ? 1 : 0;
    const by: Record<string, number> = {
      ArrowDown: inGrid ? columns() : 1,
      ArrowUp: inGrid ? -columns() : -1,
      ArrowRight: rtl ? -across : across,
      ArrowLeft: rtl ? across : -across,
    };
    if (event.key in by) {
      if (by[event.key] === 0) return;
      event.preventDefault();
      overview.step(by[event.key]!);
      void tick().then(() =>
        document
          .getElementById(`desk-${overview.active}`)
          ?.scrollIntoView({ block: "nearest", inline: "nearest" }),
      );
    } else if (event.key === "Enter") {
      event.preventDefault();
      const desk = overview.stops.find((one) => one.id === overview.active);
      if (desk) void overview.open(desk);
      else if (overview.naming) void overview.create();
    } else if (event.key === "Escape" && overview.query) {
      event.preventDefault();
      overview.find("");
    } else if (event.key === "F2" && overview.active) {
      event.preventDefault();
      overview.renaming = overview.active;
    }
  }
  function renameKeys(event: KeyboardEvent, desk: DeskCard) {
    if (isComposing(event)) return;
    if (event.key === "Enter") {
      event.preventDefault();
      void overview.rename(desk, (event.currentTarget as HTMLInputElement).value);
      field?.focus();
    } else if (event.key === "Escape") {
      event.preventDefault();
      overview.renaming = null;
      field?.focus();
    }
  }
  const ready = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };
</script>

{#snippet state(desk: DeskCard)}
  {@const live = deskState(desk)}
  {#if live === "running"}<span class="dot running"></span><span>{m.desks_running()}</span
    >{:else if live === "waiting"}<span class="dot waiting"></span><span>{m.desks_waiting()}</span
    >{:else if desk.front}<span>{m.desks_in_front()}</span>{:else}<span>{when(desk)}</span>{/if}
{/snippet}

<FocusView
  bind:this={view}
  {bounds}
  {origin}
  {behind}
  kind="desks-overview"
  size="large"
  preferred={{ width: 1120, height: bounds.height - 96 }}
  hug={false}
  title={m.desks_title()}
  {onclose}
>
  <div class="overview">
    <header>
      <div class="titles">
        <h2>{m.desks_title()}</h2>
        <p>{count === 1 ? m.desks_count_one() : m.desks_count({ count })}</p>
      </div>
      <div class="find">
        <SearchField
          label={m.desks_find()}
          placeholder={m.desks_find()}
          bind:ref={field}
          value={overview.query}
          oninput={(value) => overview.find(value)}
          inputProps={{
            role: "combobox",
            "aria-expanded": true,
            "aria-controls": "desks-list",
            "aria-activedescendant": overview.active ? `desk-${overview.active}` : undefined,
            onkeydown: keys,
          }}
        />
      </div>
      <Button
        variant="secondary"
        pending={overview.working === "new"}
        onclick={() => void overview.create()}
        >{overview.naming ? m.desks_new_named({ name: overview.naming }) : m.desks_new()}</Button
      >
    </header>
    {#if overview.trouble}<p class="trouble" role="status">{overview.trouble.text}</p>{/if}

    <div id="desks-list" role="listbox" aria-label={m.desks_list()} tabindex="-1">
      {#if overview.shown.length}
        <div class="grid" bind:this={grid} role="group" aria-label={m.desks_title()}>
          {#each overview.shown as desk (desk.id)}
            {@const label = deskLabel(desk)}
            {@const hint = keysFor(desks.listed.indexOf(desk))}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              id={`desk-${desk.id}`}
              class="tile"
              role="option"
              tabindex="-1"
              aria-selected={overview.active === desk.id}
              aria-busy={overview.working === desk.id}
              data-front={desk.front || undefined}
              data-menu={menuFor === desk.id || undefined}
              onclick={() => void overview.open(desk)}
              oncontextmenu={(event) => {
                event.preventDefault();
                overview.active = desk.id;
                menuFor = desk.id;
              }}
              onpointerenter={() => (overview.active = desk.id)}
            >
              <DeskMiniature picture={overview.picture(desk)} agents={agentsOn(desk.id)} />
              <div class="caption">
                {#if overview.renaming === desk.id}<input
                    class="rename"
                    dir="auto"
                    aria-label={m.desk_rename_field()}
                    value={desk.titled ? desk.name : ""}
                    placeholder={label}
                    maxlength={TITLE_BYTES + 1}
                    spellcheck="false"
                    {@attach ready}
                    onclick={(event) => event.stopPropagation()}
                    onkeydown={(event) => renameKeys(event, desk)}
                    onblur={(event) => void overview.rename(desk, event.currentTarget.value)}
                  />{:else}<span class="name" dir="auto">{label}</span>{/if}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <span class="more" onclick={(event) => event.stopPropagation()}>
                  {#await loadMenu() then { default: Menu }}<Menu
                      label={m.desks_options({ name: label })}
                      triggerClass="desk-tile-more"
                      align="end"
                      open={menuFor === desk.id}
                      onopenchange={(next) => {
                        if (next) menuFor = desk.id;
                        else if (menuFor === desk.id) menuFor = null;
                      }}
                      entries={entries(desk)}
                      returnFocus={() => false}
                      onselect={(action) => chose(desk, action)}
                    >
                      {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={14} />{/snippet}
                    </Menu>{/await}
                </span>
                <span class="meta">{@render state(desk)}</span>
                {#if hint}<span class="hint"><KeyHint keys={hint} tone="inherit" /></span>{/if}
              </div>
            </div>
          {/each}
        </div>
      {:else if overview.query.trim()}
        <p class="none">{m.desks_none_found({ query: overview.query.trim() })}</p>
      {:else if overview.archived.length === 0}
        <EmptyState title={m.desks_empty_title()} description={m.desks_empty_body()}>
          {#snippet action()}<Button variant="primary" onclick={() => void overview.create()}
              >{m.desks_new()}</Button
            >{/snippet}
        </EmptyState>
      {/if}

      {#if overview.archived.length}
        <section class="archived" aria-label={m.desks_archived()}>
          <h3>{m.desks_archived()}</h3>
          {#each overview.archived as desk (desk.id)}
            {@const label = deskLabel(desk)}
            <div
              class="row"
              id={`desk-${desk.id}`}
              role="option"
              aria-selected={overview.active === desk.id}
              aria-busy={overview.working === desk.id}
            >
              <ListRow
                {label}
                description={when(desk)}
                size="compact"
                tabindex={-1}
                onclick={() => void overview.open(desk)}
              />
              <Button
                variant="quiet"
                size="compact"
                aria-label={m.desks_restore_named({ name: label })}
                pending={overview.working === desk.id}
                onclick={() => void overview.restore(desk)}>{m.desks_restore()}</Button
              >
            </div>
          {/each}
        </section>
      {/if}
    </div>
  </div>
</FocusView>

<style>
  .overview {
    display: flex;
    flex-direction: column;
    gap: 18px;
    min-block-size: 100%;
  }

  header {
    display: flex;
    align-items: center;
    gap: 14px;
    padding-inline-end: var(--focus-controls);
  }

  .titles {
    display: flex;
    flex: none;
    align-items: baseline;
    gap: 10px;
  }

  h2 {
    margin: 0;
    color: var(--color-text);
    font-size: var(--text-title);
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .titles p {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .find {
    flex: 1;
    min-inline-size: 0;
    max-inline-size: 360px;
    margin-inline-start: auto;
  }

  .trouble {
    margin: -6px 0 0;
    padding: 8px 12px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(212px, 1fr));
    gap: 18px 16px;
  }

  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-inline-size: 0;
    cursor: default;
  }

  .tile :global(.ground) {
    transition: box-shadow var(--motion-fast) var(--ease-out);
  }

  .tile[aria-selected="true"] :global(.ground) {
    box-shadow: 0 0 0 2px var(--color-ring);
  }

  .tile[aria-busy="true"] {
    opacity: 0.6;
  }

  .caption {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 2px 8px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .name {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  .dot {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
  }

  .dot.running {
    background: var(--color-state-running);
  }

  .dot.waiting {
    background: var(--color-warning);
  }

  .rename {
    min-inline-size: 0;
    margin-inline: -4px;
    padding: 1px 4px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--color-field);
    box-shadow: var(--shadow-field-focus);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    font-weight: 600;
    outline: none;
  }

  .hint {
    display: flex;
    justify-content: flex-end;
    color: var(--color-faint);
    opacity: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .tile[aria-selected="true"] .hint {
    opacity: 1;
  }

  .more {
    display: flex;
    margin-block: -4px;
    opacity: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .tile[aria-selected="true"] .more,
  .tile[data-menu] .more,
  .tile .more:focus-within {
    opacity: 1;
  }

  .more :global(.desk-tile-more) {
    display: grid;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    place-items: center;
  }

  .more :global(.desk-tile-more:hover),
  .more :global(.desk-tile-more[data-state="open"]) {
    background: var(--color-fill-active);
    color: var(--color-text);
  }

  .none {
    margin: 32px 0;
    color: var(--color-muted);
    font-size: var(--text-body);
    text-align: center;
  }

  .archived {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-block-start: 8px;
    padding-block-start: 14px;
    border-block-start: 1px solid var(--color-border);
  }

  h3 {
    margin: 0 0 6px;
    padding-inline: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    max-inline-size: 560px;
    border-radius: var(--radius-control);
  }

  .row[aria-selected="true"] {
    background: var(--color-fill-hover);
  }

  .row :global(.ui-list-row) {
    flex: 1;
    min-inline-size: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .tile :global(.ground),
    .hint,
    .more {
      transition: none;
    }
  }
</style>
