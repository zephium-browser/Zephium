<script lang="ts" module>
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { Snippet as MarkSnippet } from "svelte";
  export type MenuEntry =
    | {
        kind: "item";
        id: string;
        label: string;
        icon?: IconSvgElement;
        /** A site's own mark, drawn in place of `icon` once it has arrived. */
        site?: { image: ImageData | null; tone?: "dark" | "light" | "mid" };
        /** A mark shipped with the app, drawn in place of `icon`. */
        image?: string;
        /** A mark the caller draws, such as a provider's, in place of `icon`. */
        mark?: MarkSnippet;
        hint?: string;
        checked?: boolean;
        danger?: boolean;
        disabled?: boolean;
      }
    | { kind: "separator" }
    | { kind: "heading"; label: string }
    | {
        kind: "submenu";
        label: string;
        icon?: IconSvgElement;
        entries: MenuEntry[];
      };
</script>

<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import type { Snippet } from "svelte";
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "../Icon/Icon.svelte";
  import FavIcon from "../FavIcon/FavIcon.svelte";
  import Mark from "./Mark.svelte";
  import MenuStep from "./MenuStep.svelte";
  import Tooltip from "../Tooltip/Tooltip.svelte";
  import "./popover.css";
  import { menuMaterialFor } from "./material";
  import { layoutAnchor } from "./anchor";
  let {
    label,
    entries,
    trigger,
    control,
    triggerClass = "",
    contentClass = "",
    side = "bottom",
    align = "start",
    returnFocus,
    onselect,
    onopenchange,
    open = $bindable(false),
    disabled = false,
    tooltip,
  }: {
    label: string;
    entries: MenuEntry[];
    /** What the menu's own trigger shows. */
    trigger?: Snippet;
    /** Draws the trigger itself, such as an IconButton, in place of `trigger`:
     *  spread `props` on it. */
    control?: Snippet<[{ props: Record<string, unknown> }]>;
    triggerClass?: string;
    /** Added to the floating panel, for a surface that needs its own material. */
    contentClass?: string;
    side?: "top" | "bottom" | "left" | "right";
    align?: "start" | "center" | "end";
    /** Asked as the menu closes; false leaves focus where the chosen action put
     *  it, such as a field the action opened, instead of back on the trigger. */
    returnFocus?: () => boolean;
    onselect: (id: string) => void;
    onopenchange?: (open: boolean) => void;
    open?: boolean;
    disabled?: boolean;
    /** Names a trigger that shows only an icon, as its tooltip. */
    tooltip?: string;
  } = $props();
  let triggerElement = $state<HTMLButtonElement | null>(null);
  let contentElement = $state<HTMLElement | null>(null);
  // A modal dialog holds the top layer; its menus open inside it to be seen and reached.
  const layer = $derived(triggerElement?.closest("dialog") ?? "body");
  // A menu that holds a choice opens with the keyboard on it, not on its first row.
  function startOnChoice() {
    requestAnimationFrame(() => {
      const content = contentElement;
      if (!content?.contains(document.activeElement)) return;
      content
        .querySelector<HTMLElement>(
          '[role="menuitemcheckbox"][aria-checked="true"]:not([data-disabled])',
        )
        ?.focus();
    });
  }
  let material = $state<"opaque" | undefined>();
  // A menu that can express a choice keeps the mark column on every row, so
  // the labels do not step sideways as the choice moves.
  const choosing = (list: MenuEntry[]) =>
    list.some((entry) => entry.kind === "item" && "checked" in entry);
  let contentClasses = $derived(["ui-menu ui-menu-scroll", contentClass].filter(Boolean).join(" "));
</script>

