<script lang="ts">
  import { untrack } from "svelte";
  import { on } from "svelte/events";
  import { SvelteMap } from "svelte/reactivity";
  import { MoreHorizontalIcon } from "@hugeicons/core-free-icons";
  import {
    agentIntent,
    agentSessions,
    openAgentTranscript,
    type AgentOutcome,
  } from "$domain/agent-sessions";
  import type { SessionViewProps } from "$domain/sessions";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import type {
    AgentFolderV1,
    AgentRefusalV1,
    AttachmentV1,
    HandoffRef,
    SendDisposition,
  } from "$shared/ipc/bindings";
  import { isComposing } from "$shared/lib/keyboard";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import LazyView from "$shared/ui/LazyView";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { acceptsResult, resultDrop } from "../lib/handoff";
  import { fromNeed } from "../lib/request";
  import { failureLabel, fullAccess, providerMark, refusalLabel, stateLabel } from "../lib/words";
  import { handResult } from "../lib/source";
  import Composer from "./Composer.svelte";
  import FullAccess from "./FullAccess.svelte";

  import SessionOptions from "./SessionOptions.svelte";
  import FolderTrust from "./FolderTrust.svelte";
  const loadTranscript = () => import("./Transcript.svelte");
  const loadRequestCard = () => import("./RequestCard.svelte");

  let props: SessionViewProps = $props();
  let replacement = $state<string | null>(null);
  const session = $derived(replacement ?? props.session);
  const { profile, taskTitle, insetTop, onclose } = $derived(props);
  const row = $derived(agentSessions.matches(profile) ? agentSessions.session(session) : undefined);
  const present = $derived(!!row);
  let focus = $state.raw<ReturnType<typeof openAgentTranscript> | null>(null);
  const sessionState = $derived(focus?.transcript.state ?? row?.state);
  const working = $derived(sessionState?.kind === "working");
  const sendable = $derived(sessionState?.kind === "ready" || working);
  const pendingNeeds = $derived(agentSessions.requests(session));
  const requests = $derived.by(() => {
    const native = focus?.transcript;
    const current = new SvelteMap(
      pendingNeeds
        .filter((need) => !native?.settled.has(need.request))
        .map((need) => [need.request, fromNeed(need)]),
    );
    for (const [id, request] of native?.requests ?? []) current.set(id, request);
    return [...current.values()];
  });
  const handoff = $derived(agentSessions.handoff(session));
  let editor = $state<HTMLTextAreaElement>();
  let pending = $state(false);
  let error = $state<AgentRefusalV1 | null>(null);
  let sent = $state<SendDisposition | null>(null);
  /** The newest message of the person's the transcript shows; a send's note goes once a newer one does. */
  const lastAsk = $derived.by(() => {
    const transcript = focus?.transcript;
    if (!transcript) return null;
    for (let at = transcript.ids.length - 1; at >= 0; at--) {
      const id = transcript.ids[at]!;
      if (transcript.items.get(id)?.body.kind === "user") return id;
    }
    return null;
  });
  let sentAfter: string | null = null;
  $effect(() => {
    if (sent && lastAsk !== sentAfter) sent = null;
  });
  let dropping = $state(false);
  let handoffError = $state(false);
  let title = $state("");
  let editTitle = $state(false);
  let titleEditor = $state<HTMLInputElement>();
  let menu = $state(false);
  let handing = $state(false);
  let confirmMode = $state<string | null>(null);
  let chosenEffort = $state<string | null>(null);
  let repick = $state.raw<AgentFolderV1 | null>(null);
  let retry = $state(0);
  const targets = $derived(
    agentSessions
      .bySpace(tabs.activeSpaceId() ?? "")
      .filter((target) => target.session !== session),
  );

  $effect(() => {
    const id = session;
    void retry;
    if (!present) {
      focus = null;
      return;
    }
    const connection = openAgentTranscript(id);
    focus = connection;
    return () => connection.close();
  });
  $effect(() => {
    const input = editor;
    if (input) untrack(() => input.focus());
  });
  $effect(() => {
    if (handoff) untrack(() => editor?.focus());
  });
  $effect(() => titleEditor?.focus());

  async function act<T>(call: () => Promise<AgentOutcome<T>>) {
    if (pending) return undefined;
    const id = session;
    pending = true;
    error = null;
    const result = await call();
    pending = false;
    if (session !== id) return undefined;
    if (result.kind === "refused") error = result.reason;
    return result;
  }

  async function action(name: "interrupt" | "stop" | "restart") {
    await act(() => agentIntent((client) => client[name](session), session));
  }

  async function send(text: string, attachments: AttachmentV1[], handoffRef: HandoffRef | null) {
    sentAfter = lastAsk;
    const result = await act(() =>
      agentIntent(
        (client) => client.send({ session, text, attachments, handoff: handoffRef }),
        session,
      ),
    );
    if (result?.kind !== "settled") return false;
    sent = result.value.disposition;
    return true;
  }

  async function configure(key: "model" | "mode" | "effort", value: string, confirmed = false) {
    if (!row) return;
    const supported =
      key === "model"
        ? row.capabilities.models.some((model) => model.id === value)
        : key === "mode"
          ? row.capabilities.modes.some((mode) => mode.id === value)
          : row.capabilities.efforts.includes(value);
    if (!supported) return;
    if (key === "mode" && fullAccess(value) && !confirmed) {
      confirmMode = value;
      return;
    }
    confirmMode = null;
    const result = await act(() =>
      agentIntent(
        (client) =>
          client.configure({
            session,
            model: null,
            effort: null,
            mode: null,
            [key]: value,
            confirm_full_access: confirmed,
          }),
        session,
      ),
    );
    if (result?.kind === "settled" && key === "effort") chosenEffort = value;
    else if (
      key === "mode" &&
      !confirmed &&
      result?.kind === "refused" &&
      result.reason === "full_access_confirmation_required"
    )
      confirmMode = value;
  }

  async function rename(event: SubmitEvent) {
    event.preventDefault();
    const value = title.trim();
    if (!value) return;
    const result = await act(() => agentIntent((client) => client.rename(session, value), session));
    if (result?.kind === "settled") editTitle = false;
  }

  function edit() {
    title = row?.title ?? "";
    menu = false;
    editTitle = true;
  }

  async function chooseFolder() {
    const result = await act(() => agentIntent((client) => client.pickFolder(), session));
    if (result?.kind !== "settled" || !result.value) return;
    if (!result.value.trusted) repick = result.value;
    else await recoverFolder(result.value);
  }

  async function recoverFolder(folder: AgentFolderV1) {
    const result = await act(() =>
      agentIntent(async (client) => {
        if (!folder.trusted) await client.trustFolder(folder.grant);
        await client.restartInFolder(session, folder.grant);
      }, session),
    );
    if (result?.kind === "settled") repick = null;
  }

  async function copySession() {
    const result = await act(() => agentIntent((client) => client.copy(session), session));
    if (result?.kind === "settled") replacement = result.value.session;
  }

  async function hand(target: string, from: Parameters<typeof handResult>[1]) {
    handoffError = !(await handResult(target, from));
    handing = false;
  }

  function keydown(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (repick) repick = null;
      else if (confirmMode) confirmMode = null;
      else if (editTitle) editTitle = false;
      else if (menu || handing) {
        menu = false;
        handing = false;
      } else onclose();
    } else if ((event.metaKey || event.ctrlKey) && event.key === "." && working) {
      event.preventDefault();
      void action("interrupt");
    }
  }
