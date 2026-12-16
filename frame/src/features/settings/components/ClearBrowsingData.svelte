<script lang="ts">
  import { onDestroy } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { Dialog } from "bits-ui";
  import type { BrowsingDataRange } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { clearBrowsingData, type ClearKinds } from "$domain/site-data";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Checkbox from "$shared/ui/Checkbox";
  import Select from "$shared/ui/Select";
  import SettingsRow from "$shared/ui/SettingsRow";
  import { fields } from "../lib/catalog";

  const field = fields["privacy.clear"];
  const ranges: ReadonlyArray<{ value: BrowsingDataRange; label: () => string }> = [
    { value: "hour", label: m.privacy_clear_range_hour },
    { value: "day", label: m.privacy_clear_range_day },
    { value: "week", label: m.privacy_clear_range_week },
    { value: "four_weeks", label: m.privacy_clear_range_month },
    { value: "everything", label: m.privacy_clear_range_all },
  ];
  const choices: ReadonlyArray<{
    kind: keyof ClearKinds;
    label: () => string;
    help: () => string;
  }> = [
    { kind: "history", label: m.privacy_clear_history, help: m.privacy_clear_history_help },
    { kind: "cookies", label: m.privacy_clear_cookies, help: m.privacy_clear_cookies_help },
    { kind: "cache", label: m.privacy_clear_cache, help: m.privacy_clear_cache_help },
    { kind: "downloads", label: m.privacy_clear_downloads, help: m.privacy_clear_downloads_help },
  ];

  const defaults: ClearKinds = { history: true, cookies: true, cache: true, downloads: false };
  const profile = $derived(tabs.profile()?.id);
  const lifetime = new AbortController();
  const requests = new SvelteMap<string, { range: BrowsingDataRange; kinds: ClearKinds }>();
  const submitted = $derived(profile ? requests.get(profile) : undefined);
  const pending = $derived(submitted !== undefined);
  let owner: { id: string | undefined };
  let open = $state(false);
  let range = $state<BrowsingDataRange>("hour");
  let kinds = $state({ ...defaults });
  let failure = $state<"failed" | "private" | null>(null);
  let cleared = $state(false);
  let opener = $state<HTMLButtonElement>();
  let chosen = $derived(Object.values(kinds).some(Boolean));

  onDestroy(() => lifetime.abort());
  $effect(() => {
    owner = { id: profile };
    open = false;
    cleared = false;
    failure = null;
    range = "hour";
    kinds = { ...defaults };
  });

  function dismiss() {
    failure = null;
    open = false;
  }

  async function clear() {
    const visit = owner;
    const { id } = visit;
    if (!open || !id || id !== profile || !chosen || pending) return;
    failure = null;
    // Keep this profile's choices locked even if the person switches away and back.
    const request = { range, kinds: { ...kinds } };
    requests.set(id, request);
    const outcome = await clearBrowsingData(id, request.range, request.kinds, lifetime.signal);
    requests.delete(id);
    if (lifetime.signal.aborted || visit !== owner || id !== profile) return;
    if (outcome === "cleared") {
      cleared = true;
      open = false;
    } else {
      // Some data left behind is a clear to try again.
      failure = outcome === "partial" ? "failed" : outcome;
    }
  }
</script>

{#snippet errorMessage()}
  <p class="result error" role="alert">
    {failure === "private" ? m.privacy_clear_private() : m.privacy_clear_failed()}
  </p>
{/snippet}

<div data-setting="privacy.clear" aria-busy={pending}>
  <SettingsRow title={field.label()} description={field.description()}>
    <Button
      bind:ref={opener}
      disabled={!profile}
      onclick={() => {
        if (!profile || owner.id !== profile) return;
        cleared = false;
        failure = null;
        open = true;
      }}>{m.privacy_clear_open()}</Button
    >
  </SettingsRow>
  {#if cleared}<p class="result" role="status">{m.privacy_clear_done()}</p>{/if}
  {#if failure && !open}{@render errorMessage()}{/if}
</div>

<Dialog.Root
  {open}
  onOpenChange={(next) => {
    if (!next) dismiss();
  }}
>
  <Dialog.Portal>
    <Dialog.Overlay class="settings-dialog-overlay" />
    <Dialog.Content
      class="settings-dialog"
      onCloseAutoFocus={(event) => {
        if (opener?.isConnected) {
          event.preventDefault();
          opener.focus();
        }
      }}
    >
      <Dialog.Title class="settings-dialog-title">{field.label()}</Dialog.Title>
      <Dialog.Description class="settings-dialog-description"
        >{m.privacy_clear_description()}</Dialog.Description
      >
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void clear();
        }}
      >
        <div class="settings-dialog-body">
          <Select
            label={m.privacy_clear_range()}
            value={submitted?.range ?? range}
            disabled={pending}
            options={ranges.map((option) => ({ value: option.value, label: option.label() }))}
            onchange={(value) => (range = value as BrowsingDataRange)}
          />
          <div class="choices">
            {#each choices as choice (choice.kind)}
              <Checkbox
                label={choice.label()}
                description={choice.help()}
                checked={submitted?.kinds[choice.kind] ?? kinds[choice.kind]}
                disabled={pending}
                onchange={(value) => (kinds[choice.kind] = value)}
              />
            {/each}
          </div>
          {#if failure}{@render errorMessage()}{/if}
        </div>
        <footer>
          <Button onclick={dismiss}>{pending ? m.panel_close() : m.action_cancel()}</Button>
          <Button type="submit" variant="primary" disabled={!chosen} {pending}
            >{m.privacy_clear_apply()}</Button
          >
        </footer>
      </form>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  .choices {
    display: grid;
    gap: 14px;
  }

  .result {
    margin: 12px 18px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .error {
    margin-inline: 0;
    color: var(--color-danger);
  }
</style>
