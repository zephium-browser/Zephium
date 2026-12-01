<script lang="ts">
  import type { DeskAgentNativeAskV1 } from "$shared/ipc/bindings";
  let { review = null }: { review?: { desk: string; target: DeskAgentNativeAskV1 } | null } =
    $props();
</script>

<div
  data-work-stage-stub
  data-review-work={review?.target.work}
  data-review-execution={review?.target.execution}
  data-review-step={review?.target.step}
></div>
