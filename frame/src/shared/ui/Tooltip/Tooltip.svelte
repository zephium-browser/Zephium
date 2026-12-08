<script lang="ts">
  import type { Snippet } from "svelte";
  import { shortcutKeys, tipAttributes, titleText, type TooltipSide } from "./context";
  import { layer } from "./layer.svelte";

  type TriggerProps = Record<string, unknown>;

  let {
    label,
    shortcut,
    side,
    disabled = false,
    describes = false,
    child: draw,
    ...rest
  }: {
    /** What the control is called, said as the tooltip. */
    label: string;
    /** The key that does the same, such as "⌘T" or ["Ctrl", "T"]. */
    shortcut?: string | string[];
    /** Left out, a vertical toolbar opens it beside the control and anything else below. */
    side?: TooltipSide;
    disabled?: boolean;
    /** The label adds to the control's accessible name rather than repeating it. */
    describes?: boolean;
    /** Draws the control. Spread `props` on it: they hand its name to the
     *  window's tooltip and, beside a page, to the system's title. */
    child: Snippet<[{ props: TriggerProps }]>;
    [attribute: string]: unknown;
  } = $props();

  const uid = $props.id();
  const described = `${uid}-tip`;
  const given = $derived.by<TriggerProps>(() => {
    const keys = shortcutKeys(shortcut);
    const own: TriggerProps = { ...rest, disabled };
    if (!label) return own;
    if (layer.mounted && layer.native) own.title = titleText(label, keys);
    else Object.assign(own, tipAttributes(label, keys, side));
    if (describes)
      own["aria-describedby"] = [rest["aria-describedby"], described].filter(Boolean).join(" ");
    return own;
  });
</script>

{@render draw({ props: given })}{#if describes && label}<span id={described} hidden>{label}</span
  >{/if}
