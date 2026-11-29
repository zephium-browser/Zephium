<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import type { LauncherTrigger, Rejection } from "$shared/ipc/bindings";
  import { IS_MAC } from "$shared/platform";
  import { acceleratorFrom, acceleratorKeys, heldModifiers } from "$shared/lib/accelerator";
  import { isComposing } from "$shared/lib/keyboard";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Button from "$shared/ui/Button";
  import ShortcutField from "./ShortcutField.svelte";

  /** The launcher's own shortcut answers the same refusals. */
  let { reasons }: { reasons: Record<Rejection, () => string> } = $props();

  let trigger = $state<LauncherTrigger | null>(null);
  let recording = $state(false);
  let applying = $state(false);
  let held = $state<string[]>([]);
  let rejection = $state<Rejection | null>(null);
  let failed = $state(false);
  let disposed = false;

  let shortcut = $derived(trigger?.capture_shortcut || null);
  let keys = $derived(shortcut ? acceleratorKeys(shortcut, IS_MAC) : []);
  let status = $derived.by(() => {
    if (rejection) return reasons[rejection]();
    if (recording) return m.launcher_shortcut_recording();
    if (failed) return m.panel_action_failed();
    if (!shortcut) return m.capture_shortcut_none();
    if (!trigger?.capture_registered) return m.launcher_shortcut_unregistered();
    return m.capture_shortcut_ready();
  });

  async function refresh() {
    try {
      trigger = await commands.launcherTrigger();
    } catch {
      failed = true;
    }
  }

  async function begin() {
    if (!trigger?.editable || applying) return;
    rejection = null;
    failed = false;
    recording = true;
    held = [];
    await commands.launcherRecordShortcut(true).catch(() => {});
  }

  async function end() {
    if (!recording) return;
    recording = false;
    held = [];
    await commands.launcherRecordShortcut(false).catch(() => {});
    await refresh();
  }

  /** An empty accelerator unbinds it, which is where it starts. */
  async function apply(accelerator: string) {
    if (applying) return;
    applying = true;
    held = [];
    try {
      const change = await commands.captureSetShortcut(accelerator);
      if (disposed) return;
      if (!change) {
        failed = true;
        await end();
        return;
      }
      trigger = change.trigger;
      if (change.type === "applied") {
        rejection = null;
        if (recording) {
          recording = false;
          await commands.launcherRecordShortcut(false).catch(() => {});
        }
      } else {
        rejection = change.reason;
        if (recording) await commands.launcherRecordShortcut(true).catch(() => {});
      }
    } catch {
      if (!disposed) {
        failed = true;
        await end();
      }
    } finally {
      applying = false;
    }
  }

  function keydown(event: KeyboardEvent) {
    if (!recording || isComposing(event)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape" && !event.metaKey && !event.ctrlKey && !event.altKey) {
      rejection = null;
      void end();
      return;
    }
    if (applying) return;
    const accelerator = acceleratorFrom(event, IS_MAC);
    if (accelerator) {
      rejection = null;
      void apply(accelerator);
    } else held = heldModifiers(event, IS_MAC);
  }

  onMount(() => {
    void refresh();
    return () => {
      disposed = true;
      if (recording) void commands.launcherRecordShortcut(false).catch(() => {});
    };
  });
</script>

<svelte:window
  onkeydown={keydown}
  onkeyup={(event) => {
    if (recording && !applying) held = heldModifiers(event, IS_MAC);
  }}
  onblur={() => void end()}
/>

<SettingsRow title={m.capture_shortcut()} description={status}>
  <div class="shortcut">
    {#if shortcut && !recording}<Button
        variant="ghost"
        size="compact"
        disabled={applying}
        onclick={() => void apply("")}>{m.capture_shortcut_remove()}</Button
      >{/if}
    <ShortcutField
      {keys}
      {held}
      {recording}
      prompt={m.launcher_shortcut_press()}
      warn={!!shortcut && !trigger?.capture_registered}
      disabled={!trigger?.editable}
      label={recording ? m.launcher_shortcut_recording() : m.capture_shortcut_record()}
      onclick={() => (recording ? void end() : void begin())}
    />
  </div>
</SettingsRow>

<style>
  .shortcut {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
</style>
