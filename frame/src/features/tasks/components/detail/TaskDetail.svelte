<script lang="ts">
  import { untrack } from "svelte";
  import { TaskDetailSession, field, type TaskField, type TaskOutcome } from "$domain/tasks";
  import type { TaskRow_Serialize as TaskRow, TaskStep } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import Markdown from "$shared/ui/Markdown";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import { ArrowLeft01Icon, ArrowDown01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { IS_MAC } from "$shared/platform";
  import { agentOf, type TasksModel } from "../../lib/model.svelte";
  import { DAY_WORDS, PRIORITY_LABEL, STATE_LABEL, dueOf, refusalText } from "../../lib/labels";
  import {
    homeEntries,
    ownerEntries,
    priorityEntries,
    readChoice,
    stateEntries,
    AGENTS,
  } from "../../lib/menus";
  import { PRIORITY_ICON } from "../../lib/priority";
  import {
    REMINDERS,
    REPEATS,
    REPEAT_LABEL,
    presetOf,
    reminderLabel,
    reminderOf,
    repeatOf,
  } from "../../lib/repeat";
  import { shortDay, timeLabel } from "../../lib/calendar";
  import DatePicker from "../pickers/DatePicker.svelte";
  import TaskCheck from "../TaskCheck.svelte";
  import TaskSubtasks from "./TaskSubtasks.svelte";
  import TaskAgent from "./TaskAgent.svelte";
  import TaskLinks from "./TaskLinks.svelte";
  import TaskActivity from "./TaskActivity.svelte";

  let {
    model,
    id,
    today,
    sheet = false,
    focus = null,
    onclose,
  }: {
    model: TasksModel;
    id: string;
    today: string;
    sheet?: boolean;
    focus?: "next" | "link" | "repeat" | null;
    onclose: () => void;
  } = $props();

  const session = untrack(() => new TaskDetailSession(model.profile, id));
  $effect(() => {
    void session.start();
    return () => session.dispose();
  });

  let detail = $derived(session.detail);
  let row = $derived(detail?.row ?? null);
  type Mark = { text: string; retry: (() => void) | null };
  let marks = $state<Record<string, Mark>>({});
  let title = $state("");
  let editingTitle = $state(false);
  let next = $state("");
  let editingNext = $state(false);
  let notes = $state("");
  let editingNotes = $state(false);
  let repeatOpen = $state(false);
  /** Every property chip, not only the ones that say something about this task. */
  let all = $state(false);
  let nextField = $state<HTMLInputElement>();
  let notesField = $state<HTMLTextAreaElement>();

  // What Rust holds shows wherever the person is not typing.
  $effect(() => {
    const value = detail;
    if (!value) return;
    untrack(() => {
      if (!editingTitle) title = value.row.title;
      if (!editingNext) next = value.row.next_action ?? "";
      if (!editingNotes) notes = value.description;
    });
  });

  // The field a key asked for takes focus once the task has arrived.
  let focused = false;
  $effect(() => {
    if (focused || !row) return;
    focused = true;
    if (focus === "next") requestAnimationFrame(() => nextField?.focus());
    else if (focus === "repeat") repeatOpen = true;
  });

  const landed = (outcome: TaskOutcome) =>
    outcome.kind === "applied" || outcome.kind === "created" || outcome.kind === "settled";

  /** One field written against the value shown. A refusal stays beside the field; a
   *  conflict reads the task again and says it changed elsewhere. */
  async function write(name: string, set: TaskField, expect: TaskField | null): Promise<boolean> {
    delete marks[name];
    const outcome = await model.writes.update(id, [set], expect ? [expect] : []);
    if (landed(outcome)) {
      model.refresh();
      void session.refresh();
      return true;
    }
    if (outcome.kind === "refused") {
      if (outcome.error === "conflict") {
        void session.refresh();
        marks[name] = { text: m.tasks_field_conflict(), retry: null };
      } else
        marks[name] = {
          text: refusalText(outcome.error),
          retry: () => void write(name, set, expect),
        };
    }
    return false;
  }

  async function run(request: Parameters<TasksModel["run"]>[1]): Promise<string | null> {
    const outcome = await model.run(id, request);
    void session.refresh();
    return outcome.kind === "refused" ? refusalText(outcome.error) : null;
  }

  function commitTitle() {
    editingTitle = false;
    const value = title.trim().slice(0, 256);
    if (!row || !value || value === row.title) {
      title = row?.title ?? title;
      return;
    }
    void write("title", field.title(value), field.title(row.title));
  }

  function commitNext() {
    editingNext = false;
    if (!row) return;
    const value = next
      .replace(/[\r\n]+/gu, " ")
      .trim()
      .slice(0, 280);
    const before = row.next_action ?? "";
    if (value === before) return;
    void write("next", field.next(value || null), field.next(row.next_action));
  }

  function commitNotes() {
    editingNotes = false;
    if (!detail || notes === detail.description) return;
    void write("description", field.notes(notes.slice(0, 16384)), field.notes(detail.description));
  }

  function choose(current: TaskRow, id: string) {
    const choice = readChoice(id);
    if (!choice) return;
    if (choice.kind === "state") {
      if (choice.state === "done") model.toggle(current);
      else void write("status", field.state(choice.state), field.state(current.status));
    } else if (choice.kind === "priority")
      void write("priority", field.priority(choice.priority), field.priority(current.priority));
    else if (choice.kind === "home")
      void write(
        "home",
        field.home(choice.area, choice.project),
        field.home(current.area, current.project?.id ?? null),
      );
    else if (choice.kind === "owner")
      void write(
        "owner",
        field.owner(choice.owner, choice.agent ? agentOf(choice.agent) : null),
        null,
      );
  }

  function setRepeat(id: string) {
    if (!detail) return;
    const value = id === "none" ? null : repeatOf(id as (typeof REPEATS)[number]);
    void write("repeat", field.repeat(value), field.repeat(detail.repeat));
  }

  function setReminder(id: string) {
    if (!detail) return;
    const value = id === "none" ? [] : [{ kind: "before_due" as const, minutes: Number(id) }];
    void write("reminders", field.reminders(value), field.reminders(detail.reminders));
  }

  async function steps(value: TaskStep[]): Promise<boolean> {
    if (!detail) return false;
    return write("steps", field.steps(value), field.steps(detail.steps));
  }

  function stop(current: TaskRow, long: boolean) {
    if (!long) {
      void model.stopAgent(current).then(() => session.refresh());
      return;
    }
    model.prompt = {
      title: m.tasks_stop_title({ agent: current.agent?.label ?? m.tasks_an_agent() }),
      action: m.tasks_agent_stop(),
      confirm: () => {
        model.prompt = null;
        void model.stopAgent(current).then(() => session.refresh());
      },
    };
  }

  let repeatEntries = $derived<MenuEntry[]>([
    { kind: "item", id: "none", label: m.tasks_repeat_none(), checked: !detail?.repeat },
    ...REPEATS.map((preset) => ({
      kind: "item" as const,
      id: preset,
      label: REPEAT_LABEL[preset](),
      checked: presetOf(detail?.repeat ?? null) === preset,
      disabled: !row?.due_date,
    })),
  ]);
  let reminderEntries = $derived<MenuEntry[]>([
    {
      kind: "item",
      id: "none",
      label: m.tasks_reminder_none(),
      checked: !detail?.reminders.length,
    },
    ...REMINDERS.map((minutes) => ({
      kind: "item" as const,
      id: String(minutes),
      label: reminderLabel(minutes),
      checked: reminderOf(detail?.reminders ?? []) === minutes,
      disabled: !row?.due_time,
    })),
  ]);
  let ownerLabel = $derived.by(() => {
    if (!row) return "";
    const agent = row.agent?.label ?? AGENTS.find((one) => one.provider === row.agent?.kind)?.label;
    if (row.owner === "you") return m.tasks_owner_you();
    if (row.owner === "both") return m.tasks_owner_both({ agent: agent ?? m.tasks_an_agent() });
    return agent ?? m.tasks_an_agent();
  });
  let homeLabel = $derived(
    !row
      ? ""
      : row.project
        ? `${model.names.area(row.area ?? "") ?? ""} › ${row.project.title}`
        : row.area
          ? (model.names.area(row.area) ?? m.tasks_home())
          : m.tasks_place_inbox(),
  );
</script>

{#snippet mark(name: string)}
  {#if model.writes.pending(id, name as TaskField["field"])}<span class="pending" role="status"
      ><span class="visually-hidden">{m.tasks_field_saving()}</span></span
    >{:else if marks[name]}<span class="mark" role="alert"
      >{marks[name].text}{#if marks[name].retry}<button type="button" onclick={marks[name].retry}
          >{m.tasks_try_again()}</button
        >{/if}</span
    >{/if}
{/snippet}

{#snippet chip(
  label: string,
  name: string,
  entries: MenuEntry[],
  value: string,
  onselect: (id: string) => void,
)}
  <div class="field">
    <span class="field-label">{label}</span>
    <Menu {label} {entries} triggerClass="chip" {onselect}>
      {#snippet trigger()}<span class="chip-value">{value}</span><Icon
          icon={ArrowDown01Icon}
          size={11}
        />{/snippet}
    </Menu>
    {@render mark(name)}
  </div>
{/snippet}

<article class="detail" data-sheet={sheet || undefined} aria-label={m.task_detail()}>
  <header class="bar">
    {#if sheet}<span></span><IconButton
        icon={Cancel01Icon}
        label={m.task_close_detail()}
        onclick={onclose}
      />{:else}<button type="button" class="back" data-tool-focus onclick={onclose}
        ><Icon icon={ArrowLeft01Icon} size={14} /><span>{m.task_back_list()}</span></button
      >{/if}
  </header>
  {#if session.state === "gone"}<div class="state" role="status">
      <p>{m.tasks_task_gone()}</p>
      <button type="button" class="plain" onclick={onclose}>{m.task_page_close()}</button>
    </div>
  {:else if session.state === "error" && !detail}<div class="state" role="alert">
      <p>{m.task_read_failed()}</p>
      <button type="button" class="plain" onclick={() => void session.refresh()}
        >{m.tasks_try_again()}</button
      >
    </div>
  {:else if !detail || !row}<div class="skeleton" role="status" aria-label={m.task_loading()}>
      <span style:--row="70%"></span><span style:--row="40%"></span><span style:--row="90%"></span>
    </div>
  {:else}
    {@const current = row}
    <div class="scroll">
      <div class="columns">
        <div class="main">
          <div class="heading">
            <TaskCheck
              status={current.status}
              label={m.tasks_check({ title: current.title, state: STATE_LABEL[current.status]() })}
              pending={model.writes.pending(id, "status")}
              ontoggle={() => model.toggle(current)}
            />
            <textarea
              class="title"
              rows="1"
              aria-label={m.tasks_title()}
              maxlength={256}
              bind:value={title}
              onfocus={() => (editingTitle = true)}
              onblur={commitTitle}
              onkeydown={(event) => {
                if (isComposing(event)) return;
                if (event.key === "Enter") {
                  event.preventDefault();
                  event.currentTarget.blur();
                } else if (event.key === "Escape") {
                  event.preventDefault();
                  event.stopPropagation();
                  title = current.title;
                  editingTitle = false;
                  event.currentTarget.blur();
                }
              }}></textarea>
          </div>
          {@render mark("title")}

          <div class="chips">{@render fields(current)}</div>

          {#if all || current.next_action || current.owner !== "you" || focus === "next" || editingNext}<label
              class="next"
            >
              <span class="field-label">{m.tasks_next_action()}</span>
              <input
                bind:this={nextField}
                type="text"
                maxlength={280}
                placeholder={m.tasks_next_placeholder()}
                bind:value={next}
                onfocus={() => (editingNext = true)}
                onblur={commitNext}
                onkeydown={(event) => {
                  if (isComposing(event)) return;
                  if (event.key === "Enter") {
                    event.preventDefault();
                    event.currentTarget.blur();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    next = current.next_action ?? "";
                    editingNext = false;
                    event.currentTarget.blur();
                  }
                }}
              />
              {@render mark("next")}
            </label>{/if}

          <div class="notes">
            {#if editingNotes || !notes.trim()}<textarea
                bind:this={notesField}
                aria-label={m.tasks_notes()}
                placeholder={m.tasks_notes_placeholder()}
                maxlength={16384}
                bind:value={notes}
                onfocus={() => (editingNotes = true)}
                onblur={commitNotes}
                onkeydown={(event) => {
                  if (event.key === "Enter" && (IS_MAC ? event.metaKey : event.ctrlKey)) {
                    event.preventDefault();
                    event.currentTarget.blur();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    event.currentTarget.blur();
                  }
                }}></textarea>{:else}<button
                type="button"
                class="rendered"
                aria-label={m.tasks_notes()}
                onclick={() => {
                  editingNotes = true;
                  requestAnimationFrame(() => notesField?.focus());
                }}><Markdown text={notes} compact /></button
              >{/if}
            {@render mark("description")}
          </div>

          <TaskSubtasks
            steps={detail.steps}
            pending={model.writes.pending(id, "steps")}
            onchange={steps}
          />
          {@render mark("steps")}

          {#if current.owner !== "you" || detail.sessions.length}<TaskAgent
              row={current}
              sessions={detail.sessions}
              pending={model.writes.pending(id)}
              onstart={() => void model.startAgent(current).then(() => session.refresh())}
              onstop={(long) => stop(current, long)}
            />{/if}

          <TaskLinks
            {detail}
            focus={focus === "link"}
            onlink={(url) => run({ kind: "link", task: id, url, title: null })}
            onunlink={(link) => run({ kind: "unlink", task: id, link })}
          />

          <TaskActivity
            entries={session.activity}
            more={session.moreActivity}
            {today}
            onolder={() => void session.loadOlderActivity()}
            oncomment={(text) => run({ kind: "comment", task: id, text })}
          />
        </div>
      </div>
    </div>
  {/if}
</article>

{#snippet fields(current: TaskRow)}
  {@const due = dueOf(current.due_date, today)}
  {#if all || (current.status !== "ready" && current.status !== "inbox")}{@render chip(
      m.tasks_state(),
      "status",
      stateEntries(current.status),
      // The place chip says Inbox; the state of a task still there reads as new.
      current.status === "inbox" ? m.tasks_state_new() : STATE_LABEL[current.status](),
      (one) => choose(current, one),
    )}{/if}
  {#if all || current.owner !== "you"}{@render chip(
      m.tasks_owner(),
      "owner",
      ownerEntries(current.owner, current.agent?.kind ?? null),
      ownerLabel,
      (one) => choose(current, one),
    )}{/if}
  {@render chip(
    m.tasks_home(),
    "home",
    homeEntries(
      model.areas.areas,
      model.projects.projects,
      { area: current.area, project: current.project?.id ?? null },
      current.project === null,
    ),
    homeLabel,
    (one) => choose(current, one),
  )}
  <div class="field">
    <span class="field-label">{m.task_date()}</span>
    <DatePicker
      due={current.due_date}
      time={current.due_time}
      {today}
      label={m.task_date()}
      onselect={(date, time) =>
        void write(
          "schedule",
          field.schedule(date, time),
          field.schedule(current.due_date, current.due_time),
        )}
    >
      {#snippet trigger({ props })}<button
          {...props}
          type="button"
          class="chip"
          data-tone={due?.tone}
          ><span class="chip-value"
            >{due
              ? `${due.label}${current.due_time ? ` ${timeLabel(current.due_time)}` : ""}`
              : m.task_due_none()}</span
          ></button
        >{/snippet}
    </DatePicker>
    {@render mark("schedule")}
  </div>
  {#if all || current.priority !== "none"}<div class="field">
      <span class="field-label">{m.task_priority()}</span>
      <Menu
        label={m.task_priority()}
        entries={priorityEntries(current.priority)}
        triggerClass="chip"
        onselect={(one) => choose(current, one)}
      >
        {#snippet trigger()}<Icon icon={PRIORITY_ICON[current.priority]} size={13} /><span
            class="chip-value">{PRIORITY_LABEL[current.priority]()}</span
          >{/snippet}
      </Menu>
      {@render mark("priority")}
    </div>{/if}
  {#if all || detail?.repeat || repeatOpen}<div class="field">
      <span class="field-label">{m.tasks_repeat()}</span>
      <Menu
        label={m.tasks_repeat()}
        entries={repeatEntries}
        triggerClass="chip"
        bind:open={repeatOpen}
        onselect={setRepeat}
      >
        {#snippet trigger()}<span class="chip-value"
            >{detail?.repeat
              ? REPEAT_LABEL[presetOf(detail.repeat) ?? "custom"]()
              : current.due_date
                ? m.tasks_repeat_none()
                : m.tasks_repeat_needs_date()}</span
          >{/snippet}
      </Menu>
      {@render mark("repeat")}
    </div>{/if}
  {#if all || detail?.reminders.length}<div class="field">
      <span class="field-label">{m.tasks_reminder()}</span>
      <Menu
        label={m.tasks_reminder()}
        entries={reminderEntries}
        triggerClass="chip"
        onselect={setReminder}
      >
        {#snippet trigger()}<span class="chip-value"
            >{detail?.reminders.length
              ? reminderOf(detail.reminders) !== null
                ? reminderLabel(reminderOf(detail.reminders)!)
                : m.tasks_reminder_set()
              : current.due_time
                ? m.tasks_reminder_none()
                : m.tasks_reminder_needs_time()}</span
          >{/snippet}
      </Menu>
      {@render mark("reminders")}
    </div>{/if}
  {#if all || current.deadline}<div class="field">
      <span class="field-label">{m.task_deadline()}</span>
      <DatePicker
        due={current.deadline}
        {today}
        timeless
        label={m.task_deadline()}
        clearLabel={m.task_deadline_clear()}
        onselect={(date) =>
          void write("deadline", field.deadline(date), field.deadline(current.deadline))}
      >
        {#snippet trigger({ props })}<button {...props} type="button" class="chip"
            ><span class="chip-value"
              >{current.deadline
                ? shortDay(current.deadline, today, DAY_WORDS)
                : m.task_deadline_none()}</span
            ></button
          >{/snippet}
      </DatePicker>
      {@render mark("deadline")}
    </div>{/if}
  <button type="button" class="chip more-chip" aria-expanded={all} onclick={() => (all = !all)}
    >{all ? m.task_fewer_fields() : m.task_more_fields()}</button
  >
{/snippet}

<style>
  .detail {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
    min-inline-size: 0;
  }

  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex: none;
    padding: 0 8px 4px;
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    block-size: 26px;
    padding: 0 8px 0 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .back:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .scroll {
    flex: 1;
    min-block-size: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .columns {
    display: flex;
    gap: 16px;
    padding: 0 16px 20px;
  }

  .main {
    display: grid;
    flex: 1;
    align-content: start;
    gap: 14px;
    min-inline-size: 0;
  }

  .heading {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding-block-start: 4px;
  }

  .heading :global(.task-check) {
    margin-block-start: 3px;
  }

  .title {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.015em;
    line-height: 24px;
    resize: none;
    outline: none;
    field-sizing: content;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-inline: -6px;
  }

  .field-label {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 550;
  }

  .chips .field-label {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .field {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
  }

  .detail :global(.chip) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-inline-size: 100%;
    block-size: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .detail .more-chip {
    background: transparent;
    color: var(--color-muted);
  }

  .detail :global(.chip:hover),
  .detail :global(.chip[data-state="open"]) {
    background: var(--color-fill-hover);
  }

  .detail :global(.chip:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .detail :global(.chip[data-tone="overdue"]) {
    color: var(--color-danger);
  }

  .detail :global(.chip-value) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .next {
    display: grid;
    gap: 4px;
  }

  .next input {
    block-size: 30px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    outline: none;
  }

  .notes {
    display: grid;
    gap: 4px;
  }

  .notes textarea {
    min-block-size: 44px;
    max-block-size: 420px;
    margin-inline: -8px;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    line-height: 19px;
    resize: none;
    outline: none;
    field-sizing: content;
  }

  .next input:focus {
    box-shadow: var(--shadow-field-focus);
  }

  .notes textarea:hover {
    background: var(--color-fill-hover);
  }

  .notes textarea:focus {
    background: transparent;
  }

  .rendered {
    display: block;
    padding: 6px 8px;
    margin-inline: -8px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: text;
  }

  .rendered:hover {
    background: var(--color-fill-hover);
  }

  .plain {
    block-size: 26px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .back:focus-visible,
  .rendered:focus-visible,
  .plain:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .pending,
  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .mark {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--color-danger);
    font-size: var(--text-caption);
  }

  .mark button {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-accent);
    font: inherit;
    cursor: default;
  }

  .state {
    display: grid;
    gap: 10px;
    justify-items: start;
    padding: 24px 16px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .state p {
    margin: 0;
  }

  .skeleton {
    display: grid;
    gap: 10px;
    padding: 8px 16px;
  }

  .skeleton span {
    display: block;
    block-size: 18px;
    border-radius: var(--radius-inset);
    background: linear-gradient(to right, var(--color-fill) var(--row), transparent var(--row));
    opacity: 0.6;
  }
</style>
