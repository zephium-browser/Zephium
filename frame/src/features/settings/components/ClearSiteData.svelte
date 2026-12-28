<script lang="ts">
  import { tabs } from "$domain/tabs";
  import { clearDataForPage, clearRequest } from "$domain/site-data";
  import * as notices from "$session/notice.svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import AccountDialog from "./account/AccountDialog.svelte";

  let request = $derived(clearRequest.pending());
  let host = $derived(request?.host ?? "");
  type Target = NonNullable<typeof request>;
  let attempt = $state.raw<{ target: Target; status: "pending" | "failed" | "private" } | null>(
    null,
  );
  let status = $derived(attempt?.target === request ? attempt.status : null);
  let pending = $derived(status === "pending");

  function current(target: Target) {
    if (clearRequest.pending() !== target) return false;
    if (tabs.profile()?.id === target.profile) return true;
    clearRequest.dismiss();
    return false;
  }

  async function clear() {
    const target = request;
    if (!target || pending || !current(target)) return;
    attempt = { target, status: "pending" };
    const outcome = await clearDataForPage(target.profile, target.origin);
    if (!current(target)) return;
    attempt = null;
    if (outcome === "cleared") {
      clearRequest.dismiss();
      notices.show(m.site_data_cleared({ site: target.host }), "data");
    } else if (outcome === "partial") {
      clearRequest.dismiss();
      notices.show(m.site_data_cleared_partly({ site: target.host }), "data");
    } else {
      attempt = { target, status: outcome };
    }
  }
</script>

<AccountDialog
  bind:open={
    () => request !== null,
    (open) => {
      if (open || pending) return;
      attempt = null;
      clearRequest.dismiss();
    }
  }
  title={m.site_data_clear_title({ site: host })}
  description={m.site_data_clear_description({ site: host })}
>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void clear();
    }}
  >
    {#if status === "private" || status === "failed"}<p class="error" role="alert">
        {status === "private"
          ? m.privacy_clear_private()
          : m.site_data_clear_failed({ site: host })}
      </p>{/if}
    <footer>
      <Button disabled={pending} onclick={() => clearRequest.dismiss()}>{m.action_cancel()}</Button>
      <Button type="submit" variant="danger" {pending}>{m.privacy_clear_apply()}</Button>
    </footer>
  </form>
</AccountDialog>

<style>
  .error {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-body);
  }
</style>
