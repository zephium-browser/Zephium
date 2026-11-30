<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { CaptureReader } from "$domain/tasks";
  import type {
    CaptureContext,
    CaptureReading_Serialize as CaptureReading,
  } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import TokenText, { liveSpans } from "$shared/ui/TokenText";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { fitTextarea, scrollParent } from "$shared/lib/fit";
  import type { TasksModel } from "../lib/model.svelte";
  import { DAY_WORDS, PRIORITY_LABEL, refusalText } from "../lib/labels";
  import { shortDay, timeLabel } from "../lib/calendar";
  import { AGENTS } from "../lib/menus";

  let {
    model,
    context,
    day = null,
    today,
    onclose,
  }: {
    model: TasksModel;
    /** The home the view gives a task that names none. */
    context: CaptureContext;
    /** The day an Upcoming section gives a task that names none. */
    day?: string | null;
    today: string;
    onclose: () => void;
  } = $props();

  const reader = new CaptureReader(
    untrack(() => model.profile),
    () => today,
  );
  let text = $state("");
  let reading = $state.raw<CaptureReading | null>(null);
  let readFrom = "";
  let scroll = $state(0);
  let spans = $derived(reading ? liveSpans(text, readFrom, reading.spans) : []);
  let pending = $state(false);
  let failure = $state<string | null>(null);
  let field = $state<HTMLTextAreaElement>();

  onMount(() => {
    field?.focus();
    return () => reader.cancel();
  });

  async function read(value: string) {
    if (!value.trim()) {
      reader.cancel();
      reading = null;
      return;
    }
    const read = await reader.read(value, context);
    if (read === null) return;
    readFrom = value;
    reading = read.ok ? read.value : null;
  }

  /** The line's reading in a few words: where it goes, when, and who does it. */
  let parts = $derived.by(() => {
    const value = reading;
    if (value === null) return [];
    const home = value.project
      ? model.names.project(value.project)
      : value.area
        ? model.names.area(value.area)
        : context.area
          ? model.names.area(context.area)
          : m.tasks_reading_inbox();
    const date = value.date ?? day;
    const chosen = typeof value.agent === "object" && value.agent ? value.agent.selected : null;
    const agent =
      value.agent === "needs_agent"
        ? m.tasks_reading_choose_agent()
        : chosen
          ? (AGENTS.find((one) => one.provider === chosen.provider)?.label ?? m.tasks_an_agent())
          : null;
    return [
      home,
      date ? shortDay(date, today, DAY_WORDS) : null,
      value.time ? timeLabel(value.time) : null,
      value.repeat ? m.tasks_repeats() : null,
      value.priority !== "none" ? PRIORITY_LABEL[value.priority]() : null,
      agent,
    ].filter((part): part is string => !!part);
  });
  let ambiguous = $derived(
    reading?.ambiguities[0]
      ? text.slice(reading.ambiguities[0].span.start_utf16, reading.ambiguities[0].span.end_utf16)
      : null,
  );

  async function commit() {
    const line = text.trim();
    if (!line || pending) return;
    pending = true;
    failure = null;
    // A day from the view is said the way Rust's grammar reads one, at the end of the line.
    const dated = day && !reading?.date ? `${line} ${day}` : line;
    const outcome = await model.capture(dated, context);
    pending = false;
    if (outcome.kind === "refused") {
      failure = refusalText(outcome.error);
      return;
    }
    if (outcome.kind === "pending") return;
    text = "";
    reading = null;
    requestAnimationFrame(() => field?.focus());
  }

  function keydown(event: KeyboardEvent) {
    if (isComposing(event)) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void commit();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    }
  }
</script>

<div class="composer" data-pending={pending || undefined}>
  <div class="line">
    <span class="plus" aria-hidden="true"><Icon icon={Add01Icon} size={14} /></span>
    <div class="words">
      <TokenText {text} {spans} priority={reading?.priority} wrap y={scroll} />
      <textarea
        bind:this={field}
        rows="1"
        aria-label={m.tasks_composer_label()}
        aria-describedby="task-composer-reading"
        aria-invalid={failure ? true : undefined}
        placeholder={m.tasks_composer_placeholder()}
        maxlength={2000}
        readonly={pending}
        value={text}
        oninput={(event) => {
          text = event.currentTarget.value;
          failure = null;
          fitTextarea(event.currentTarget, scrollParent(event.currentTarget));
          void read(text);
        }}
        onscroll={(event) => (scroll = event.currentTarget.scrollTop)}
        onkeydown={keydown}></textarea>
    </div>
  </div>
  <p class="reading" id="task-composer-reading" aria-live="polite">
    {#if failure}<span class="failure" role="alert">{failure}</span>
    {:else if pending}{m.tasks_composer_adding()}
    {:else if ambiguous}{m.tasks_reading_ambiguous({ text: ambiguous })}
    {:else}{#each parts as part, index (index)}{#if index > 0}<span class="dot" aria-hidden="true"
            >·</span
          >{/if}<span>{part}</span>{/each}{/if}
  </p>
</div>

<style>
  .composer {
    display: grid;
    gap: 2px;
    margin: 4px 0 6px;
    padding: 8px 10px 6px;
    border-radius: var(--radius-field);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
  }

  .composer:focus-within {
    box-shadow: var(--shadow-field-focus);
  }

  .line {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .plus {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 18px;
    block-size: 18px;
    color: var(--color-faint);
  }

  /* The tokens are drawn under the words in the same box and font, with room
     under the last line for a date's underline, as the launcher's line has. */
  .words {
    display: grid;
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    padding-block-end: 5px;
    margin-block-end: -5px;
    font-size: var(--text-body);
    line-height: 18px;
  }

  .words > :global(*) {
    grid-area: 1 / 1;
  }

  textarea {
    position: relative;
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    line-height: 18px;
    resize: none;
    outline: none;
  }

  textarea::placeholder {
    color: var(--color-faint);
  }

  .composer[data-pending] textarea {
    color: var(--color-muted);
  }

  .reading {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    min-block-size: 16px;
    margin: 0;
    padding-inline-start: 28px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .dot {
    color: var(--color-faint);
  }

  .failure {
    color: var(--color-danger);
  }
</style>
