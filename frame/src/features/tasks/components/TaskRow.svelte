<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import {
    GitPullRequestIcon,
    GithubIcon,
    MoreHorizontalIcon,
    Notification03Icon,
    RepeatIcon,
    Robot01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TaskRow_Serialize as TaskRow } from "$shared/ipc/bindings";
  import {
    DAY_WORDS,
    STATE_LABEL,
    dueOf,
    dueText as dueWords,
    PRIORITY_LABEL,
  } from "../lib/labels";
  import { PRIORITY_ICON } from "../lib/priority";
  import { shortDay } from "../lib/calendar";
  import TaskCheck from "./TaskCheck.svelte";

  let {
    row,
    today,
    sheet = false,
    active = false,
    marked = false,
    pending = false,
    area = null,
    under = null,
    armed = false,
    menuOpen = $bindable(false),
    entries,
    onpick,
    onopen,
    ontoggle,
    onarm,
    onpress,
  }: {
    row: TaskRow;
    today: string;
    sheet?: boolean;
    /** The row the keyboard is on. */
    active?: boolean;
    /** Marked with others for one action. */
    marked?: boolean;
    pending?: boolean;
    /** The area's name, in views that span areas. */
    area?: string | null;
    /** The day of the heading the row stands under, which its chip need not say again. */
    under?: string | null;
    /** Only the row under the pointer or the keyboard builds its menu. */
    armed?: boolean;
    menuOpen?: boolean;
    entries: () => MenuEntry[];
    onpick: (id: string) => void;
    onopen: () => void;
    ontoggle: () => void;
    onarm: () => void;
    onpress: (event: MouseEvent | KeyboardEvent) => void;
  } = $props();

  let due = $derived(dueOf(row.due_date ?? row.deadline, today));
  let agentLed = $derived(row.owner !== "you");
  let second = $derived(row.live?.line || (agentLed || row.next_action ? row.next_action : null));
  let closed = $derived(row.status === "done" || row.status === "cancelled");
  let label = $derived(m.tasks_check({ title: row.title, state: STATE_LABEL[row.status]() }));
  let dueText = $derived(
    dueWords({ date: row.due_date, time: row.due_time, deadline: row.deadline }, today, under),
  );

  const GITHUB_STATE = {
    open: m.tasks_github_open,
    closed: m.tasks_github_closed,
    merged: m.tasks_github_merged,
  };
  let github = $derived(
    row.github === null
      ? ""
      : `${row.github.kind === "pull" ? m.tasks_github_pull() : m.tasks_github_issue()}${row.github.state ? `, ${GITHUB_STATE[row.github.state]()}` : ""}`,
  );

  function click(event: MouseEvent) {
    if ((event.target as Element).closest("button")) return;
    onpress(event);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter" && event.target === event.currentTarget) onpress(event);
  }
</script>

<div
  class="task-row"
  id={`task-row-${row.id}`}
  data-motion-key={row.id}
  role="option"
  tabindex="-1"
  aria-selected={active || marked}
  aria-busy={pending || undefined}
  data-active={active || undefined}
  data-marked={marked || undefined}
  data-closed={closed || undefined}
  data-sheet={sheet || undefined}
  data-two={second ? true : undefined}
  onclick={click}
  onkeydown={keydown}
  ondblclick={onopen}
  onpointerenter={onarm}
  oncontextmenu={(event) => {
    event.preventDefault();
    onarm();
    menuOpen = true;
  }}
