<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { ArrowDown01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import type { InboxSession } from "$domain/inbox";
  import type { MakeTasksSource, SpaceId } from "$shared/ipc/bindings";
  import { preferences } from "$domain/preferences";
  import { surface } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { commands } from "$shared/ipc/bindings";
  import { ListMotion } from "$shared/lib/list-motion";
  import { IS_MAC } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import EmptyLine from "$shared/ui/EmptyLine";
  import * as m from "$shared/i18n/messages";
  import { inboxKey } from "../lib/keyboard";
  import { LazyTaskWrites } from "../lib/task-writes.svelte";
  import { InboxTriage } from "../lib/triage.svelte";
  import { CaptureFacts } from "../lib/capture-facts.svelte";
  import { itemsOf } from "../lib/model";
  import { SECTION } from "../lib/words";
  import AnswerLine from "./AnswerLine.svelte";
  import BatchBar from "./BatchBar.svelte";
  import InboxGroup from "./InboxGroup.svelte";
  import InboxItem from "./InboxItem.svelte";

  let {
    session,
    profile,
    onopentask,
    onmaketasks,
    embedded = false,
  }: {
    session: InboxSession;
    profile: string;
    /** Set at the head of the Tasks page: only what waits on the person, and nothing while none does. */
    embedded?: boolean;
    onopentask?: (task: string) => void;
    /** "Make these tasks" from a result: its text, where it came from and its home. */
    onmaketasks?: (request: {
      text: string;
      source: MakeTasksSource;
      home: { area: SpaceId | null; project: null };
    }) => void;
  } = $props();

  let coding = $state<typeof import("$domain/agent-sessions") | null>(null);
  void import("$domain/agent-sessions").then((module) => (coding = module));

  const triage = untrack(
    () =>
      new InboxTriage(session, new LazyTaskWrites(profile), {
        openTask(task) {
          onopentask?.(task);
          if (!embedded) tools.open("tasks");
        },
        openPage(url) {
          void commands.browserOpenUrl(url, true).catch(() => {});
          if (!embedded) tools.close();
        },
        openSettings() {
          void surface.open("settings");
        },
        session: {
          can: (id) => !!coding?.agentSessions.session(id),
          open(id) {
            if (coding?.openCodingSession(id) && !embedded) tools.close();
          },
        },
        ...(onmaketasks
          ? {
              makeTasks: (item) =>
                onmaketasks({
                  text: item.detail,
                  source: { kind: "result", item: item.id, task: item.task },
                  home: { area: item.area, project: null },
                }),
            }
          : {}),
      }),
  );
  const facts = untrack(() => new CaptureFacts(profile));
  onDestroy(() => {
    triage.dispose();
    facts.dispose();
  });

  $effect(() => {
    triage.needsOnly = embedded || !preferences.enabled("tasks");
    triage.leaveCaptures = preferences.enabled("tasks");
  });

  // What the Inbox has heard: until the first page or refusal, nothing is said about it.
  let heard = $derived(
    session.counts !== null || session.error !== null || session.items.length > 0,
  );
  let rows = $derived(triage.rows);
  // One item is answered on its own buttons; the line is for many.
  let several = $derived(rows.reduce((count, row) => count + itemsOf(row).length, 0) > 3);
  $effect(() => {
    if (rows.some((row) => row.kind === "item" && row.item.kind === "capture")) facts.want();
  });
  let empty = $derived(heard && !rows.length && !session.error);
  // Nothing waits, though quiet results may sit folded under the line that says so.
  let calm = $derived(
    heard &&
      !session.error &&
      !rows.some((row) => row.kind !== "section" && row.section === "needs_you"),
  );
  let failed = $derived(session.error !== null && !rows.length);
  let privateWindow = $derived(session.error?.kind === "private");
  // The skeleton only shows when the first page is slow.
  let slow = $state(false);
  $effect(() => {
    if (heard) return;
    const timer = setTimeout(() => (slow = true), 150);
    return () => {
      clearTimeout(timer);
      slow = false;
    };
  });

  // Times are read when the page is: nothing ticks while the Inbox sits open.
  let now = $derived.by(() => {
    void session.sections;
    return Date.now();
  });

  let online = $state(typeof navigator === "undefined" ? true : navigator.onLine);

  // One timer, for the soonest approval that times out; none when nothing does.
  $effect(() => {
    void session.items;
    const at = triage.nextExpiry();
    if (at === null) return;
    const timer = setTimeout(() => triage.expire(Date.now()), Math.max(0, at - Date.now()));
    return () => clearTimeout(timer);
  });

  let list = $state<HTMLUListElement>();
  let scroller = $state<HTMLElement>();
  let line = $state<HTMLInputElement>();
  const motion = new ListMotion({ enter: () => "rise" });
  let shape = $derived(rows.map((row) => row.key).join(" "));
  $effect.pre(() => {
    void shape;
    untrack(() => motion.capture(list));
  });
  $effect(() => {
    void shape;
    untrack(() => motion.play(list));
  });

  // The next page is read as the end of the list comes into view.
  let end = $state<HTMLElement>();
  $effect(() => {
    const target = end;
    if (!target || !session.more) return;
    const watch = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) void session.loadMore();
      },
      { root: scroller, rootMargin: "240px" },
    );
    watch.observe(target);
    return () => watch.disconnect();
  });

  function keydown(event: KeyboardEvent) {
    const command = inboxKey(event, IS_MAC);
    if (!command) return;
    if (command.kind === "line") {
      event.preventDefault();
      line?.focus();
      return;
    }
    if (triage.key(command)) event.preventDefault();
  }

  function backToList() {
    const current = triage.current;
    const target = current
      ? list?.querySelector<HTMLElement>(`[data-row="${CSS.escape(current.key)}"] [tabindex]`)
      : null;
    if (target) target.focus();
    else line?.blur();
  }

  function show(key: string) {
    triage.dismissNotice();
    triage.point(key);
  }
