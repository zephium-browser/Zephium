<script lang="ts">
  import type { SessionAgent } from "$domain/sessions";
  import Icon from "$shared/ui/Icon";
  import { Search01Icon } from "../../lib/icons";
  import SessionMark from "../session/SessionMark.svelte";
  let {
    id,
    agent,
    text,
    summary,
    at,
    expand,
  }: {
    id: string;
    agent: SessionAgent | null;
    text: string;
    summary: string;
    at: number;
    expand: () => void;
  } = $props();
  const relative = $derived.by(() => {
    if (!at) return "";
    const minutes = Math.round((at - Date.now()) / 60000);
    const unit = Math.abs(minutes) < 60 ? "minute" : Math.abs(minutes) < 1440 ? "hour" : "day";
    return new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "short" }).format(
      Math.round(minutes / (unit === "minute" ? 1 : unit === "hour" ? 60 : 1440)),
      unit,
    );
  });
</script>

<button class="chip nodrag nopan" data-canvas-stop={id} onclick={expand}
  >{#if agent}<SessionMark {agent} />{:else}<Icon icon={Search01Icon} size={14} />{/if}<strong
    >{text}</strong
  ><span>{summary}</span><time>{relative}</time></button
>

<style>
  .chip {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 560px;
    height: 40px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
    text-align: start;
  }

  .chip:focus-visible {
    outline: 2px solid var(--color-ring);
  }

  strong,
  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  strong {
    flex: 0 1 auto;
    font-size: 13px;
    font-weight: 550;
  }

  span {
    flex: 0 3 auto;
    font-size: var(--text-label);
    color: var(--color-faint);
  }

  time {
    flex: none;
    margin-inline-start: auto;
    font-size: var(--text-caption);
    color: var(--color-faint);
  }
</style>
