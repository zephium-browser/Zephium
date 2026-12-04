<script lang="ts">
  import { agentIntent, agentSessions } from "$domain/agent-sessions";
  import * as m from "$shared/i18n/messages";
  import type { AgentAnswerV1, AgentRefusalV1, AgentRequestV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { fromNeed, selectChoice, type AgentRequestCardProps } from "../lib/request";
  import { providerMark, refusalLabel, secondaryOption } from "../lib/words";
  import Diff from "./Diff.svelte";
  import Markdown from "./Markdown.svelte";

  let props:
    AgentRequestCardProps | { session: string; request: AgentRequestV1; density: "inline" } =
    $props();
  const session = $derived("need" in props ? props.need.session : props.session);
  const request = $derived("need" in props ? fromNeed(props.need) : props.request);
  const body = $derived(request.kind);
  const owner = $derived(agentSessions.session(session)?.provider);
  const uid = $props.id();
  const title = $derived.by(() => {
    const agent = owner?.label ?? m.desk_agent_other();
    switch (body.kind) {
      case "command":
        return m.agent_asks_command({ agent });
      case "edit":
        return m.agent_asks_edit({ agent });
      case "permission":
        return m.agent_asks_permission({ agent });
      case "tool":
        return m.agent_asks_tool({ agent, tool: body.title || body.name });
      case "question":
        return m.agent_asks_question({ agent });
      case "plan":
        return m.agent_asks_plan({ agent });
      default:
        return m.agent_asks_other({ agent });
    }
  });
  let answers = $state.raw<string[][]>([]);
  let pending = $state(false);
  let awaiting = $state(false);
  let error = $state<AgentRefusalV1 | null>(null);

  async function answer(value: AgentAnswerV1) {
    if (pending || awaiting) return;
    const id = request.id;
    pending = true;
    error = null;
    const result = await agentIntent((client) => client.answer(session, id, value), session);
    if (request.id !== id) return;
    pending = false;
    if (result.kind === "settled") awaiting = true;
    else error = result.reason;
  }
</script>

<section aria-labelledby={uid} class="request" class:compact={props.density === "list"}>
  <header>
    {#if owner}<ProviderMark provider={providerMark(owner)} size={16} />{/if}
    <h2 id={uid}>{title}</h2>
  </header>
  <div class="body">
    {#if body.kind === "command"}
      <pre class="command">{body.command}</pre>
      {#if body.reason}<p class="reason">{body.reason}</p>{/if}
      <p class="where" title={body.cwd}>{m.agent_asks_in({ folder: body.cwd })}</p>
    {:else if body.kind === "edit"}
      {#if body.reason}<p class="reason">{body.reason}</p>{/if}
      <ul class="files">
        {#each body.files as file, index (index)}<li>{file}</li>{/each}
      </ul>
      {#if body.diff}<Diff diff={body.diff} path={body.files[0] ?? ""} />{/if}
    {:else if body.kind === "permission"}
      <p class="reason">{body.summary}</p>
    {:else if body.kind === "tool"}
      {#if body.input}<pre class="command">{body.input}</pre>{/if}
    {:else if body.kind === "question"}
      {#each body.questions as question, index (question.id)}
        <fieldset disabled={pending || awaiting}>
          <legend>{question.text}</legend>
          {#each question.options as option, at (at)}
            <label>
              <input
                type={question.multiple ? "checkbox" : "radio"}
                name={`${uid}-${index}`}
                checked={answers[index]?.includes(option.label) ?? false}
                onchange={() => {
                  const next = [...answers];
                  next[index] = selectChoice(question, answers[index] ?? [], option.label);
                  answers = next;
                }}
              />
              <span
                >{option.label}{#if option.description}<small>{option.description}</small
                  >{/if}</span
              >
            </label>
          {/each}
        </fieldset>
      {/each}
    {:else if body.kind === "plan"}
      <div class="plan"><Markdown text={body.markdown} /></div>
    {:else}
      <p class="reason">{body.message}</p>
    {/if}
  </div>
  <div class="actions">
    {#if body.kind === "question" && body.questions.length > 0}
      <Button
        variant="primary"
        disabled={pending || awaiting || body.questions.some((_, index) => !answers[index]?.length)}
        onclick={() => void answer({ kind: "answers", answers })}>{m.agent_answer()}</Button
      >
    {/if}
    {#each request.options as option, index (index)}
      <Button
        variant={secondaryOption(option.kind)
          ? "ghost"
          : option.kind === "allow_once"
            ? "primary"
            : "secondary"}
        disabled={pending || awaiting}
        onclick={() => void answer({ kind: "option", native: option.native })}
        >{option.label}</Button
      >
    {/each}
    {#if body.kind === "question" && !request.options.length}
      <Button
        variant="ghost"
        disabled={pending || awaiting}
        onclick={() => void answer({ kind: "cancel" })}>{m.agent_cancel()}</Button
      >
    {/if}
  </div>
  {#if error}<p class="error" role="alert">{refusalLabel(error)}</p>{/if}
  {#if awaiting}<p class="where" role="status">{m.agent_waiting_answer()}</p>{/if}
</section>

<style>
  .request {
    display: grid;
    gap: 10px;
    padding: 14px 16px;
    border-radius: var(--radius-card);
    background: var(--color-surface);
    box-shadow: var(--shadow-card);
    overflow-wrap: anywhere;
  }

  .compact {
    gap: 8px;
    padding: 12px;
  }

  header,
  .actions,
  label {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .actions {
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
  }

  h2 {
    margin: 0;
    font-size: var(--text-reading);
    font-weight: 600;
  }

  .body {
    display: grid;
    gap: 8px;
    user-select: text;
  }

  p,
  ul,
  pre {
    margin: 0;
  }

  .command {
    max-block-size: 160px;
    padding: 10px 12px;
    overflow: auto;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    font: var(--text-label) / 1.5 var(--font-mono);
    white-space: pre-wrap;
  }

  .reason {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .where,
  small {
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .where {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .files {
    padding: 0;
    list-style: none;
    font: var(--text-caption) var(--font-mono);
  }

  .plan {
    max-block-size: 240px;
    overflow: auto;
  }

  .error {
    color: var(--color-danger);
    font-size: var(--text-label);
  }

  fieldset {
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-block-end: 4px;
    font-weight: 550;
  }

  label {
    align-items: flex-start;
    padding-block: 4px;
  }

  small {
    display: block;
  }
</style>
