<script lang="ts">
  import { extensions } from "$domain/extensions";
  import { tabs } from "$domain/tabs";
  import { webext } from "$domain/webext";
  import * as m from "$shared/i18n/messages";
  import ExtensionActions from "./ExtensionActions.svelte";
  import ManageExtensions from "./ManageExtensions.svelte";

  let failure = $derived(extensions.failureReason(tabs.profile()?.id ?? null, tabs.activeId()));

  const failureMessage = (reason: ReturnType<typeof extensions.failureReason>) => {
    switch (reason) {
      case "tab_discarded":
        return m.webext_action_failed_tab_discarded();
      case "action_disabled":
        return m.webext_action_failed_action_disabled();
      case "popup_capacity_exceeded":
      case "capacity_exceeded":
        return m.webext_action_failed_capacity();
      case "unsupported_platform":
        return m.webext_action_failed_unsupported_platform();
      case "shutting_down":
        return m.webext_action_failed_shutting_down();
      case "runtime_superseded":
      case "runtime_unavailable":
      case "tab_unavailable":
      case "action_unavailable":
        return m.webext_action_failed_runtime_changed();
      case "popup_unavailable":
        return m.webext_action_failed_popup_unavailable();
      case "invalid_request":
      case "native_admission_failed":
        return m.webext_action_failed_invalid_request();
      case null:
        return "";
    }
  };
</script>

<!-- Stays mounted while the panel is closed: an extension's key opens its
     action from the buttons here. The name and the way to manage them, then
     a row for each extension. -->
{#if webext.canManage()}
  <div class="extensions" data-tray-tools>
    <div class="row">
      <ManageExtensions />
    </div>
    {#if webext.isAvailable()}<ExtensionActions />{/if}
    {#if failure !== null}
      <p role="status" aria-live="polite" class="failure">{failureMessage(failure)}</p>
    {/if}
  </div>
{/if}

<style>
  /* The name's text starts where the icons of the rows around do, and the
     buttons' glyphs end where their switch does: their plates reach past. */
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: var(--menu-row);
    padding-block: 2px;
    padding-inline: 0 calc(var(--menu-item-inset) - 4px);
  }

  .failure {
    margin-block: 0 4px;
    margin-inline: var(--menu-item-inset);
    font-size: var(--text-label);
    line-height: 1.4;
    color: var(--color-muted);
  }
</style>
