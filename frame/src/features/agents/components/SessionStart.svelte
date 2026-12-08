<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { on } from "svelte/events";
  import { agentIntent, agentSessions, type AgentTransport } from "$domain/agent-sessions";
  import type { SessionStartProps } from "$domain/sessions";
  import { surface } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import type {
    AgentFolderV1,
    AgentHandoffChipV1,
    AgentProviderV1,
    AgentRefusalV1,
    Capabilities,
  } from "$shared/ipc/bindings";
  import { isComposing } from "$shared/lib/keyboard";
  import Button from "$shared/ui/Button";
  import { rememberedAgent } from "../lib/field-agent";
  import { areaTask } from "../lib/source";
  import { keepDraft } from "../lib/start-draft";
  import { fileName } from "../lib/turns";
  import { agentKind, fullAccess, refusalLabel } from "../lib/words";
  import Composer from "./Composer.svelte";
  import FolderTrust from "./FolderTrust.svelte";
  import SessionHeader from "./SessionHeader.svelte";
  import SessionOptions from "./SessionOptions.svelte";

  let {
    profile,
    space,
    area,
    agent,
    text,
    review,
    desk = null,
    spot,
    onclose,
    onstarted,
  }: SessionStartProps = $props();
  const source = $derived(review ? agentSessions.session(review) : undefined);
  /** Why the agent cannot start, with the one thing to do about it. */
  type Problem =
    | { kind: "none" }
    | { kind: "missing" }
    | { kind: "update" }
    | { kind: "signed_out" }
    | { kind: "refused"; reason: AgentRefusalV1 };
  let provider = $state.raw<AgentProviderV1 | null>(null);
  let capabilities = $state.raw<Capabilities | null>(null);
  let folder = $state.raw<AgentFolderV1 | null>(null);
  let fresh = $state(false);
  let problem = $state.raw<Problem | null>(null);
  let pending = $state(false);
  let editor = $state<HTMLTextAreaElement>();
  let handoff: AgentHandoffChipV1 | null = null;
  let live = true;
  let attempt = 0;
  const asked = $derived(
    agent === "codex"
      ? m.work_agent_codex()
      : agent === "claude_code"
        ? m.work_agent_claude()
        : agent === "gemini"
          ? m.work_agent_gemini()
          : "",
  );
  const name = $derived(provider?.provider.label ?? asked);
  const untrusted = $derived(!review && !fresh && !!folder && !folder.trusted);
  const mode = $derived(capabilities?.modes.find((choice) => !fullAccess(choice.id))?.id ?? "");
  const title = $derived(
    review && name ? m.agent_review_with({ agent: name }) : name || m.agent_new(),
  );

  $effect(() => {
    const input = editor;
    if (input) untrack(() => input.focus({ preventScroll: true }));
  });

  onMount(() => {
    void prepare();
    return () => (live = false);
  });

  function intent<T>(call: (client: AgentTransport) => Promise<T>) {
    return agentIntent(call, { profile, space });
  }

  function chosen(rows: readonly AgentProviderV1[]) {
    if (agent) return rows.find((row) => agentKind(row.provider) === agent) ?? null;
    const remembered = rememberedAgent();
    const valid = rows.filter((row) => !row.below_floor && row.signed_in.kind !== "no");
    return (
      valid.find((row) => agentKind(row.provider) === remembered) ?? valid[0] ?? rows[0] ?? null
    );
  }

  /** Finds the agent, its choices and its folder, then starts it unless the folder needs trust. */
  async function prepare() {
    const run = ++attempt;
    problem = null;
    const task = area ? areaTask(profile, space, area) : null;
    if (area && !task) return void (problem = { kind: "refused", reason: "not_found" });
    const [listed, place, chip] = await Promise.all([
      intent((client) => client.providers(false)),
      review || folder || fresh ? null : intent((client) => client.defaultFolder(space, task)),
      review ? intent((client) => client.resolveHandoff(review, { session: review })) : null,
    ]);
    if (!live || run !== attempt) return;
    if (listed.kind === "refused")
      return void (problem = { kind: "refused", reason: listed.reason });
    const row = chosen(listed.value.filter((one) => one.path));
    provider = row;
    if (!row) return void (problem = { kind: "missing" });
    if (row.below_floor) return void (problem = { kind: "update" });
    if (row.signed_in.kind === "no") return void (problem = { kind: "signed_out" });
    if (place?.kind === "refused")
      return void (problem = { kind: "refused", reason: place.reason });
    if (place) {
      folder = place.value;
      fresh = !place.value;
    }
    const options = await intent((client) => client.launchOptions(row.provider));
    if (!live || run !== attempt) return;
    if (options.kind === "refused")
      return void (problem = { kind: "refused", reason: options.reason });
    capabilities = options.value;
    handoff = chip?.kind === "settled" ? chip.value : null;
    problem = { kind: "none" };
    if (!untrusted) await start();
  }

  async function start() {
    const label = provider?.provider;
    if (!label || !mode || pending) return;
    const task = area ? areaTask(profile, space, area) : null;
    pending = true;
    const at = desk ? (spot?.() ?? null) : null;
    const choice = folder;
    const result = await intent((client) =>
      client.start({
        ...(desk ? { desk, at } : {}),
        space,
        task,
        folder: review
          ? { kind: "session", session: review }
          : choice && !fresh
            ? { kind: "grant", grant: choice.grant }
            : { kind: "new_folder" },
        provider: label.kind,
        acp_agent: label.acp_agent,
        model: null,
        effort: null,
        mode,
        confirm_full_access: false,
        text: text?.trim() || (review && source ? reviewText() : ""),
        attachments: [],
        handoff: handoff?.source ?? null,
      }),
    );
    if (!live) return;
    pending = false;
    if (result.kind === "refused") {
      if (result.reason === "needs_trust" && choice) folder = { ...choice, trusted: false };
      else problem = { kind: "refused", reason: result.reason };
      return;
    }
    const session = result.value.session;
    keepDraft(session, editor?.value ?? "");
    agentSessions.expect(session);
    if (review && desk) agentSessions.joinReview(desk, review, session);
    onstarted(session, at);
  }

  function reviewText() {
    return source
      ? m.agent_review_prompt({ agent: source.provider.label, title: source.title })
      : "";
  }

  async function trust() {
    const chosenFolder = folder;
    if (!chosenFolder || pending) return;
    pending = true;
    const result = await intent((client) => client.trustFolder(chosenFolder.grant));
    if (!live) return;
    pending = false;
    if (result.kind === "refused") problem = { kind: "refused", reason: result.reason };
    else if (folder === chosenFolder) {
      folder = { ...chosenFolder, trusted: true };
      await start();
    }
  }

  async function pickFolder() {
    if (pending) return;
    pending = true;
    const result = await intent((client) => client.pickFolder());
    if (!live) return;
    pending = false;
    if (result.kind === "refused") problem = { kind: "refused", reason: result.reason };
    else if (result.value) {
      folder = result.value;
      fresh = false;
      if (result.value.trusted) await start();
    }
  }

  async function useNewFolder() {
    fresh = true;
    await start();
  }

  async function openSettings() {
    await surface.open("settings");
    if (live && !surface.navigationFailed()) onclose();
  }

  function keydown(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event) || event.key !== "Escape") return;
    event.preventDefault();
    if (!pending) onclose();
  }
