<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { agentIntent, agentSessions, type AgentTransport } from "$domain/agent-sessions";
  import type { SessionStartProps } from "$domain/sessions";
  import { holdChromeModal, surface } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import type {
    AgentContinueHowV1,
    AgentFolderV1,
    AgentFoundV1,
    AgentHandoffChipV1,
    AgentItemV1,
    AgentProviderLabelV1,
    AgentProviderV1,
    AgentRefusalV1,
    AttachmentV1,
    Capabilities,
    HandoffRef,
    ProviderSel,
  } from "$shared/ipc/bindings";
  import { Cancel01Icon, Folder01Icon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import IconButton from "$shared/ui/IconButton";
  import ProviderMark from "$shared/ui/ProviderMark";
  import LazyView from "$shared/ui/LazyView";
  import { folderLabel } from "../lib/folder-label";
  import { fileName } from "../lib/turns";
  import { areaTask } from "../lib/source";
  import { agentKind, fullAccess, providerMark, refusalLabel, whenSaid } from "../lib/words";
  import Composer from "./Composer.svelte";
  import FolderTrust from "./FolderTrust.svelte";
  import FullAccess from "./FullAccess.svelte";
  import SessionOptions from "./SessionOptions.svelte";
  const loadPreviewItem = () => import("./TranscriptItem.svelte");

  let {
    profile,
    space,
    area,
    agent,
    text,
    mode: asked,
    review,
    desk = null,
    spot,
    onclose,
    onstarted,
  }: SessionStartProps = $props();
  let mode = $state(untrack(() => asked));
  const source = $derived(review ? agentSessions.session(review) : undefined);
  let reviewChip = $state.raw<AgentHandoffChipV1 | null>(null);
  const reviewText = $derived(
    source ? m.agent_review_prompt({ agent: source.provider.label, title: source.title }) : "",
  );
  const uid = $props.id();
  const noteKey = "zephium:agent-profile-note";
  let dialog: HTMLDialogElement;
  let providers = $state.raw<AgentProviderV1[]>([]);
  let provider = $state.raw<AgentProviderV1 | null>(null);
  let showComposer = $state(false);
  let taskEditor = $state<HTMLTextAreaElement>();
  $effect(() => {
    const editor = taskEditor;
    if (editor) untrack(() => editor.focus({ preventScroll: true }));
  });
  let capabilities = $state.raw<Capabilities | null>(null);
  let modeChoice = $state("");
  let model = $state<string | null>(null);
  let effort = $state<string | null>(null);
  let confirmMode = $state<string | null>(null);
  let confirmedMode = $state<string | null>(null);
  let providerLoading = $state(false);
  let pending = $state(false);
  let error = $state<AgentRefusalV1 | null>(null);
  let providerError = $state<AgentRefusalV1 | null>(null);
  let settingsError = $state(false);
  let folder = $state.raw<AgentFolderV1 | null>(null);
  let defaultReady = $state(false);
  let defaultError = $state<AgentRefusalV1 | null>(null);
  let override = $state.raw<AgentFolderV1 | null>(null);
  let discovered = $state.raw<AgentFoundV1[]>([]);
  let cursor = $state<string | null>(null);
  let selected = $state.raw<AgentFoundV1 | null>(null);
  let preview = $state.raw<AgentItemV1[]>([]);
  let previewError = $state<AgentRefusalV1 | null>(null);
  let discoveryError = $state<AgentRefusalV1 | null>(null);
  let discovering = $state(false);
  let previewing = $state(false);
  let showProfileNote = $state(false);
  let admitting = $state(false);
  let admitted = false;
  let live = true;
  let choicesRevision = 0;
  let discoveryRevision = 0;
  let previewRevision = 0;

  const validProvider = $derived(provider && !!provider.path && !provider.below_floor);
  const launchable = $derived(!!validProvider && provider?.signed_in.kind !== "no");
  const startable = $derived(
    launchable &&
      (review ? !!source : folder ? folder.trusted : defaultReady) &&
      !!modeChoice &&
      !pending &&
      (!fullAccess(modeChoice) || confirmedMode === modeChoice),
  );
  const continueAllowed = $derived(
    !!selected && !selected.running_elsewhere && (selected.folder_exists || !!override?.trusted),
  );
  const copyAllowed = $derived(
    !!selected && !!capabilities?.fork && (selected.folder_exists || !!override?.trusted),
  );
  const folderTrust = $derived(mode === "new" ? folder : override);
  const recentSeconds = $derived(selected ? secondsSince(selected.updated_at) : null);

  function key(label: AgentProviderLabelV1) {
    return JSON.stringify([label.kind, label.acp_agent]);
  }

  function status(row: AgentProviderV1) {
    if (row.below_floor) return m.agent_below_floor();
    if (row.signed_in.kind === "no") return m.agent_signed_out();
    if (row.signed_in.kind === "yes") return m.agent_signed_in();
    return m.agent_sign_in_unknown();
  }

  function secondsSince(at: string) {
    const time = Date.parse(at);
    return Number.isFinite(time) && time <= Date.now()
      ? Math.floor((Date.now() - time) / 1000)
      : null;
  }

  onMount(() => {
    const element = dialog;
    const opener = document.activeElement;
    element.showModal();
    const release = holdChromeModal();
    void loadProviders(false);
    if (review) void loadReview(review);
    else if (mode === "new") void loadDefaultFolder();
    return () => {
      live = false;
      release();
      const restore =
        !admitted &&
        (element.contains(document.activeElement) || document.activeElement === document.body);
      if (element.open) element.close();
      if (restore && opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  });

  function intent<T>(call: (client: AgentTransport) => Promise<T>) {
    return agentIntent(call, { profile, space });
  }

  async function loadReview(from: string) {
    const result = await intent((client) => client.resolveHandoff(from, { session: from }));
    if (live && result.kind === "settled") reviewChip = result.value;
  }

  async function loadDefaultFolder() {
    const task = area ? areaTask(profile, space, area) : null;
    if (area && !task) {
      defaultError = "not_found";
      return;
    }
    const result = await intent((client) => client.defaultFolder(space, task));
    if (!live || folder) return;
    if (result.kind === "refused") defaultError = result.reason;
    else {
      folder = result.value;
      defaultReady = true;
    }
  }

  async function loadProviders(refresh: boolean) {
    if (providerLoading) return;
    providerLoading = true;
    providerError = null;
    const result = await intent((client) => client.providers(refresh));
    if (!live) return;
    providerLoading = false;
    if (result.kind === "refused") {
      providerError = result.reason;
      return;
    }
    providers = result.value.filter((row) => row.path);
    const previous = provider && key(provider.provider);
    const preferred =
      providers.find((row) => previous === key(row.provider)) ??
      providers.find((row) => agentKind(row.provider) === agent);
    await chooseProvider(
      preferred ?? providers.find((row) => !row.below_floor) ?? providers[0] ?? null,
    );
  }

  async function chooseProvider(row: AgentProviderV1 | null) {
    const revision = ++choicesRevision;
    provider = row;
    if (row) showComposer = true;
    capabilities = null;
    modeChoice = "";
    model = null;
    effort = null;
    confirmMode = null;
    confirmedMode = null;
    error = null;
    if (row?.provider.kind === "codex" || row?.provider.kind === "claude") {
      try {
        if (localStorage.getItem(noteKey) !== "yes") {
          showProfileNote = true;
          localStorage.setItem(noteKey, "yes");
        }
      } catch {
        showProfileNote = true;
      }
    }
    if (mode === "continue") void find();
    if (!row?.path || row.below_floor || row.signed_in.kind === "no") return;
    const result = await intent((client) => client.launchOptions(row.provider));
    if (!live || revision !== choicesRevision) return;
    if (result.kind === "refused") {
      if (mode === "new") error = result.reason;
      return;
    }
    capabilities = result.value;
    modeChoice = result.value.modes.find((choice) => !fullAccess(choice.id))?.id ?? "";
  }

  async function pick(target: "folder" | "filter" | "override") {
    if (pending) return;
    pending = true;
    error = null;
    const result = await intent((client) => client.pickFolder());
    if (!live) return;
    pending = false;
    if (result.kind === "refused") error = result.reason;
    else if (result.value) {
      if (target === "override") override = result.value;
      else {
        folder = result.value;
        defaultError = null;
      }
      if (target === "filter") void find();
    }
  }

  async function trust() {
    const chosen = folderTrust;
    if (!chosen || pending) return;
    pending = true;
    error = null;
    const result = await intent((client) => client.trustFolder(chosen.grant));
    if (!live) return;
    pending = false;
    if (result.kind === "refused") error = result.reason;
    else if (folderTrust === chosen) {
      if (mode === "new") folder = { ...chosen, trusted: true };
      else override = { ...chosen, trusted: true };
    }
  }

  async function find(append = false) {
    const revision = ++discoveryRevision;
    const label = provider?.provider;
    const before = append ? cursor : null;
    discoveryError = null;
    if (!append) {
      discovered = [];
      cursor = null;
      clearPreview();
    }
    if (!label || !validProvider || provider?.signed_in.kind === "no") {
      discovering = false;
      return;
    }
    discovering = true;
    const result = await intent((client) =>
      client.discover({
        provider: label.kind,
        acp_agent: label.acp_agent,
        folder: folder?.display ?? null,
        cursor: before,
      }),
    );
    if (!live || revision !== discoveryRevision) return;
    discovering = false;
    if (result.kind === "refused") discoveryError = result.reason;
    else {
      const already = new Set(discovered.map((row) => row.native));
      discovered = [...discovered, ...result.value.rows.filter((row) => !already.has(row.native))];
      cursor = result.value.cursor === before ? null : result.value.cursor;
    }
  }

  function clearPreview() {
    previewRevision += 1;
    selected = null;
    override = null;
    preview = [];
    previewing = false;
    previewError = null;
  }

  async function select(row: AgentFoundV1) {
    clearPreview();
    const revision = previewRevision;
    selected = row;
    previewing = true;
    const result = await intent((client) => client.preview(row));
    if (!live || revision !== previewRevision) return;
    previewing = false;
    if (result.kind === "refused") previewError = result.reason;
    else preview = result.value.slice(0, 200);
  }

  function change(key: "mode" | "model" | "effort", value: string) {
    if (pending) return;
    if (key === "model") model = value;
    else if (key === "effort") effort = value;
    else {
      confirmedMode = null;
      if (fullAccess(value)) confirmMode = value;
      else {
        confirmMode = null;
        modeChoice = value;
      }
    }
  }

  async function start(text: string, attachments: AttachmentV1[], handoff: HandoffRef | null) {
    if (!provider || !startable) return false;
    const task = area ? areaTask(profile, space, area) : null;
    if (area && !task) {
      error = "not_found";
      return false;
    }
    pending = true;
    error = null;
    admitting = true;
    const label = provider.provider;
    const choice = folder;
    const at = desk ? (spot?.() ?? null) : null;
    const result = await intent((client) =>
      client.start({
        ...(desk ? { desk, at } : {}),
        space,
        task,
        folder: review
          ? { kind: "session", session: review }
          : choice
            ? { kind: "grant", grant: choice.grant }
            : { kind: "new_folder" },
        provider: label.kind,
        acp_agent: label.acp_agent,
        model,
        effort,
        mode: modeChoice,
        confirm_full_access: confirmedMode === modeChoice,
        text,
        attachments,
        handoff,
      }),
    );
    if (!live) return false;
    admitting = false;
    pending = false;
    if (result.kind === "refused") {
      error = result.reason;
      if (result.reason === "needs_trust" && folder) folder = { ...folder, trusted: false };
      if (result.reason === "full_access_confirmation_required" && confirmedMode !== modeChoice)
        confirmMode = modeChoice;
      return false;
    }
    admitted = true;
    agentSessions.expect(result.value.session);
    if (review && desk) agentSessions.joinReview(desk, review, result.value.session);
    onstarted(result.value.session, at);
    return true;
  }

  async function continueSession(how: AgentContinueHowV1) {
    const row = selected;
    if (!row || pending || (how === "copy" ? !copyAllowed : !continueAllowed)) return;
    const label = row.provider;
    const selection: ProviderSel | null =
      label.kind === "acp"
        ? label.acp_agent
          ? { kind: "acp", preset_or_custom: label.acp_agent }
          : null
        : { kind: label.kind };
    if (!selection) return;
    const task = area ? areaTask(profile, space, area) : null;
    if (area && !task) {
      error = "not_found";
      return;
    }
    pending = true;
    error = null;
    const result = await intent((client) =>
      client.continue({
        provider: selection,
        native: row.native,
        how,
        space,
        task,
        folder_override: override?.grant ?? null,
      }),
    );
    if (!live) return;
    pending = false;
    if (result.kind === "refused") {
      error = result.reason;
      if (result.reason === "needs_trust" && override) override = { ...override, trusted: false };
    } else {
      const session = result.value.session;
      if (desk) await intent((client) => client.place(session, desk));
      if (!live) return;
      admitted = true;
      agentSessions.expect(session);
      onstarted(session, null);
    }
  }

  function close() {
    if (!pending) onclose();
  }

  async function openSettings() {
    await surface.open("settings");
    if (!live) return;
    settingsError = surface.navigationFailed();
    if (!settingsError) onclose();
  }
</script>

{#snippet launchPickers()}
  {#if capabilities}
    <SessionOptions
      {capabilities}
      {model}
      mode={modeChoice}
      {effort}
      disabled={pending}
      onchange={change}
    />
  {/if}
{/snippet}

<dialog
  bind:this={dialog}
  aria-labelledby={uid}
  class="sheet-dialog"
  class:continue={mode === "continue"}
  onkeydown={(event) => event.stopPropagation()}
  oncancel={(event) => {
    event.preventDefault();
    close();
  }}
>
  <header>
    <h1 id={uid}>
      {review && provider
        ? m.agent_review_with({ agent: provider.provider.label })
        : mode === "new"
          ? m.agent_new()
          : m.agent_continue_title()}
    </h1>
    <IconButton icon={Cancel01Icon} label={m.agent_close()} disabled={pending} onclick={close} />
  </header>

  <div class="sheet">
    <section class="providers" aria-labelledby={`${uid}-agents`}>
      <div class="label">
        <h2 id={`${uid}-agents`}>{m.agent_providers()}</h2>
        <Button
          variant="ghost"
          size="compact"
          disabled={pending}
          onclick={() => void openSettings()}>{m.agent_settings()}</Button
        >
        <Button
          variant="ghost"
          size="compact"
          disabled={providerLoading || pending}
          onclick={() => void loadProviders(true)}>{m.agent_refresh()}</Button
        >
      </div>
      {#if providerError}<p class="error" role="alert">{refusalLabel(providerError)}</p>{/if}
      {#if !providerLoading && !providerError && !providers.length}
        <p class="quiet">{m.agent_no_installed_providers()}</p>
      {/if}
      <div class="provider-list" role="group" aria-label={m.agent_providers()}>
        {#each providers as row (key(row.provider))}
          {#snippet mark()}<ProviderMark
              provider={providerMark(row.provider)}
              size={20}
            />{/snippet}
          <ListRow
            label={row.provider.label}
            description={`${status(row)}${row.version ? ` · ${row.version}` : ""}`}
            leading={mark}
            selected={row === provider}
            disabled={pending}
            onclick={() => void chooseProvider(row)}
          />
        {/each}
        {#if providerLoading && !providers.length}<p class="quiet" role="status">
            {m.agent_loading()}
          </p>{/if}
      </div>
      {#if showProfileNote}<p class="quiet">{m.agent_profile_note()}</p>{/if}
    </section>
    {#if mode === "new"}
      {#if showComposer}
        <section class="start">
          <div class="folder-pick">
            <span class="folder-icon" aria-hidden="true"
              ><Icon icon={Folder01Icon} size={16} /></span
            >
            {#if review}
              <p class="folder-path" title={source?.folder_display}>
                <span class="path"
                  >{source
                    ? m.agent_review_folder({
                        agent: source.provider.label,
                        folder: source.folder_name || source.folder_display,
                      })
                    : m.agent_loading()}</span
                >
              </p>
            {:else if folder}
              {@const path = folderLabel(folder.display)}
              <p class="folder-path" dir="ltr" title={folder.display}>
                <span class="path">{path.head}</span><span class="path-tail" dir="rtl"
                  ><bdi dir="ltr">{path.tail}</bdi></span
                >
              </p>
            {:else if defaultReady}
              <p class="folder-path"><span class="path">{m.agent_new_folder()}</span></p>
            {:else if defaultError}
              <p class="error" role="alert">{refusalLabel(defaultError)}</p>
            {:else}
              <p class="quiet" role="status">{m.agent_loading()}</p>
            {/if}
            {#if !review}
              <Button size="compact" disabled={pending} onclick={() => void pick("folder")}>
                {m.agent_pick_folder()}
              </Button>
            {/if}
          </div>
          {#if folder?.protected && !review}<p class="quiet">{m.agent_protected_folder()}</p>{/if}
          {#if folderTrust && !folderTrust.trusted && !review}
            <FolderTrust folder={folderTrust} {pending} ontrust={() => void trust()} />
          {/if}
          {#if capabilities && !modeChoice}<p class="quiet">{m.agent_no_provider_options()}</p>{/if}
          {#if confirmMode}
            {@const candidate = confirmMode}
            <FullAccess
              oncancel={() => (confirmMode = null)}
              onconfirm={() => {
                confirmedMode = candidate;
                modeChoice = candidate;
                confirmMode = null;
              }}
            />
          {/if}
          <Composer
            provider={provider?.provider.label}
            images={capabilities?.images ?? false}
            onsend={start}
            initial={text || reviewText}
            placeholder={m.agent_task_placeholder()}
            handoff={reviewChip ? { kind: "result", chip: reviewChip } : undefined}
            onremovehandoff={() => (reviewChip = null)}
            sendLabel={admitting ? m.agent_admitting() : m.agent_start()}
            canSend={startable && !confirmMode}
            allowEmpty
            wideSend
            bind:focusEditor={taskEditor}
            settings={launchPickers}
          />
        </section>
      {/if}
    {:else}
      <div class="label">
        <Button size="compact" disabled={pending} onclick={() => void pick("filter")}
          >{m.agent_folder_filter()}</Button
        >
        {#if folder}
          <span class="path" title={folder.display}>{folder.display}</span>
          <Button
            variant="ghost"
            size="compact"
            disabled={pending}
            onclick={() => {
              folder = null;
              void find();
            }}>{m.agent_clear_folder()}</Button
          >
        {/if}
      </div>
      <div class="discovery">
        <div class="found">
          {#each discovered as row (row.native)}
            <ListRow
              label={row.title || m.agent_untitled()}
              description={[
                fileName(row.folder_display),
                row.branch,
                whenSaid(row.updated_at),
                row.running_elsewhere ? m.agent_maybe_running() : "",
                row.folder_exists ? "" : m.agent_missing_folder(),
              ]
                .filter(Boolean)
                .join(" · ")}
              selected={selected === row}
              disabled={pending}
              onclick={() => void select(row)}
            />
          {/each}
          {#if discovering}<p class="quiet" role="status">{m.agent_loading()}</p>
          {:else if discoveryError}<p class="error" role="alert">{refusalLabel(discoveryError)}</p>
          {:else if !discovered.length}<p class="quiet">{m.agent_discovery_empty()}</p>{/if}
          {#if cursor}<Button
              variant="ghost"
              size="compact"
              disabled={discovering || pending}
              onclick={() => void find(true)}>{m.agent_read_more()}</Button
            >{/if}
        </div>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to a scroll region.) -->
        <div class="preview" aria-label={m.agent_preview()} role="region" tabindex="0">
          {#if selected}
            {#if previewing}<p class="quiet" role="status">{m.agent_loading()}</p>
            {:else if previewError}<p class="error" role="alert">{refusalLabel(previewError)}</p>
            {:else if !preview.length}<p class="quiet">{m.agent_no_messages()}</p>{/if}
            {#if preview.length}
              <LazyView
                loader={loadPreviewItem}
                loadingLabel={m.agent_loading()}
                failureLabel={m.surface_render_failed()}
                retryLabel={m.surface_retry()}
              >
                {#snippet children(Item)}
                  <div class="preview-items">
                    {#each preview as item (item.id)}<Item {item} />{/each}
                  </div>
                {/snippet}
              </LazyView>
            {/if}
          {:else}<p class="quiet centred">{m.agent_select_conversation()}</p>{/if}
        </div>
      </div>
      {#if selected}
        <div class="continue-info">
          {#if selected.running_elsewhere}
            <p>
              {recentSeconds === null
                ? m.agent_running_elsewhere_unknown()
                : m.agent_running_elsewhere({ seconds: recentSeconds })}
            </p>
          {:else}
            <p>{m.agent_continue_note()}</p>
            {#if selected.provider.kind === "claude"}<p>{m.agent_claude_permissions()}</p>{/if}
          {/if}
          {#if !selected.folder_exists}
            <p>{m.agent_missing_folder()} {m.agent_folder_differs()}</p>
            <Button size="compact" disabled={pending} onclick={() => void pick("override")}
              >{m.agent_pick_folder()}</Button
            >
            {#if override}<p class="path" title={override.display}>{override.display}</p>{/if}
            {#if override && !override.trusted}<FolderTrust
                folder={override}
                {pending}
                ontrust={() => void trust()}
              />{/if}
          {/if}
          {#if override ? override.protected : selected.protected}<p class="quiet">
              {m.agent_protected_folder()}
            </p>{/if}
          {#if capabilities?.fork}<p>{m.agent_copy_note()}</p>{/if}
          <div class="continue-actions">
            {#if capabilities?.fork}<Button
                disabled={!copyAllowed || pending}
                variant={selected.running_elsewhere ? "primary" : "secondary"}
                onclick={() => void continueSession("copy")}>{m.agent_copy_session()}</Button
              >{/if}
            {#if !selected.running_elsewhere}<Button
                disabled={!continueAllowed || pending}
                variant="primary"
                onclick={() => void continueSession("continue")}>{m.agent_continue()}</Button
              >{/if}
          </div>
        </div>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert">{refusalLabel(error)}</p>{/if}
    {#if settingsError}<p class="error" role="alert">{m.agent_settings_failed()}</p>{/if}
  </div>
  {#if !review}
    <footer>
      <Button
        variant="link"
        disabled={pending}
        onclick={() => {
          mode = mode === "new" ? "continue" : "new";
          error = null;
          if (mode === "continue") void find();
          else if (!folder && !defaultReady) void loadDefaultFolder();
        }}>{mode === "new" ? m.agent_attach_existing() : m.agent_start_new_instead()}</Button
      >
    </footer>
  {/if}
</dialog>

<style>
  dialog {
    box-sizing: border-box;
    inline-size: min(620px, calc(100% - 32px));
    max-block-size: calc(100% - 32px);
    margin: auto;
    padding: 0;
    overflow: auto;
    border: 0;
    border-radius: var(--radius-panel);
    background: var(--color-float);
    color: var(--color-text);
    box-shadow: var(--shadow-overlay);
  }

  dialog::backdrop {
    background: var(--scrim);
  }

  dialog.continue {
    inline-size: min(900px, calc(100% - 32px));
  }

  header,
  .label,
  .continue-actions,
  .folder-pick {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  header {
    justify-content: space-between;
    padding: 18px 16px 6px 24px;
  }

  h1,
  h2,
  p {
    margin: 0;
  }

  h1 {
    font-size: var(--text-object-title);
    font-weight: 650;
  }

  h2 {
    margin-inline-end: auto;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 500;
  }

  .sheet,
  .start,
  .providers {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }

  .providers {
    gap: 8px;
  }

  .sheet {
    padding: 8px 24px 20px;
  }

  .label,
  .continue-actions {
    flex-wrap: wrap;
  }

  .provider-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: 8px;
  }

  .quiet {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .start {
    padding-block-start: 4px;
  }

  .folder-pick {
    min-block-size: 40px;
    padding: 4px 4px 4px 12px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
  }

  .folder-icon {
    display: grid;
    flex: none;
    color: var(--color-muted);
    place-items: center;
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-path {
    display: flex;
    min-inline-size: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  .folder-pick .folder-path {
    flex: 1;
  }

  .path-tail {
    min-inline-size: 0;
    overflow: hidden;
    text-align: start;
  }

  .discovery {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    min-block-size: 220px;
    max-block-size: min(50vh, 460px);
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--color-fill);
  }

  .found,
  .preview {
    overflow: auto;
    overscroll-behavior: contain;
    padding: 6px;
  }

  .preview {
    padding: 12px 16px;
    background: var(--color-surface);
  }

  .preview-items {
    display: grid;
    gap: 10px;
  }

  .centred {
    display: grid;
    block-size: 100%;
    place-items: center;
  }

  .continue-info {
    display: grid;
    gap: 10px;
    justify-items: start;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .continue-actions {
    justify-self: end;
  }

  .error {
    color: var(--color-danger);
    font-size: var(--text-label);
  }

  footer {
    display: flex;
    padding: 0 24px 18px;
  }

  @media (width < 560px) {
    .discovery {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: 1fr 1fr;
    }
  }
</style>
