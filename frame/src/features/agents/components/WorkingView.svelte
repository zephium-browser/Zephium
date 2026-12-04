<script lang="ts">
  import { untrack } from "svelte";
  import { on } from "svelte/events";
  import { SvelteMap } from "svelte/reactivity";
  import {
    ArrowTurnBackwardIcon,
    Copy01Icon,
    Edit02Icon,
    GlobeIcon,
    MoreHorizontalIcon,
    StopIcon,
    UserSharingIcon,
  } from "@hugeicons/core-free-icons";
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
  import Icon from "$shared/ui/Icon";
  import LazyView from "$shared/ui/LazyView";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Shimmer } from "$shared/ui/presence";
  import { acceptsResult, resultDrop } from "../lib/handoff";
  import { fromNeed } from "../lib/request";
  import {
    agentKind,
    failureLabel,
    fullAccess,
    providerMark,
    refusalLabel,
    reviewerFor,
    stateLabel,
  } from "../lib/words";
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
  const { profile, taskTitle, insetTop, onclose, onreview } = $derived(props);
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
  const reviewer = $derived(row ? reviewerFor(row.provider) : null);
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
  let confirmMode = $state<string | null>(null);
  let chosenEffort = $state<string | null>(null);
  let repick = $state.raw<AgentFolderV1 | null>(null);
  let retry = $state(0);
  const targets = $derived(
    agentSessions
      .bySpace(tabs.activeSpaceId() ?? "")
      .filter((target) => target.session !== session),
  );
  const ended = $derived(sessionState?.kind === "stopped" || sessionState?.kind === "failed");
  const menu = $derived.by((): MenuEntry[] => {
    if (!row) return [];
    const entries: MenuEntry[] = [
      { kind: "item", id: "rename", label: m.agent_rename(), icon: Edit02Icon },
      ended
        ? {
            kind: "item",
            id: "restart",
            label: m.agent_restart(),
            icon: ArrowTurnBackwardIcon,
            disabled: pending || !row.capabilities.resume_after_restart,
          }
        : {
            kind: "item",
            id: "stop",
            label: m.agent_stop_session(),
            icon: StopIcon,
            disabled: pending || sessionState?.kind === "stopping",
          },
    ];
    if (row.capabilities.fork)
      entries.push({
        kind: "item",
        id: "copy",
        label: m.agent_copy_session(),
        icon: Copy01Icon,
        disabled: pending,
      });
    if (targets.length)
      entries.push({
        kind: "submenu",
        label: m.agent_hand_to(),
        icon: UserSharingIcon,
        entries: targets.map((target) => ({
          kind: "item",
          id: `hand:${target.session}`,
          label: target.title,
        })),
      });
    entries.push(
      { kind: "separator" },
      {
        kind: "item",
        id: "browser",
        label: m.agent_browser_access(),
        icon: GlobeIcon,
        checked: row.browser_access,
        disabled: pending,
      },
    );
    if (row.program_version)
      entries.push(
        { kind: "separator" },
        { kind: "heading", label: `${row.provider.label} ${row.program_version}` },
      );
    return entries;
  });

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
  }

  function choose(id: string) {
    if (id === "rename") edit();
    else if (id === "stop" || id === "restart") void action(id);
    else if (id === "copy") void copySession();
    else if (id === "browser") {
      const on = !row?.browser_access;
      void act(() => agentIntent((client) => client.browserAccess(session, on), session));
    } else if (id.startsWith("hand:")) void hand(id.slice(5), { session });
  }

  function keydown(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (repick) repick = null;
      else if (confirmMode) confirmMode = null;
      else if (editTitle) editTitle = false;
      else onclose();
    } else if ((event.metaKey || event.ctrlKey) && event.key === "." && working) {
      event.preventDefault();
      void action("interrupt");
    }
  }
</script>

