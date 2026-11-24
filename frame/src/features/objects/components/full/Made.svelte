<script module lang="ts">
  import type { MadeKind } from "../../lib/types";
  /** Each kind's renderer is its own chunk, fetched the first time one is shown. */
  const LOADERS: Record<Exclude<MadeKind, "reply">, () => Promise<{ default: unknown }>> = {
    plot: () => import("./Plot.svelte"),
    sheet: () => import("./Sheet.svelte"),
    picks: () => import("./Picks.svelte"),
    plan: () => import("./Plan.svelte"),
    list: () => import("./List.svelte"),
    diagram: () => import("./Diagram.svelte"),
    code: () => import("./Code.svelte"),
    diff: () => import("./Diff.svelte"),
    document: () => import("./Document.svelte"),
    draft: () => import("./Draft.svelte"),
    media: () => import("./Media.svelte"),
    project: () => import("./Project.svelte"),
    subject: () => import("./Subject.svelte"),
  };
  const table = () => import("./TableBlock.svelte");
</script>

<script lang="ts">
  import type { ComponentProps } from "svelte";
  import RenderMade from "./RenderMade.svelte";

  let props: Pick<ComponentProps<typeof RenderMade>, "object" | "actions" | "centre"> = $props();
</script>

<RenderMade {...props} loaders={LOADERS} {table} />