</script>

<svelte:window ononline={() => (online = true)} onoffline={() => (online = false)} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="inbox" data-embedded={embedded || undefined} onkeydown={keydown}>
  {#if embedded && (!heard || !rows.length)}
    <!-- Nothing waits: the page starts with its tasks. -->
  {:else if privateWindow}
    <p class="state" role="status" tabindex="-1" data-tool-focus>{m.inbox_private()}</p>
  {:else if failed}
    <div class="state" role="alert">
      <p>{m.inbox_error()}</p>
      <Button variant="quiet" data-tool-focus onclick={() => void session.refresh()}
        >{m.inbox_retry()}</Button
      >
    </div>
  {:else if empty}
    <div class="empty" tabindex="-1" data-tool-focus>
      <EmptyLine text={m.needs_you_empty()} />
    </div>
  {:else if !heard}
    {#if slow}<div class="skeleton" role="status" aria-label={m.panel_loading()}>
        {#each [64, 48, 72, 40] as width, index (index)}<span style:--row={`${width}%`}
          ></span>{/each}
      </div>{/if}
  {:else}
    {#if several}<AnswerLine {triage} bind:input={line} onleave={backToList} />{/if}
    {#if session.error}<p class="stale" role="status">
        {m.inbox_refresh_failed()}
        <Button variant="quiet" onclick={() => void session.refresh()}>{m.inbox_retry()}</Button>
      </p>{/if}
    <div class="scroller" bind:this={scroller}>
      {#if calm}<p class="calm" role="status">{m.needs_you_empty()}</p>{/if}
      <ul class="rows" bind:this={list} aria-label={m.inbox_list()} data-inbox-list>
        {#each rows as row (row.key)}
          <li data-motion-key={row.key} data-row={row.key} class:heading={row.kind === "section"}>
            {#if row.kind === "section" && row.section === "needs_you" && !embedded}
              <!-- The panel is called Needs you: its own section needs no second name. -->
              <h3 class="visually-hidden">{SECTION[row.section]()}</h3>
            {:else if row.kind === "section"}
              <h3 class="section" data-kind={row.section} class:folds={row.section !== "needs_you"}>
                {#if row.section === "needs_you"}<span>{m.tasks_waiting_on_you()}</span>
                  <span class="count">{row.count}</span>{:else}<Button
                    size="compact"
                    variant="ghost"
                    aria-expanded={!row.folded}
                    onclick={() => triage.foldSection(row.section)}
                    >{SECTION[row.section]()}<span class="count">{row.count}</span><Icon
                      icon={row.folded ? ArrowRight01Icon : ArrowDown01Icon}
                      size={12}
                    /></Button
                  >{/if}
                {#if row.section === "update" && !online}<span class="offline"
                    >{m.inbox_offline()}</span
                  >{/if}
              </h3>
            {:else if row.kind === "group"}
              <InboxGroup {row} {triage} current={triage.current?.key === row.key} />
            {:else}
              <InboxItem
                {row}
                {triage}
                {now}
                areas={tabs.spaces()}
                facts={row.item.kind === "capture" ? facts.of(row.item.task) : null}
                current={triage.current?.key === row.key}
              />
            {/if}
          </li>
        {/each}
      </ul>
      {#if session.more}<p class="more" bind:this={end} role="status">
          {session.loading ? m.inbox_loading_more() : ""}
        </p>{/if}
    </div>
  {/if}
  {#if triage.notice}{@const notice = triage.notice}
    <div class="notice" role="status">
      <span>{notice.text}</span>
      {#if notice.undo}<Button variant="ghost" onclick={() => triage.undo(notice.undo)}
          >{m.inbox_undo()}</Button
        >{:else if notice.show}<Button variant="ghost" onclick={() => show(notice.show!)}
          >{m.inbox_show()}</Button
        >{/if}
    </div>
  {/if}
  {#if triage.selectedItems.length}<BatchBar {triage} />{/if}
</div>

<style>
  .inbox {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
  }

  .scroller {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    padding: 0 6px 12px;
    overscroll-behavior: contain;
  }

  .inbox[data-embedded],
  .inbox[data-embedded] .scroller {
    flex: 0 1 auto;
  }

  .rows {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .heading:not(:first-child) {
    margin-block-start: 12px;
  }

  .section {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin: 0;
    padding: 6px 10px 4px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .section.folds {
    padding: 2px 0 0;
  }

  .calm {
    margin: 0;
    padding: 14px 10px 18px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .count {
    color: var(--color-faint);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .offline {
    margin-inline-start: auto;
    color: var(--color-faint);
    font-weight: 400;
  }

  .more {
    min-block-size: 24px;
    margin: 8px 0 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    text-align: center;
  }

  .stale {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 16px 8px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .state {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 6px;
    flex: 1;
    margin: 0;
    padding: 24px 32px 64px;
    outline: none;
    color: var(--color-muted);
    font-size: var(--text-body);
    text-align: center;
    text-wrap: balance;
  }

  .state p {
    margin: 0;
  }

  .empty {
    display: flex;
    flex: 1;
    padding-block-end: 40px;
    outline: none;
  }

  /* Rows at the height the list will have, still: nothing shimmers. */
  .skeleton {
    display: grid;
    align-content: start;
    gap: 6px;
    padding: 4px 12px;
    animation: arrive var(--motion-fast) var(--ease-out) both;
  }

  .skeleton span {
    display: block;
    block-size: 44px;
    border-radius: var(--radius-row);
    background: linear-gradient(to right, var(--color-fill) var(--row), transparent var(--row));
    opacity: 0.6;
  }

  .notice {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    margin: 0 8px 8px;
    padding: 8px 8px 8px 12px;
    border-radius: var(--radius-card);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    font-size: var(--text-label);
    animation: arrive var(--motion-fast) var(--ease-out) both;
  }

  .notice span {
    flex: 1;
    min-inline-size: 0;
  }

  @keyframes arrive {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .skeleton,
    .notice {
      animation: none;
    }
  }
</style>