{#snippet moreTrigger()}<Icon icon={MoreHorizontalIcon} size={16} />{/snippet}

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
      {#if row}<span class="mark"
          ><ProviderMark provider={providerMark(row.provider)} size={20} /></span
        >{/if}
      <div class="titles">
        {#if editTitle}
          <form class="rename" onsubmit={(event) => void rename(event)}>
            <input
              aria-label={m.agent_title()}
              bind:this={titleEditor}
              bind:value={title}
              maxlength="160"
            />
            <Button type="submit" size="compact" disabled={!title.trim() || pending}
              >{m.agent_save()}</Button
            >
          </form>
        {:else}
          <h1 ondblclick={edit}>{row?.title || m.agent_working_title()}</h1>
        {/if}
        {#if row}
          <p class="meta">
            <span>{row.provider.label}</span>
            {#if taskTitle && taskTitle !== row.folder_name}<span>{taskTitle}</span>{/if}
            <span title={row.folder_display}>{row.folder_name || row.folder_display}</span>
            {#if sessionState}<span class="state" data-state={sessionState.kind}
                >{#if working}<Shimmer text={stateLabel(sessionState)} />{:else}{stateLabel(
                    sessionState,
                  )}{/if}</span
              >{/if}
          </p>
        {/if}
      </div>
    </div>
    {#if row}
      <div class="tools">
        {#if onreview && reviewer && agentKind(row.provider) !== reviewer.agent}
          <Button
            variant="secondary"
            size="compact"
            disabled={working || pending}
            onclick={() => onreview(reviewer.agent)}
            ><ProviderMark provider={reviewer.mark} size={14} />{m.agent_review_with({
              agent: reviewer.label,
            })}</Button
          >
        {/if}
        <Menu
          label={m.agent_more()}
          trigger={moreTrigger}
          triggerClass="session-more"
          align="end"
          entries={menu}
          onselect={choose}
        />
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
          <Transcript focus={connection} {session} provider={row.provider.label} {working} />
        {/snippet}
      </LazyView>
    {/key}
    <div class="base">
      {#if sessionState?.kind === "failed"}
        {@const recovery = row.failure?.action}
        <div class="failure" role="status">
          <p>{failureLabel(sessionState.value)}</p>
          {#if recovery === "sign_in" || recovery === "update"}
            <Button
              variant="secondary"
              size="compact"
              disabled={pending}
              onclick={() =>
                void act(() => agentIntent((client) => client.recover(session, recovery), session))}
            >
              {recovery === "sign_in" ? m.agent_sign_in() : m.agent_update()}
            </Button>
          {:else if recovery === "pick_folder"}
            <Button variant="secondary" size="compact" onclick={() => void chooseFolder()}
              >{m.agent_pick_folder()}</Button
            >
          {:else if recovery === "restart" || row.capabilities.resume_after_restart}
            <Button
              variant="secondary"
              size="compact"
              disabled={pending}
              onclick={() => void action("restart")}>{m.agent_restart()}</Button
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
              <Button variant="ghost" size="compact" onclick={() => (retry += 1)}
                >{m.agent_load_again()}</Button
              >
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
      {#snippet options()}<SessionOptions
          capabilities={row.capabilities}
          model={row.model_label || null}
          mode={row.mode}
          effort={chosenEffort}
          disabled={pending}
          onchange={(key, value) => void configure(key, value)}
        />{/snippet}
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
        settings={options}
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
    display: flex;
    flex: none;
    align-items: center;
    gap: 16px;
    min-block-size: 76px;
    padding: 19px 100px 19px 24px;
    border-block-end: 1px solid var(--color-border);
  }

  .identity {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
    min-inline-size: 0;
  }

  .mark {
    display: grid;
    flex: none;
    inline-size: 36px;
    block-size: 36px;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    place-items: center;
  }

  .titles {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--text-reading);
    font-weight: 650;
    line-height: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    display: flex;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    white-space: nowrap;
  }

  .meta > span {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta > span + span::before {
    content: "·";
    padding-inline: 6px;
    color: var(--color-faint);
  }

  .state[data-state="needs_you"] {
    color: var(--color-accent);
    font-weight: 600;
  }

  .state[data-state="failed"] {
    color: var(--color-danger);
  }

  .tools {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }

  .tools :global(.session-more) {
    display: grid;
    inline-size: 30px;
    block-size: 30px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    place-items: center;
  }

  .tools :global(.session-more:hover),
  .tools :global(.session-more[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .tools :global(.session-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  .rename {
    display: flex;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
  }

  .rename input {
    flex: 1;
    min-inline-size: 0;
    padding: 3px 8px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-reading);
    font-weight: 650;
    outline: 2px solid var(--color-ring);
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

  .requests {
    display: grid;
    gap: 8px;
    max-block-size: min(40vh, 360px);
    overflow: auto;
  }

  .failure,
  .feedback {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    font-size: var(--text-label);
  }

  .failure {
    padding: 10px 12px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    color: var(--color-label-secondary);
  }

  .failure p {
    flex: 1;
    margin: 0;
  }

  .feedback {
    color: var(--color-danger);
  }

  .notice {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .missing {
    padding: 16px 24px;
  }
</style>
