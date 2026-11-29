<script lang="ts">
  import { InboxIcon } from "@hugeicons/core-free-icons";
  import type { PanelHostProps } from "../tool-views";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  let props: PanelHostProps = $props();
</script>

<!--
  The Inbox's place in the panel. Its items, groups and answers arrive with
  the task model: they take the body's place, and the empty state stays as
  what the Inbox says when nothing is waiting.
-->
<ToolFrame {...props} caption={false}>
  <div class="inbox-empty" role="status" tabindex="-1" data-tool-focus>
    <span class="mark" aria-hidden="true"><Icon icon={InboxIcon} size={20} /></span>
    <p class="title">{m.tool_inbox_empty()}</p>
    <p class="help">{m.tool_inbox_empty_help()}</p>
  </div>
</ToolFrame>

<style>
  .inbox-empty {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 6px;
    min-block-size: 100%;
    padding: 24px 32px 64px;
    box-sizing: border-box;
    outline: none;
    text-align: center;
  }

  .mark {
    display: grid;
    inline-size: 44px;
    block-size: 44px;
    margin-block-end: 10px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    color: var(--color-muted);
    place-items: center;
  }

  .title {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-body);
    font-weight: 550;
  }

  .help {
    max-inline-size: 260px;
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 1.5;
    text-wrap: balance;
  }
</style>