</script>

<div
  class="start"
  aria-label={m.agent_working_title()}
  role="region"
  {@attach (element) => on(element, "keydown", keydown)}
>
  <SessionHeader
    provider={provider?.provider ?? null}
    {title}
    stateText={problem?.kind === "none" && !untrusted ? m.agent_starting() : undefined}
    facts={capabilities ? facts : undefined}
  />
  {#snippet facts()}{#if capabilities}<SessionOptions
        {capabilities}
        model={null}
        {mode}
        effort={null}
        folder={review && source
          ? { name: source.folder_name, path: source.folder_display }
          : folder && !fresh
            ? { name: fileName(folder.display), path: folder.display }
            : { name: m.agent_new_folder(), path: m.agent_new_folder() }}
        disabled
        onchange={() => {}}
      />{/if}{/snippet}
  <div class="room"></div>
  <div class="base">
    {#if problem && problem.kind !== "none"}
      <div class="problem" role="status">
        <p>
          {#if problem.kind === "missing"}{name
              ? m.agent_start_missing({ agent: name })
              : m.agent_start_none()}
          {:else if problem.kind === "update"}{m.agent_start_update({ agent: name })}
          {:else if problem.kind === "signed_out"}{m.agent_start_signed_out({ agent: name })}
          {:else}{refusalLabel(problem.reason)}{/if}
        </p>
        {#if problem.kind === "refused"}
          <Button
            variant="secondary"
            size="compact"
            disabled={pending}
            onclick={() => void prepare()}>{m.agent_try_again()}</Button
          >
        {:else}
          <Button variant="secondary" size="compact" onclick={() => void openSettings()}
            >{m.agent_open_settings()}</Button
          >
        {/if}
      </div>
    {:else if untrusted && folder}
      <FolderTrust {folder} {pending} ontrust={() => void trust()}>
        {#snippet more()}<Button
            variant="ghost"
            disabled={pending}
            onclick={() => void pickFolder()}>{m.agent_other_folder()}</Button
          ><Button variant="ghost" disabled={pending} onclick={() => void useNewFolder()}
            >{m.agent_use_new_folder()}</Button
          >{/snippet}
      </FolderTrust>
      {#if folder.protected}<p class="quiet">{m.agent_protected_folder()}</p>{/if}
    {/if}
    <Composer
      provider={name || undefined}
      onsend={async () => false}
      canSend={false}
      placeholder={m.agent_task_placeholder()}
      sendLabel={m.agent_admitting()}
      bind:focusEditor={editor}
    />
  </div>
</div>

<style>
  .start {
    display: flex;
    flex-direction: column;
    min-block-size: 0;
    block-size: 100%;
    color: var(--color-text);
  }

  .room {
    flex: 1;
  }

  .base {
    display: grid;
    flex: none;
    gap: 10px;
    inline-size: min(100%, 760px);
    margin-inline: auto;
    padding: 4px 24px 20px;
    box-sizing: border-box;
  }

  .problem {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
  }

  .problem p {
    flex: 1;
    margin: 0;
  }

  .quiet {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