>
  <TaskCheck status={row.status} {label} {pending} {ontoggle} />
  <div class="body">
    <div class="line">
      <span class="title">{row.title}</span>
      <span class="chips">
        {#if row.priority !== "none" && !closed}<span
            class="chip priority"
            data-priority={row.priority}
            role="img"
            aria-label={`${m.task_priority()}: ${PRIORITY_LABEL[row.priority]()}`}
            ><Icon icon={PRIORITY_ICON[row.priority]} size={13} /></span
          >{/if}
        {#if row.steps[1] > 0}<span class="chip steps"
            >{m.tasks_steps({ done: row.steps[0], total: row.steps[1] })}</span
          >{/if}
        {#if row.live && row.live.asks > 0}<span class="chip asks"
            >{m.tasks_asks({ count: row.live.asks })}</span
          >{/if}
        {#if dueText && !closed}<span
            class="chip due"
            data-tone={due?.tone}
            title={due?.tone === "overdue"
              ? m.tasks_overdue({
                  day: shortDay(row.due_date ?? row.deadline ?? today, today, DAY_WORDS),
                })
              : m.tasks_due({ day: due?.label ?? "" })}>{dueText}</span
          >{/if}
        {#if row.repeat}<span class="chip glyph" role="img" aria-label={m.tasks_repeats()}
            ><Icon icon={RepeatIcon} size={12} /></span
          >{/if}
        {#if row.reminder}<span class="chip glyph" role="img" aria-label={m.tasks_reminder_set()}
            ><Icon icon={Notification03Icon} size={12} /></span
          >{/if}
        {#if row.github}<span
            class="chip glyph github"
            data-state={row.github.state}
            role="img"
            aria-label={github}
            ><Icon
              icon={row.github.kind === "pull" ? GitPullRequestIcon : GithubIcon}
              size={12}
            /></span
          >{/if}
        {#if agentLed}<span
            class="chip glyph agent"
            role="img"
            aria-label={row.agent?.label ?? m.tasks_an_agent()}
            title={row.agent?.label ?? m.tasks_an_agent()}
            ><Icon icon={Robot01Icon} size={12} /></span
          >{/if}
        {#if area}<span class="chip area">{area}</span>{/if}
      </span>
    </div>
    {#if second}<p class="next">{second}</p>{/if}
  </div>
  {#if armed}<Menu
      label={m.task_more()}
      entries={entries()}
      side="bottom"
      align="end"
      triggerClass="task-row-more"
      bind:open={menuOpen}
      onselect={onpick}
    >
      {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={15} />{/snippet}
    </Menu>{/if}
</div>

<style>
  .task-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    box-sizing: border-box;
    block-size: 36px;
    padding: 9px 8px 0 10px;
    border-radius: var(--radius-row);
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 18px;
    cursor: default;
    contain: layout style;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .task-row[data-two] {
    block-size: 52px;
  }

  .task-row[data-sheet] {
    block-size: 40px;
    padding-block-start: 11px;
  }

  .task-row[data-sheet][data-two] {
    block-size: 56px;
  }

  .task-row:hover {
    background: var(--color-fill-hover);
  }

  .task-row[data-active] {
    background: var(--color-fill);
  }

  .task-row[data-marked] {
    background: var(--color-accent-soft);
  }

  /* The list holds focus; the row it points at shows the ring. */
  :global(.task-list:focus-visible) .task-row[data-active] {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .body {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
  }

  .title {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: color var(--motion-base) var(--ease-out);
  }

  .task-row[data-closed] .title {
    color: var(--color-muted);
  }

  .chips {
    display: flex;
    align-items: center;
    flex: none;
    gap: 6px;
    max-inline-size: 60%;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .chip {
    display: inline-flex;
    align-items: center;
    flex: none;
    white-space: nowrap;
  }

  .glyph {
    color: var(--color-faint);
  }

  .due[data-tone="overdue"] {
    color: var(--color-danger);
  }

  .due[data-tone="today"] {
    color: var(--color-text);
  }

  .priority[data-priority="urgent"] {
    color: var(--color-warning);
  }

  .github[data-state="open"] {
    color: var(--color-success);
  }

  .github[data-state="merged"] {
    color: var(--color-info);
  }

  .asks {
    color: var(--color-warning);
  }

  .area {
    flex: 0 1 auto;
    min-inline-size: 0;
    max-inline-size: 96px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--color-faint);
  }

  .next {
    margin: 2px 0 0;
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The menu's button shows on the row the pointer or keyboard is on, at the
     end, where the eye already finished reading. */
  .task-row :global(.task-row-more) {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    margin-block-start: -2px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    opacity: 0;
    cursor: default;
    transition: opacity var(--motion-instant) var(--ease-smooth);
  }

  .task-row:hover :global(.task-row-more),
  .task-row[data-active] :global(.task-row-more),
  .task-row :global(.task-row-more[data-state="open"]),
  .task-row :global(.task-row-more:focus-visible) {
    opacity: 1;
  }

  .task-row :global(.task-row-more:hover) {
    background: var(--color-fill-hover);
  }

  .task-row :global(.task-row-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  @media (forced-colors: active) {
    .task-row[data-active],
    .task-row[data-marked] {
      outline: 1px solid Highlight;
    }
  }
</style>
