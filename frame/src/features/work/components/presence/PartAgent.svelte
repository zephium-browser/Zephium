<script lang="ts">
  import { Shimmer } from "$shared/ui/presence";
  import type { PartView } from "../../lib/canvas-model";
  import * as m from "$shared/i18n/messages";

  /**
   * What the part's helper does now, in one word at the part's top-right.
   * No face of its own: the lead is the one character on the canvas, and a
   * working part's word carries the light instead.
   */
  let { part }: { part: Pick<PartView, "helper" | "state" | "now" | "summary"> } = $props();

  const working = $derived(part.state === "running");
  const word = (now: string | undefined) => {
    if (!now) return m.work_line_thinking();
    if (now.startsWith(m.work_line_searching())) return m.work_line_searching();
    if (now.startsWith(m.work_part_reading())) return m.work_part_reading();
    return part.helper === "research"
      ? m.work_line_searching()
      : part.helper === "browser" || part.helper === "lead"
        ? m.work_part_reading()
        : m.work_env_working();
  };
  const said = $derived(
    part.state === "waiting"
      ? m.work_line_waiting_for_you()
      : working
        ? word(part.now)
        : part.state === "done"
          ? m.work_part_state_done()
          : m.work_part_state_next(),
  );
</script>

<!-- A part that could not finish says so once, in its own row, with its one remedy: no second voice here. -->
{#if part.state !== "failed" && part.state !== "stopped"}
  <span class="part-agent {part.state}" title={said}>
    <span class="said"
      >{#if working}<Shimmer text={said} />{:else}{said}{/if}</span
    >
  </span>
{/if}

<style>
  .part-agent {
    display: flex;
    align-items: center;
    gap: 6px;
    max-inline-size: 100%;
    block-size: 20px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    pointer-events: none;
    animation: agent-in var(--motion-fast) var(--ease-out);
  }

  .said {
    min-inline-size: 0;
    overflow: hidden;
  }

  .running,
  .waiting {
    color: var(--color-text);
  }

  .waiting .said {
    font-weight: 600;
  }

  .done .said,
  .planned .said {
    color: var(--color-faint);
  }

  @keyframes agent-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
</style>