{#snippet lead(entry: Extract<MenuEntry, { kind: "item" | "submenu" }>)}
  {#if "mark" in entry && entry.mark}
    <span class="ui-menu-icon" aria-hidden="true">{@render entry.mark()}</span>
  {:else if "image" in entry && entry.image}
    <span class="ui-menu-icon" aria-hidden="true"
      ><img src={entry.image} width="16" height="16" alt="" draggable="false" /></span
    >
  {:else if "site" in entry && entry.site}
    <span class="ui-menu-icon" aria-hidden="true"
      ><FavIcon
        image={entry.site.image}
        tone={entry.site.tone}
        size={16}
        lit
        fallback={entry.icon}
      /></span
    >
  {:else if entry.icon}
    <span class="ui-menu-icon" aria-hidden="true"><Icon icon={entry.icon} size={15} /></span>
  {/if}
{/snippet}

{#snippet list(items: MenuEntry[])}
  {@const choice = choosing(items)}
  {#each items as entry, index (index)}
    {#if entry.kind === "separator"}
      <DropdownMenu.Separator class="ui-menu-separator" />
    {:else if entry.kind === "heading"}
      <div class="ui-menu-heading" role="presentation">{entry.label}</div>
    {:else if entry.kind === "submenu"}
      <DropdownMenu.Sub>
        <DropdownMenu.SubTrigger class="ui-menu-item">
          {@render lead(entry)}
          {entry.label}
          <span class="ui-menu-chevron" aria-hidden="true"
            ><Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} /></span
          >
        </DropdownMenu.SubTrigger>
        <!-- Out of the parent's scroller, which would clip it to a scrollbar. -->
        <DropdownMenu.Portal to={layer}>
          <DropdownMenu.SubContent
            data-menu-material={material}
            class={`${contentClasses} ui-menu-sub`}
            sideOffset={4}
            collisionPadding={10}
          >
            <MenuStep dir="up" />
            {@render list(entry.entries)}
            <MenuStep dir="down" />
          </DropdownMenu.SubContent>
        </DropdownMenu.Portal>
      </DropdownMenu.Sub>
    {:else}
      {@const Item = "checked" in entry ? DropdownMenu.CheckboxItem : DropdownMenu.Item}
      <Item
        {..."checked" in entry ? { checked: entry.checked === true } : {}}
        class="ui-menu-item"
        textValue={entry.label}
        disabled={entry.disabled}
        data-danger={entry.danger || undefined}
        onSelect={() => onselect(entry.id)}
      >
        {@render lead(entry)}
        {entry.label}
        {#if entry.hint}<span class="ui-menu-hint" aria-hidden="true">{entry.hint}</span>{/if}
        {#if choice}<Mark on={entry.checked === true} />{/if}
      </Item>
    {/if}
  {/each}
{/snippet}

<DropdownMenu.Root
  bind:open
  onOpenChange={(open) => {
    if (open) {
      material = menuMaterialFor(triggerElement);
      if (choosing(entries)) startOnChoice();
    }
    onopenchange?.(open);
  }}
>
  {#if control}<DropdownMenu.Trigger bind:ref={triggerElement} aria-label={label} {disabled}>
      {#snippet child({ props })}{@render control({ props })}{/snippet}
    </DropdownMenu.Trigger>{:else if tooltip}<Tooltip label={tooltip} {disabled}>
      {#snippet child({ props })}<DropdownMenu.Trigger
          {...props}
          bind:ref={triggerElement}
          class={triggerClass}
          aria-label={label}
          {disabled}
        >
          {@render trigger?.()}
        </DropdownMenu.Trigger>{/snippet}
    </Tooltip>{:else}<DropdownMenu.Trigger
      bind:ref={triggerElement}
      class={triggerClass}
      aria-label={label}
      {disabled}
    >
      {@render trigger?.()}
    </DropdownMenu.Trigger>{/if}
  <DropdownMenu.Portal to={layer}>
    <DropdownMenu.Content
      bind:ref={contentElement}
      data-menu-material={material}
      class={contentClasses}
      {side}
      {align}
      customAnchor={layoutAnchor(triggerElement)}
      sideOffset={6}
      collisionPadding={10}
      onCloseAutoFocus={(event) => {
        if (returnFocus && !returnFocus()) event.preventDefault();
      }}
    >
      <MenuStep dir="up" />
      {@render list(entries)}
      <MenuStep dir="down" />
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
