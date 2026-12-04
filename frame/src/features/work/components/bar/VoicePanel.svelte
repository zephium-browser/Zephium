<script lang="ts">
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import { AudioWave01Icon } from "../../lib/icons";

  let { onlearn }: { onlearn: () => void } = $props();
</script>

<!-- What voice browsing is, before it is set up: part of Zephium Cloud. -->
<div class="voice" aria-label={m.desk_island_voice()}>
  <span class="wave" aria-hidden="true"
    ><Icon icon={AudioWave01Icon} size={18} strokeWidth={1.6} /></span
  >
  <p class="title">{m.desk_voice_title()}</p>
  <p class="line">{m.desk_voice_line()}</p>
  <p class="cloud">{m.desk_voice_cloud()}</p>
  <Button size="compact" variant="secondary" onclick={onlearn}>{m.desk_voice_learn()}</Button>
</div>

<style>
  .voice {
    display: grid;
    justify-items: start;
    gap: 6px;
    inline-size: 264px;
    padding: 10px 10px 8px;
  }

  .wave {
    display: grid;
    place-items: center;
    inline-size: 36px;
    block-size: 36px;
    margin-block-end: 4px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
  }

  p {
    margin: 0;
  }

  .title {
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
  }

  .line {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 17px;
  }

  .cloud {
    margin-block-end: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }
</style>
