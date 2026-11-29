<script lang="ts">
  import { agentIntent } from "$domain/agent-sessions";
  import * as m from "$shared/i18n/messages";
  import type { AgentAnswerV1, AgentRefusalV1, AgentRequestV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import { fromNeed, selectChoice, type AgentRequestCardProps } from "../lib/request";
  import { refusalLabel, secondaryOption } from "../lib/words";
  import Diff from "./Diff.svelte";
  import Markdown from "./Markdown.svelte";

  let props:
    AgentRequestCardProps | { session: string; request: AgentRequestV1; density: "inline" } =
    $props();
  const session = $derived("need" in props ? props.need.session : props.session);
  const request = $derived("need" in props ? fromNeed(props.need) : props.request);
  const body = $derived(request.kind);
  const uid = $props.id();
  const title = $derived(
    {
      command: m.agent_command,
      edit: m.agent_edit,
      permission: m.agent_permission,
      tool: m.agent_tool,
      question: m.agent_question,
      plan: m.agent_plan,
      elicitation: m.agent_elicitation,
    }[body.kind](),
  );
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
    <span class="indicator" aria-hidden="true"></span>
    <h2 id={uid}>{title}</h2>
  </header>
  <div class="body">
    {#if body.kind === "command"}
      <pre>{body.command}</pre>
      <p class="folder" title={body.cwd}>{body.cwd}</p>
      {#if body.reason}<p>{body.reason}</p>{/if}
    {:else if body.kind === "edit"}
      <ul>
        {#each body.files as file, index (index)}<li>{file}</li>{/each}
      </ul>
      {#if body.reason}<p>{body.reason}</p>{/if}
      {#if body.diff}<Diff diff={body.diff} />{/if}
    {:else if body.kind === "permission"}
      <p>{body.summary}</p>
    {:else if body.kind === "tool"}
      <p>{body.title || body.name}</p>
      {#if body.input}<pre>{body.input}</pre>{/if}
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
      <Markdown text={body.markdown} />
    {:else}
      <p>{body.message}</p>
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
        variant={secondaryOption(option.kind) ? "ghost" : "primary"}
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
  {#if awaiting}<p class="folder" role="status">{m.agent_waiting_answer()}</p>{/if}
</section>

<style>
  .request {
    display: grid;
    gap: 12px;
    padding: 12px;
    border: 1px solid color-mix(in srgb, var(--color-accent) 34%, var(--color-border));
    border-radius: var(--radius-row);
    background: color-mix(in srgb, var(--color-accent) 6%, var(--color-surface));
    overflow-wrap: anywhere;
  }

  .compact {
    gap: 8px;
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
  }

  h2 {
    margin: 0;
    font-size: var(--text-page-title);
    font-weight: 650;
  }

  .indicator {
    inline-size: 7px;
    block-size: 7px;
    border-radius: var(--radius-capsule);
    background: var(--color-accent);
    border: 1px solid currentcolor;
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

  ul {
    padding-inline-start: 18px;
  }

  pre {
    padding: 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    font-family: var(--font-mono);
    white-space: pre-wrap;
  }

  .folder,
  small {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .error {
    color: var(--color-danger);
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
