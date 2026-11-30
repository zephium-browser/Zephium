<script lang="ts">
  import { ComputerIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import Switch from "$shared/ui/Switch";
  import * as m from "$shared/i18n/messages";
  import { placeWords, refusalWords } from "../lib/words";
</script>

<!-- Where it runs: this computer, and the cloud that Pro brings, which native refuses until then. -->
<div class="place">
  <p class="here"><Icon icon={ComputerIcon} size={14} />{placeWords()}</p>
  <Switch
    label={m.automation_cloud()}
    description={refusalWords("cloud_unavailable")}
    checked={false}
    disabled
  />
</div>

<style>
  .place {
    display: grid;
    gap: 10px;
  }

  .here {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .here :global(svg) {
    color: var(--color-muted);
  }
</style>
