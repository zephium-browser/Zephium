<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { preferences, type PreferenceKey } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import SettingsRow from "$shared/ui/SettingsRow";
  import { fields, type FieldId } from "../lib/catalog";

  let {
    id,
    preference,
    description,
    children,
  }: { id: FieldId; preference: PreferenceKey; description?: string; children: Snippet } = $props();
  let field = $derived(fields[id]);

  $effect(() => {
    const key = preference;
    if (preferences.unread(key)) untrack(() => void preferences.retryRead(key));
  });

  async function retry(button: HTMLButtonElement) {
    const key = preference;
    const control = button.parentElement;
    const focused = document.activeElement === button;
    await preferences.retryRead(key);
    await tick();
    if (
      focused &&
      key === preference &&
      control?.isConnected &&
      document.hasFocus() &&
      document.activeElement === document.body
    )
      control.querySelector("button")?.focus({ preventScroll: true });
  }
</script>

<SettingsRow settingId={id} title={field.label()} description={description ?? field.description()}>
  {#if preferences.unread(preference)}
    <Button
      variant="ghost"
      pending={preferences.retrying(preference)}
      aria-label={m.surface_retry() + " · " + field.label()}
      onclick={(event) => void retry(event.currentTarget)}>{m.surface_retry()}</Button
    >
  {:else}
    {@render children()}
  {/if}
</SettingsRow>
