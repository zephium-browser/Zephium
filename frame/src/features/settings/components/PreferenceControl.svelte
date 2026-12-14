<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { preferences, type PreferenceKey } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import type { FieldId } from "../lib/catalog";

  let {
    preference,
    label,
    focusFallback,
    children,
  }: { preference: PreferenceKey; label: string; focusFallback?: FieldId; children: Snippet } =
    $props();

  $effect(() => {
    const key = preference;
    if (preferences.unread(key)) untrack(() => void preferences.retryRead(key));
  });

  async function retry(button: HTMLButtonElement) {
    const key = preference;
    const control = button.parentElement;
    // Some recovery rows disappear once the saved value is available.
    const fallback = focusFallback
      ? button.closest("section")?.querySelector(`[data-setting="${focusFallback}"]`)
      : null;
    const focused = document.activeElement === button;
    await preferences.retryRead(key);
    await tick();
    if (
      focused &&
      key === preference &&
      document.hasFocus() &&
      document.activeElement === document.body
    ) {
      const row = control?.isConnected ? control : fallback;
      if (row?.isConnected)
        row.querySelector<HTMLElement>("input, button")?.focus({ preventScroll: true });
    }
  }
</script>

{#if preferences.unread(preference)}
  <Button
    variant="ghost"
    pending={preferences.retrying(preference)}
    aria-label={m.surface_retry() + " · " + label}
    onclick={(event) => void retry(event.currentTarget)}>{m.surface_retry()}</Button
  >
{:else}
  {@render children()}
{/if}
