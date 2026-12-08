<script lang="ts">
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import type { SiteContinuationAction } from "../../lib/canvas-context";

  let { action }: { action: SiteContinuationAction } = $props();
  let pending = $state(false);
  let failed = $state(false);
  const explanation = $derived(
    {
      sign_in: m.work_session_sign_in,
      challenge: m.work_session_check,
      denied: m.work_session_denied,
    }[action.reason]({ site: action.site }),
  );

  async function accept(event: MouseEvent) {
    event.stopPropagation();
    if (pending) return;
    pending = true;
    failed = false;
    try {
      failed = !(await action.useSession());
    } catch {
      failed = true;
    } finally {
      pending = false;
    }
  }
</script>

<div class="continuation nodrag nopan">
  <p>{explanation}</p>
  <div class="actions">
    <Button size="compact" variant="secondary" disabled={pending} onclick={accept}>
      {m.work_session_continue({ site: action.site })}
    </Button>
    <Button
      size="compact"
      variant="ghost"
      onclick={(event: MouseEvent) => {
        event.stopPropagation();
        action.openSite();
      }}
    >
      {m.work_session_open_site({ site: action.site })}
    </Button>
  </div>
  {#if failed}<p role="status">{m.work_session_unavailable()}</p>{/if}
</div>

<style>
  .continuation {
    display: grid;
    gap: 8px;
    margin-block-start: 16px;
    padding-block-start: 12px;
    border-block-start: 1px solid var(--color-border);
    color: var(--color-muted);
  }

  .continuation p {
    margin: 0;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
  }
</style>
