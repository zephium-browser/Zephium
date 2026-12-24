<script lang="ts">
  import { Cancel01Icon, Maximize01Icon, MinusSignIcon } from "@hugeicons/core-free-icons";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
</script>

<div class="flex gap-0.5 pr-2">
  <button
    type="button"
    class="window-button"
    aria-label={m.window_minimize()}
    title={m.window_minimize()}
    onclick={() => void getCurrentWindow().minimize()}
  >
    <Icon icon={MinusSignIcon} size={13} />
  </button>
  <button
    type="button"
    class="window-button"
    aria-label={m.window_maximize_or_restore()}
    title={m.window_maximize_or_restore()}
    onclick={() => void getCurrentWindow().toggleMaximize()}
  >
    <Icon icon={Maximize01Icon} size={11} />
  </button>
  <button
    type="button"
    class="window-button window-button-close"
    aria-label={m.window_close()}
    title={m.window_close()}
    onclick={() => void getCurrentWindow().close()}
  >
    <Icon icon={Cancel01Icon} size={13} />
  </button>
</div>
