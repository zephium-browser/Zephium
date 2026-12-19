<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import Icon from "$shared/ui/Icon";
  import { Archive01Icon, ArrowReloadHorizontalIcon, PencilEdit02Icon } from "../../lib/icons";
  import * as m from "$shared/i18n/messages";
  import "$shared/ui/Menu/popover.css";

  let {
    point,
    archived,
    onrename,
    onarchive,
    onrestore,
    onclose,
  }: {
    point: { x: number; y: number; trigger: HTMLButtonElement };
    archived: boolean;
    onrename: () => void;
    onarchive: () => void;
    onrestore: () => void;
    onclose: () => void;
  } = $props();
  let escaped = false;
  const anchor = { getBoundingClientRect: () => new DOMRect(point.x, point.y, 0, 0) };
</script>

<DropdownMenu.Root
  open
  onOpenChange={(open) => {
    if (!open) onclose();
  }}
>
  <DropdownMenu.Portal>
    <DropdownMenu.Content
      class="ui-menu"
      customAnchor={anchor}
      side="bottom"
      align="start"
      sideOffset={2}
      collisionPadding={10}
      onEscapeKeydown={() => (escaped = true)}
      onCloseAutoFocus={(event) => {
        event.preventDefault();
        if (escaped) point.trigger.focus({ preventScroll: true });
      }}
    >
      <DropdownMenu.Item class="ui-menu-item" onSelect={onrename}>
        <span class="ui-menu-icon" aria-hidden="true"
          ><Icon icon={PencilEdit02Icon} size={15} /></span
        >{m.work_rename()}
      </DropdownMenu.Item>
      {#if archived}
        <DropdownMenu.Item class="ui-menu-item" onSelect={onrestore}>
          <span class="ui-menu-icon" aria-hidden="true"
            ><Icon icon={ArrowReloadHorizontalIcon} size={15} /></span
          >{m.work_restore()}
        </DropdownMenu.Item>
      {:else}
        <DropdownMenu.Item class="ui-menu-item" onSelect={onarchive}>
          <span class="ui-menu-icon" aria-hidden="true"
            ><Icon icon={Archive01Icon} size={15} /></span
          >{m.work_archive()}
        </DropdownMenu.Item>
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
