<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  let { onconfirm, oncancel }: { onconfirm: () => void; oncancel: () => void } = $props();
</script>

<div class="confirm" role="group" aria-label={m.agent_confirm_full_access()}>
  <p>{m.agent_full_access_warning()}</p>
  <div class="actions">
    <Button variant="ghost" onclick={oncancel}>{m.agent_cancel()}</Button>
    <Button variant="danger" onclick={onconfirm}>{m.agent_confirm_full_access()}</Button>
  </div>
</div>

<style>
  .confirm {
    display: grid;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--color-danger);
    border-radius: var(--radius-row);
    background: color-mix(in srgb, var(--color-danger) 8%, var(--color-surface));
  }

  p {
    margin: 0;
    color: var(--color-danger);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
