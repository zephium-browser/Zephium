<script lang="ts">
  import {
    Archive02Icon,
    ArrowUpRight01Icon,
    Calendar03Icon,
    CheckmarkCircle02Icon,
    CircleIcon,
    ComputerTerminal01Icon,
    Delete02Icon,
    Folder01Icon,
    GithubIcon,
    MoreHorizontalIcon,
    TaskAdd01Icon,
    Tick02Icon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import type { AgentProviderKind, SpaceView } from "$shared/ipc/bindings";
  import AgentMark from "$shared/ui/AgentMark";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import ProviderMark from "$shared/ui/ProviderMark";
  import * as m from "$shared/i18n/messages";
  import {
    dangerous,
    dismissOption,
    keyOf,
    recommended,
    type InboxOption,
    type Row,
  } from "../lib/model";
  import { githubPage, type CaptureMenu, type InboxTriage } from "../lib/triage.svelte";
  import {
    ago,
    answerLabel,
    captureLine,
    controlAsk,
    recommendationLine,
    sourceLine,
    sourceName,
    type CaptureFacts,
  } from "../lib/words";
  import { dayFrom } from "../lib/days";

  let {
    row,
    triage,
    current,
    now,
    areas,
    facts = null,
  }: {
    row: Extract<Row, { kind: "item" }>;
    triage: InboxTriage;
    current: boolean;
    now: number;
    areas: readonly SpaceView[];
    /** What a capture was read as, once its task is known. */
    facts?: CaptureFacts | null;
  } = $props();

  const uid = $props.id();
  let item = $derived(row.item);
  let key = $derived(keyOf(item));
  let decision = $derived(item.kind === "needs_you");
  let note = $derived(triage.notes.get(key) ?? null);
  let sending = $derived(triage.sending(item));
  let stopped = $derived(note?.kind === "timed_out");
  let busy = $derived(sending || stopped || triage.held(key));
  let selected = $derived(triage.selected.has(key));
  let rec = $derived(recommended(item));
  let openable = $derived(!!item.task || (item.source.kind === "github" && !!githubPage(item)));
  let at = $derived(Number(item.created_at));
  let when = $derived(Number.isFinite(at) && at > 0 ? ago(at, now) : "");
  let ask = $derived(controlAsk(item));
  let title = $derived(ask?.question ?? item.title);
  let line = $derived(
    (item.kind === "capture" && captureLine(facts, dayFrom("today", new Date(now)))) ||
      sourceLine(item),
  );
  let longDetail = $derived(item.detail.length > 140 || item.detail.includes("\n"));
  let expanded = $state(false);

  const PROVIDER: Record<AgentProviderKind, "open_ai" | "anthropic" | "compatible"> = {
    codex: "open_ai",
    claude: "anthropic",
    acp: "compatible",
  };

  // At most three answers show; the recommended one always does. A tool asking to
  // connect is answered Allow or Deny; its other presets wait under More.
  let shown = $derived.by(() => {
    if (ask) return ask.deny ? [ask.allow, ask.deny] : [ask.allow];
    const first = item.options.slice(0, 3);
    if (rec && !first.includes(rec)) first[2] = rec;
    return first;
  });
  let rest = $derived(item.options.filter((option) => !shown.includes(option)));

  // 1–4 choose the first four answers; a dangerous one only by its own button.
  const shortcut = (option: InboxOption) => {
    const index = item.options.indexOf(option);
    return index < 4 && !dangerous(item, option) ? String(index + 1) : undefined;
  };

  const variant = (option: InboxOption) =>
    dangerous(item, option)
      ? "danger"
      : option === (ask ? ask.allow : rec)
        ? "primary"
        : "secondary";

  // Quiet rows answer with glyphs; what has none goes under More.
  const GLYPH: Partial<Record<string, typeof Tick02Icon>> = {
    accept: Tick02Icon,
    done: Tick02Icon,
    make_task: TaskAdd01Icon,
    dismiss: Archive02Icon,
    review_on_github: GithubIcon,
  };
  let glyphs = $derived(
    item.kind === "capture"
      ? []
      : item.options
          .filter((option) => typeof option.label === "string" && GLYPH[option.label])
          .slice(0, 2),
  );
  let menuOptions = $derived(
    decision
      ? rest
      : item.kind === "capture"
        ? []
        : item.options.filter((o) => !glyphs.includes(o)),
  );
  let moreEntries = $derived<MenuEntry[]>(
    menuOptions.map((option) => ({
      kind: "item",
      id: option.id,
      label: answerLabel(option),
      danger: dangerous(item, option),
      disabled: busy,
    })),
  );

  // Captures: a home makes one Ready, a date schedules it there.
  let areaEntries = $derived<MenuEntry[]>(
    areas.map((area) => ({ kind: "item", id: area.id, label: area.name })),
  );
  let scheduleEntries = $derived<MenuEntry[]>(
    areas.map((area) => ({
      kind: "submenu",
      label: area.name,
      entries: [
        { kind: "item", id: `${area.id} today`, label: m.inbox_today() },
        { kind: "item", id: `${area.id} tomorrow`, label: m.inbox_tomorrow() },
        { kind: "item", id: `${area.id} week`, label: m.inbox_next_week() },
      ],
    })),
  );
  const ownerEntries: MenuEntry[] = [
    { kind: "item", id: "you", label: m.inbox_owner_you() },
    { kind: "item", id: "codex", label: "Codex" },
    { kind: "item", id: "claude", label: "Claude Code" },
  ];
  const isOpen = (which: CaptureMenu) => triage.menu?.key === key && triage.menu.which === which;
  const closed = (open: boolean) => {
    if (!open && triage.menu?.key === key) triage.menu = null;
  };
  const areaNamed = (id: string) => areas.find((area) => area.id === id);

  function schedule(id: string) {
    const [space, when] = id.split(" ");
    const area = areaNamed(space ?? "");
    if (area) triage.place(item, area, dayFrom(when as "today" | "tomorrow" | "week", new Date()));
  }

  // A key that points at an answer it may not choose moves focus to it instead.
  let buttons = $state<Record<string, HTMLButtonElement | undefined>>({});
  $effect(() => {
    const aim = triage.aim;
    if (aim?.key === key) buttons[aim.option]?.focus();
  });

  let element: HTMLElement;
  $effect(() => {
    if (current && element && !element.contains(document.activeElement)) {
      const active = document.activeElement;
      // Focus follows the cursor only while the person is in the list.
      if (!active || active === document.body || active.closest("[data-inbox-list]"))
        element.focus({ preventScroll: true });
      element.scrollIntoView({ block: "nearest" });
    }
  });
</script>

{#snippet mark()}<span
    class="mark"
    data-source={selected ? "selected" : item.source.kind}
    aria-hidden="true"
    >{#if selected}<Icon
        icon={CheckmarkCircle02Icon}
        size={16}
      />{:else if item.source.kind === "agent"}<ProviderMark
        provider={PROVIDER[item.source.provider.kind] ?? "compatible"}
        size={14}
      />{:else if item.source.kind === "github"}<Icon
        icon={GithubIcon}
        size={14}
      />{:else if item.source.kind === "control"}<Icon
        icon={ComputerTerminal01Icon}
        size={14}
      />{:else if item.source.kind === "you"}<Icon icon={CircleIcon} size={14} />{:else}<AgentMark
        size={14}
        quiet
      />{/if}</span
  >{/snippet}

{#snippet more(label: string)}<Menu
    {label}
    entries={moreEntries}
    side="bottom"
    align="end"
    triggerClass="inbox-more"
    onselect={(id) => {
      const option = item.options.find((one) => one.id === id);
      if (option) void triage.answer(item, option);
    }}>{#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={15} />{/snippet}</Menu
  >{/snippet}

<article
  bind:this={element}
  class="item"
  class:decision
  class:grouped={row.grouped}
  data-kind={item.kind}
  data-current={current || undefined}
  data-selected={selected || undefined}
  data-busy={busy || undefined}
  data-tool-focus={current || undefined}
  tabindex="-1"
  aria-labelledby="{uid}-title"
  aria-describedby="{uid}-source"
  onfocusin={() => triage.point(key)}
  onpointerdown={() => triage.point(key)}
>
  {@render mark()}
  <div class="body">
    <div class="head">
      <h4 class="title" id="{uid}-title">{title}</h4>
      {#if selected}<span class="visually-hidden">{m.inbox_selected_mark()}</span>{/if}
      {#if when}<span class="when" class:quiet-when={!decision}>{when}</span>{/if}
      {#if !decision}<div class="quiet-actions">
          {#if item.kind === "capture"}
            <Menu
              label={m.inbox_capture_schedule()}
              entries={scheduleEntries}
              side="bottom"
              align="end"
              triggerClass="inbox-glyph"
              open={isOpen("schedule")}
              onopenchange={closed}
              onselect={schedule}
              >{#snippet trigger()}<Icon icon={Calendar03Icon} size={15} />{/snippet}</Menu
            >
            <Menu
              label={m.inbox_capture_move()}
              entries={areaEntries}
              side="bottom"
              align="end"
              triggerClass="inbox-glyph"
              open={isOpen("move")}
              onopenchange={closed}
              onselect={(id) => {
                const area = areaNamed(id);
                if (area) triage.place(item, area);
              }}>{#snippet trigger()}<Icon icon={Folder01Icon} size={15} />{/snippet}</Menu
            >
            <Menu
              label={m.inbox_capture_owner()}
              entries={ownerEntries}
              side="bottom"
              align="end"
              triggerClass="inbox-glyph"
              open={isOpen("owner")}
              onopenchange={closed}
              onselect={(id) =>
                triage.assign(
                  item,
                  id === "codex" || id === "claude"
                    ? { provider: id, acp_agent: null, model: null, folder: null }
                    : null,
                )}>{#snippet trigger()}<Icon icon={UserIcon} size={15} />{/snippet}</Menu
            >
            <IconButton
              icon={Tick02Icon}
              label={m.inbox_capture_done()}
              buttonSize={26}
              size={15}
              disabled={busy}
              onclick={() => triage.done(item)}
            />
            {#if dismissOption(item)}<IconButton
                icon={Delete02Icon}
                label={m.inbox_capture_delete()}
                buttonSize={26}
                size={15}
                disabled={busy}
                onclick={() => triage.remove(item)}
              />{/if}
          {:else}
            {#each glyphs as option (option.id)}<IconButton
                icon={GLYPH[option.label as string]!}
                label={answerLabel(option)}
                buttonSize={26}
                size={15}
                disabled={busy}
                onclick={() => void triage.answer(item, option)}
              />{/each}
            {#if moreEntries.length}{@render more(m.inbox_more_answers())}{/if}
            {#if openable}<IconButton
                icon={ArrowUpRight01Icon}
                label={m.inbox_open()}
                buttonSize={26}
                size={15}
                onclick={() => triage.open(item)}
              />{/if}
          {/if}
        </div>{/if}
    </div>
    <p class="source" id="{uid}-source">{line}</p>
    {#if ask}
      <p class="can">{ask.can}</p>
    {:else if item.detail}
      <p class="detail" class:untrusted={item.untrusted} class:code={decision}>
        {#if item.untrusted}<span class="visually-hidden"
            >{m.inbox_written_by({ source: sourceName(item) })}</span
          >{/if}<span class="text" class:clamped={!expanded} class:short={!decision}
          >{item.detail}</span
        >
      </p>
      {#if decision && longDetail}<button
          type="button"
          class="reveal"
          aria-expanded={expanded}
          onclick={() => (expanded = !expanded)}
          >{expanded ? m.inbox_show_less() : m.inbox_show_more()}</button
        >{/if}
    {/if}
    {#if decision && rec && !ask}<p class="rec">{recommendationLine(item, rec)}</p>{/if}
    {#if decision && item.options.length}
      <div class="answers" role="group" aria-label={title}>
        {#each shown as option (option.id)}<Button
            bind:ref={buttons[option.id]}
            size="compact"
            variant={variant(option)}
            disabled={busy}
            aria-keyshortcuts={shortcut(option)}
            data-aimed={triage.aim?.key === key && triage.aim.option === option.id ? "" : undefined}
            onclick={() => void triage.answer(item, option)}>{answerLabel(option)}</Button
          >{/each}
        {#if rest.length}{@render more(m.inbox_more_answers())}{/if}
        {#if openable}<button type="button" class="open" onclick={() => triage.open(item)}
            >{m.inbox_open()}<Icon icon={ArrowUpRight01Icon} size={13} /></button
          >{/if}
      </div>
    {:else if decision && openable}
      <div class="answers">
        <button type="button" class="open" onclick={() => triage.open(item)}
          >{m.inbox_open()}<Icon icon={ArrowUpRight01Icon} size={13} /></button
        >
      </div>
    {/if}
    {#if sending}<p class="note" role="status">{m.inbox_sending()}</p>
    {:else if note?.kind === "waiting"}<p class="note" role="status">{note.text}</p>
    {:else if note?.kind === "failed"}<p class="note failed" role="alert">{note.text}</p>
    {:else if note?.kind === "changed"}<p class="note" role="status">{m.inbox_changed()}</p>
    {:else if note?.kind === "separately"}<p class="note" role="status">
        {m.inbox_answer_separately()}
      </p>
    {:else if note?.kind === "timed_out"}<p class="note" role="status">
        {m.inbox_timed_out()}
      </p>{/if}
  </div>
</article>

<style>
  .item {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr);
    gap: 10px;
    padding: 10px 12px 10px 10px;
    border-radius: var(--radius-row);
    outline: none;
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      opacity var(--motion-fast) var(--ease-out);
  }

  .item.decision {
    contain-intrinsic-size: auto 112px;
  }

  .item.grouped {
    margin-inline-start: 16px;
  }

  .item:hover {
    background: var(--row-hover);
  }

  .item[data-current] {
    background: var(--color-fill);
  }

  .item[data-selected] {
    background: var(--color-accent-soft);
  }

  /* The cursor is the row's fill; a ring around a whole row reads as a rim. */
  .item:focus-visible {
    outline: none;
  }

  .mark {
    display: grid;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
    margin-block-start: -2px;
    border-radius: 50%;
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .mark[data-source="you"] {
    background: transparent;
    color: var(--color-faint);
  }

  .mark[data-source="selected"] {
    background: transparent;
    color: var(--color-accent);
  }

  .body {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .item[data-busy] .body {
    opacity: 0.72;
  }

  .head {
    position: relative;
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-block-size: 20px;
  }

  .title {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 550;
    line-height: 20px;
    letter-spacing: -0.006em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .when {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .source {
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail {
    margin: 4px 0 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 18px;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }

  .can {
    margin: 4px 0 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 18px;
    text-wrap: pretty;
  }

  /* The clamp sits inside the padding, so no sliver of a hidden line shows. */
  .text.clamped {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .text.short.clamped {
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }

  /* Words an agent or GitHub wrote are shown as theirs, set apart and never as ours. */
  .detail.untrusted {
    padding: 6px 10px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  /* What an agent asks to run reads as code. */
  .detail.untrusted.code {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
  }

  .reveal {
    justify-self: start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-caption);
    cursor: default;
  }

  .reveal:hover {
    color: var(--color-text);
  }

  .rec {
    margin: 6px 0 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 16px;
  }

  .answers {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-block-start: 8px;
  }

  .answers :global([data-aimed]) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .open {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    margin-inline-start: auto;
    padding: 0 2px;
    border: 0;
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .open:hover {
    color: var(--color-text);
  }

  .reveal:focus-visible,
  .open:focus-visible {
    border-radius: var(--radius-inset);
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .note {
    margin: 6px 0 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .note.failed {
    color: var(--color-danger);
  }

  /* Quiet rows trade the time for their actions where the person is: under the
     pointer, on the cursor, or with focus inside. */
  .quiet-actions {
    position: absolute;
    inset-block-start: -3px;
    inset-inline-end: -4px;
    display: flex;
    align-items: center;
    gap: 2px;
    visibility: hidden;
    opacity: 0;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      visibility 0s linear var(--motion-fast);
  }

  .quiet-actions:has(:global([data-state="open"])) {
    visibility: visible;
    opacity: 1;
  }

  .item:hover .quiet-actions,
  .item[data-current] .quiet-actions,
  .item:focus-within .quiet-actions {
    visibility: visible;
    opacity: 1;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .item:hover .quiet-when,
  .item[data-current] .quiet-when,
  .item:focus-within .quiet-when {
    visibility: hidden;
  }

  :global(.inbox-glyph),
  :global(.inbox-more) {
    display: grid;
    place-items: center;
    inline-size: 26px;
    block-size: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  :global(.inbox-glyph:hover),
  :global(.inbox-more:hover),
  :global(.inbox-glyph[data-state="open"]),
  :global(.inbox-more[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  :global(.inbox-glyph:focus-visible),
  :global(.inbox-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .answers :global(.inbox-more) {
    inline-size: var(--control-height);
    block-size: var(--control-height);
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @media (prefers-reduced-motion: reduce) {
    .item,
    .body,
    .quiet-actions {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .item[data-current],
    .item[data-selected] {
      outline: 1px solid Highlight;
    }
  }
</style>
