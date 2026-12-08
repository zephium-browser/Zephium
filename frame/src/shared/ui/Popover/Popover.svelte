<script lang="ts">
  import { Popover } from "bits-ui";
  import type { Snippet } from "svelte";
  import "../Menu/popover.css";
  import { layoutAnchor } from "../Menu/anchor";
  import { menuMaterialFor } from "../Menu/material";

  let {
    label,
    trigger,
    children,
    contentClass = "",
    side = "bottom",
    align = "start",
    open = $bindable(false),
    onopenchange,
  }: {
    /** Names the panel for assistive technology. */
    label: string;
    /** Draws the control that opens it: spread `props` on it. */
    trigger: Snippet<[{ props: Record<string, unknown> }]>;
    children: Snippet;
    /** Added to the floating panel, for its own width and layout. */
    contentClass?: string;
    side?: "top" | "bottom" | "left" | "right";
    align?: "start" | "center" | "end";
    open?: boolean;
    onopenchange?: (open: boolean) => void;
  } = $props();

  let triggerElement = $state<HTMLElement | null>(null);
  let material = $state<"opaque" | undefined>();
  // A modal dialog holds the top layer; a popover inside it opens inside it.
  const layer = $derived(triggerElement?.closest("dialog") ?? "body");
</script>

<!-- The menu's material and motion around a panel of anything: a date, a form, a choice with parts. -->
<Popover.Root
  bind:open
  onOpenChange={(next) => {
    if (next) material = menuMaterialFor(triggerElement);
    onopenchange?.(next);
  }}
>
  <Popover.Trigger bind:ref={triggerElement}>
    {#snippet child({ props })}{@render trigger({ props })}{/snippet}
  </Popover.Trigger>
  <Popover.Portal to={layer}>
    <Popover.Content
      data-menu-material={material}
      class={["ui-menu ui-popover", contentClass].filter(Boolean).join(" ")}
      {side}
      {align}
      sideOffset={6}
      collisionPadding={10}
      customAnchor={layoutAnchor(triggerElement)}
      aria-label={label}
    >
      {@render children()}
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
