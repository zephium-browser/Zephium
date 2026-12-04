<script lang="ts">
  import { useStore, useSvelteFlow } from "@xyflow/svelte";
  type Flow = ReturnType<typeof useSvelteFlow>;
  /** Hands the flow's helpers to the canvas, which sits outside the flow's context. */
  let { onready, held }: { onready: (flow: Flow) => void; held: () => boolean } = $props();
  const flow = useSvelteFlow();
  const store = useStore();
  $effect(() => onready(flow));
  // A view written from outside the flow (a pinch, an opening, a restore) moves only what is
  // drawn; the flow's pan and zoom keep their own. Without this the next pan starts from the
  // old view and the zoom snaps back. A move the flow is making itself is left to finish.
  $effect(() => {
    const view = store.viewport;
    if (!held()) store.panZoom?.syncViewport(view);
  });
</script>