</script>

<div
  class="working"
  class:dropping
  aria-label={m.agent_working_title()}
  role="region"
  style:padding-block-start={`${Math.max(0, insetTop)}px`}
  {@attach (element) => on(element, "keydown", keydown)}
  ondragover={(event) => {
    if (!acceptsResult(event.dataTransfer)) return;
    event.preventDefault();
    dropping = true;
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  }}
  ondragleave={(event) => {
    if (
      !(event.relatedTarget instanceof Node) ||
      !event.currentTarget.contains(event.relatedTarget)
    )
      dropping = false;
  }}
  ondrop={(event) => {
    if (!acceptsResult(event.dataTransfer) || !event.dataTransfer) return;
    event.preventDefault();
    dropping = false;
    const from = resultDrop(event.dataTransfer);
    if (from) void hand(session, from);
    else handoffError = true;
  }}
>
  <header>
    <div class="identity">
      {#if row}<ProviderMark provider={providerMark(row.provider)} size={20} />{/if}
      {#if editTitle}
        <form class="rename" onsubmit={(event) => void rename(event)}>
          <input
            aria-label={m.agent_title()}
            bind:this={titleEditor}
            bind:value={title}
            maxlength="160"
          />
          <Button type="submit" disabled={!title.trim() || pending}>{m.agent_save()}</Button>
        </form>
      {:else}
        <h1>{row?.title || m.agent_working_title()}</h1>
      {/if}
      {#if sessionState}<span class="state" data-state={sessionState.kind}
          >{stateLabel(sessionState)}</span
        >{/if}
    </div>
    {#if row}
      <div class="metadata">
        {#if taskTitle}
          <span class="chip" title={taskTitle === row.folder_name ? row.folder_display : taskTitle}
            >{taskTitle}</span
          >
        {/if}
        {#if !taskTitle || taskTitle !== row.folder_name}
          <span class="chip" title={row.folder_display}
            >{row.folder_name || row.folder_display}</span
          >
        {/if}
        {#if row.model_label && !row.capabilities.models.length}
          <span class="chip" title={row.model_label}>{row.model_label}</span>
        {/if}
        <SessionOptions
          capabilities={row.capabilities}
          model={row.model_label || null}
          mode={row.mode}
          effort={chosenEffort}
          disabled={pending}
          onchange={(key, value) => void configure(key, value)}
        />
        <label class="access" title={m.agent_browser_access_detail()}>
          <input
            type="checkbox"
            role="switch"
            checked={row.browser_access}
            disabled={pending}
            onchange={(event) => {
              const on = event.currentTarget.checked;
              event.currentTarget.checked = row?.browser_access ?? false;
              void act(() => agentIntent((client) => client.browserAccess(session, on), session));
            }}
          />{m.agent_browser_access()}
        </label>
        <div class="more">
          <IconButton
            icon={MoreHorizontalIcon}
            expanded={menu}
            label={m.agent_more()}
            onclick={() => {
              menu = !menu;
              handing = false;
            }}
          />
          {#if menu}
            <div class="menu">
              <Button variant="ghost" onclick={edit}>{m.agent_rename()}</Button>
              {#if sessionState?.kind === "stopped" || sessionState?.kind === "failed"}
                <Button
                  variant="ghost"
                  disabled={pending || !row.capabilities.resume_after_restart}
                  onclick={() => void action("restart")}>{m.agent_restart()}</Button
                >
              {:else}
                <Button
                  variant="ghost"
                  disabled={pending || sessionState?.kind === "stopping"}
                  onclick={() => void action("stop")}>{m.agent_stop_session()}</Button
                >
              {/if}
              {#if row.capabilities.fork}
                <Button variant="ghost" disabled={pending} onclick={() => void copySession()}
                  >{m.agent_copy_session()}</Button
                >
              {/if}
              {#if targets.length}
                <Button variant="ghost" onclick={() => (handing = !handing)} aria-expanded={handing}
                  >{m.agent_hand_to()}</Button
                >
              {/if}
              {#if handing}{#each targets as target (target.session)}
                  <Button variant="ghost" onclick={() => void hand(target.session, { session })}
                    >{target.title}</Button
                  >
                {/each}{/if}
              {#if row.program_version}<span class="version"
                  >{m.agent_version()} · {row.program_version}</span
                >{/if}
            </div>
          {/if}
        </div>
      </div>
    {/if}
  </header>

  {#if row && focus}
    {@const connection = focus}
    {#key connection}
      <LazyView
        loader={loadTranscript}
        loadingLabel={m.agent_loading()}
        failureLabel={m.surface_render_failed()}
        retryLabel={m.surface_retry()}
      >
        {#snippet children(Transcript)}
          <Transcript focus={connection} {session} provider={row.provider.label} />
        {/snippet}
      </LazyView>
    {/key}
    <div class="base">
      {#if sessionState?.kind === "failed"}
        {@const recovery = row.failure?.action}
        <div class="failure" role="status">
          <strong>{failureLabel(sessionState.value)}</strong>
          {#if row.failure?.message}
            <details>
              <summary>{m.agent_details()}</summary>
              <p>{row.failure.message}</p>
            </details>
          {/if}
          {#if recovery === "sign_in" || recovery === "update"}
            <Button
              variant="secondary"
              disabled={pending}
              onclick={() =>
                void act(() => agentIntent((client) => client.recover(session, recovery), session))}
            >
              {recovery === "sign_in" ? m.agent_sign_in() : m.agent_update()}
            </Button>
          {:else if recovery === "pick_folder"}
            <Button variant="secondary" onclick={() => void chooseFolder()}
              >{m.agent_pick_folder()}</Button
            >
          {:else if recovery === "restart" || row.capabilities.resume_after_restart}
            <Button variant="secondary" disabled={pending} onclick={() => void action("restart")}
              >{m.agent_restart()}</Button
            >
          {/if}
        </div>
      {/if}
      {#if repick}
        {@const folder = repick}
        <FolderTrust {folder} {pending} ontrust={() => void recoverFolder(folder)} />
      {/if}
      {#if confirmMode}
        {@const mode = confirmMode}
        <FullAccess
          onconfirm={() => void configure("mode", mode, true)}
          oncancel={() => (confirmMode = null)}
        />
      {/if}
      {#if requests.length}
        <div class="requests">
          <LazyView
            loader={loadRequestCard}
            loadingLabel={m.agent_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
          >
            {#snippet children(RequestCard)}
              {#each requests as request (request.id)}
                <RequestCard {session} {request} density="inline" />
              {/each}
            {/snippet}
          </LazyView>
        </div>
      {/if}
      {#if error || focus.transcript.error || handoffError}
        <div class="feedback" role="alert">
          {#if error}{refusalLabel(error)}
          {:else if handoffError}{m.agent_handoff_failed()}
          {:else if focus.transcript.error}
            {refusalLabel(focus.transcript.error)}
            {#if !focus.transcript.ids.length}
              <Button variant="ghost" onclick={() => (retry += 1)}>{m.agent_load_again()}</Button>
            {/if}
          {/if}
        </div>
      {:else if sent}
        <p class="notice" role="status">
          {{
            queued: m.agent_send_disposition_queued,
            steered: m.agent_send_disposition_steered,
            started: m.agent_send_disposition_started,
          }[sent]()}
        </p>
      {/if}
      <Composer
        provider={row.provider.label}
        folder={row.folder_display}
        {handoff}
        onremovehandoff={(draft) => agentSessions.clearHandoff(session, draft)}
        onsend={send}
        oninterrupt={working ? () => void action("interrupt") : undefined}
        canSend={sendable && !pending}
        images={row.capabilities.images}
        bind:focusEditor={editor}
        sendLabel={working
          ? row.capabilities.steer
            ? m.agent_steer()
            : m.agent_queue()
          : m.agent_send()}
      />
    </div>
  {:else}
    <p class="notice missing" role="status">
      {replacement || agentSessions.arriving(session) ? m.agent_loading() : m.agent_not_found()}
    </p>
  {/if}
</div>

<style>
  .working {
    display: flex;
    flex-direction: column;
    min-block-size: 0;
    block-size: 100%;
    color: var(--color-text);
  }

  .dropping {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  header {
    flex: none;
    display: grid;
    gap: 4px;
    padding: 24px 24px 12px;
    border-block-end: 1px solid var(--color-border);
  }

  .identity,
  .metadata,
  .rename,
  .access,
  .failure,
  .feedback {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .metadata,
  .failure,
  .feedback {
    flex-wrap: wrap;
  }

  .identity {
    min-block-size: 28px;
    padding-inline-end: 40px;
  }

  .rename {
    flex: 1;
    min-inline-size: 0;
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-card-title);
    font-weight: 650;
  }

  .chip,
  .state {
    max-inline-size: 200px;
    overflow: hidden;
    padding: 4px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state[data-state="needs_you"] {
    color: var(--color-accent);
    background: var(--color-accent-soft);
  }

  .state[data-state="failed"],
  .failure,
  .feedback {
    color: var(--color-danger);
  }

  .more {
    position: relative;
    margin-inline-start: auto;
  }

  .access,
  .notice,
  .version {
    font-size: var(--text-label);
  }

  .menu {
    position: absolute;
    z-index: 2;
    inset-block-start: calc(100% + 4px);
    inset-inline-end: 0;
    display: grid;
    min-inline-size: max-content;
    padding: 4px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-control);
    background: var(--color-surface);
  }

  .version {
    padding: 4px 8px;
    color: var(--color-muted);
  }

  .base {
    display: grid;
    flex: none;
    gap: 8px;
    inline-size: min(100%, 760px);
    margin-inline: auto;
    padding: 4px 16px 16px;
  }

  .requests {
    display: grid;
    gap: 8px;
    max-block-size: min(32vh, 300px);
    overflow: auto;
  }

  .notice {
    margin: 0;
    color: var(--color-muted);
  }

  .missing {
    padding: 16px 24px;
  }

  .failure {
    overflow-wrap: anywhere;
  }

  .failure p {
    margin: 0;
  }

  .rename input {
    flex: 1;
    min-inline-size: 0;
    padding: 4px 8px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }
</style>
