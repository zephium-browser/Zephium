<script lang="ts">
  import type { SessionStartProps, SessionViewProps } from "$domain/sessions";
  let props: SessionStartProps | SessionViewProps = $props();
</script>

<button onclick={props.onclose}>Close fixture</button>
