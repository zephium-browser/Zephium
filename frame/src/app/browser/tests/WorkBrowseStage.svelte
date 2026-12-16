<script lang="ts">
  let {
    onopen,
    onnewtab,
    browsing = false,
  }: {
    onopen: (id: string) => void;
    onnewtab: () => void;
    browsing?: boolean;
  } = $props();
</script>

<button type="button" disabled={browsing} onclick={onnewtab}>New tab</button>
<button type="button" disabled={browsing} onclick={() => onopen("tab-1")}>Open in Browse</button>
