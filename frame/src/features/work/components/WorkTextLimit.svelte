<script lang="ts">
  import * as m from "$shared/i18n/messages";

  let { id }: { id: string } = $props();
</script>

<p {id} role="alert">{m.work_text_too_long()}</p>

<style>
  p {
    margin: 0;
    color: var(--color-warning);
    font-size: var(--text-label);
    overflow-wrap: anywhere;
  }
</style>
