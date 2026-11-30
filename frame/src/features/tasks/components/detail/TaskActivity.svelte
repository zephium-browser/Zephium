<script lang="ts">
  import { commands } from "$shared/ipc/bindings";
  import type {
    ActivityEntry_Serialize as ActivityEntry,
    GithubEventKind,
  } from "$shared/ipc/bindings";
  import Markdown from "$shared/ui/Markdown";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { IS_MAC } from "$shared/platform";
  import { STATE_LABEL } from "../../lib/labels";
  import { formatDay, shortDay } from "../../lib/calendar";
  import { DAY_WORDS } from "../../lib/labels";

  let {
    entries,
    more,
    today,
    onolder,
    oncomment,
  }: {
    entries: readonly ActivityEntry[];
    more: boolean;
    today: string;
    onolder: () => void;
    /** Resolves to a refusal's words, or null once native holds the comment. */
    oncomment: (text: string) => Promise<string | null>;
  } = $props();

  let draft = $state("");
  let sending = $state(false);
  let failure = $state<string | null>(null);

  const EVENT: Record<GithubEventKind, () => string> = {
    opened: m.tasks_gh_opened,
    closed: m.tasks_gh_closed,
    reopened: m.tasks_gh_reopened,
    merged: m.tasks_gh_merged,
    review_requested: m.tasks_gh_review_requested,
    renamed: m.tasks_gh_renamed,
  };
  const CLOCK = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

  function who(entry: ActivityEntry): string {
    const actor = entry.actor;
    if (actor.kind === "you") return m.tasks_actor_you();
    if (actor.kind === "system") return m.tasks_actor_system();
    if (actor.kind === "github") return actor.login;
    if (actor.kind === "agent")
      return actor.provider === "codex"
        ? "Codex"
        : actor.provider === "claude"
          ? "Claude Code"
          : m.tasks_actor_agent();
    return m.tasks_actor_agent();
  }

  function line(entry: ActivityEntry): string {
    const kind = entry.kind;
    const name = who(entry);
    switch (kind.kind) {
      case "created":
        return m.tasks_act_created({ who: name });
      case "state":
        return m.tasks_act_state({ who: name, state: STATE_LABEL[kind.to]() });
      case "field":
        return m.tasks_act_field({ who: name });
      case "completed_occurrence":
        return m.tasks_act_occurrence({ who: name, day: shortDay(kind.date, today, DAY_WORDS) });
      case "comment":
        return m.tasks_act_comment({ who: name });
      case "session":
        return m.tasks_act_session({ who: name, summary: kind.summary });
      case "github_comment":
        return m.tasks_act_github_comment({ author: kind.author });
      case "github_event":
        return m.tasks_act_github_event({ event: EVENT[kind.event]() });
      case "answered":
        return m.tasks_act_answered({ who: name, item: kind.item_title });
      case "linked":
        return m.tasks_act_linked({ who: name });
      case "unlinked":
        return m.tasks_act_unlinked({ who: name });
      case "moved":
        return m.tasks_act_moved({ who: name });
      case "pickup_requested":
        return m.tasks_act_pickup({ who: name });
      case "stopped":
        return m.tasks_act_stopped({ who: name });
    }
  }

  function when(at: string): string {
    const value = /^\d+$/u.test(at) ? Number(at) : Date.parse(at);
    if (!Number.isFinite(value)) return "";
    const date = new Date(value);
    const day = formatDay(new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate())));
    return day === today ? CLOCK.format(date) : shortDay(day, today, DAY_WORDS);
  }

  /** Links in text from outside open as pages; nothing is followed on its own. */
  function follow(event: MouseEvent, href: string) {
    event.preventDefault();
    if (/^https?:\/\//iu.test(href)) void commands.browserOpenUrl(href, true);
  }

  async function send() {
    const text = draft.trim();
    if (!text || sending) return;
    sending = true;
    failure = await oncomment(text.slice(0, 4000));
    sending = false;
    if (failure === null) draft = "";
  }
</script>

<section class="activity" aria-label={m.tasks_activity()}>
  <h3>{m.tasks_activity()}</h3>
  {#if more}<button type="button" class="older" onclick={onolder}>{m.tasks_activity_older()}</button
    >{/if}
  <ol>
    {#each entries as entry, index (index)}<li data-kind={entry.kind.kind}>
        <p class="what">
          <span>{line(entry)}</span>{#if entry.kind.kind === "session" && entry.kind.files > 0}<span
              class="files">{m.tasks_act_files({ count: entry.kind.files })}</span
            >{/if}<time>{when(entry.at)}</time>
        </p>
        {#if entry.kind.kind === "comment" || entry.kind.kind === "github_comment"}
          {@const untrusted = entry.kind.kind === "github_comment" || entry.kind.untrusted}
          <div class="said" data-untrusted={untrusted || undefined}>
            <Markdown
              text={entry.kind.kind === "comment" ? entry.kind.text : entry.kind.body}
              compact
              onopenlink={follow}
            />
            {#if untrusted}<small>{m.tasks_untrusted()}</small>{/if}
          </div>
        {/if}
      </li>{/each}
  </ol>
  <form
    class="comment"
    onsubmit={(event) => {
      event.preventDefault();
      void send();
    }}
  >
    <textarea
      rows="1"
      aria-label={m.tasks_comment_placeholder()}
      placeholder={m.tasks_comment_placeholder()}
      maxlength={4000}
      readonly={sending}
      bind:value={draft}
      onkeydown={(event) => {
        if (isComposing(event)) return;
        if (event.key === "Enter" && (IS_MAC ? event.metaKey : event.ctrlKey)) {
          event.preventDefault();
          void send();
        }
      }}></textarea>
    {#if draft.trim()}<button type="submit" class="send" disabled={sending}
        >{m.tasks_comment_send()}</button
      >{/if}
  </form>
  {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
</section>

<style>
  .activity {
    display: grid;
    gap: 6px;
  }

  h3 {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  ol {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .what {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .what span:first-child {
    flex: 1;
    min-inline-size: 0;
  }

  .files,
  time {
    flex: none;
    color: var(--color-faint);
    font-variant-numeric: tabular-nums;
  }

  .said {
    margin: 4px 0 2px;
    padding: 8px 10px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .said[data-untrusted] {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  small {
    display: block;
    margin-block-start: 4px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .older {
    justify-self: start;
    padding: 2px 6px;
    margin-inline-start: -6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .older:hover {
    background: var(--color-fill-hover);
  }

  .comment {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    margin-block-start: 4px;
    padding: 6px 6px 6px 10px;
    border-radius: var(--radius-field);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
  }

  .comment:focus-within {
    box-shadow: var(--shadow-field-focus);
  }

  textarea {
    flex: 1;
    min-inline-size: 0;
    min-block-size: 20px;
    padding: 1px 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    line-height: 18px;
    resize: vertical;
    outline: none;
    field-sizing: content;
    max-block-size: 160px;
  }

  textarea::placeholder {
    color: var(--color-faint);
  }

  .send {
    flex: none;
    block-size: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-accent);
    color: var(--color-on-accent);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 550;
    cursor: default;
  }

  .send:disabled {
    opacity: 0.6;
  }

  .older:focus-visible,
  .send:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }

  .failure {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-label);
  }
</style>
