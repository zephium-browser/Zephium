<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import AgentMark from "$shared/ui/AgentMark";
  import EngineMark from "$shared/ui/EngineMark";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { AGENT, type HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "visit" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let visit = $derived(data.item.visit);
  let image = $derived(top.icon(visit.icon));
  let searched = $derived(visit.kind === "search");
  // What was found on the page says more than its title; a search says its words.
  let first = $derived(
    visit.state === "signin"
      ? m.agent_visit_signin({ host: visit.host })
      : visit.state === "failed"
        ? m.agent_visit_failed()
        : (data.item.found?.text ?? (searched ? `“${visit.title}”` : visit.title)),
  );
  let second = $derived(searched ? m.agent_visit_search() : visit.host);
  // The page the agent is on now: its words are at work, the one thing that shimmers here.
  let now = $derived(
    visit.state === "live" &&
      data.item.request.state === "working" &&
      !top.settling(data.item.request.id),
  );
</script>

<div
  class="visit"
  class:arrive={top.arrived(id)}
  class:failed={visit.state === "failed"}
  role="button"
  tabindex="-1"
  aria-label={`${first}. ${second}${visit.state === "live" ? `. ${m.agent_visit_live()}` : ""}`}
  aria-pressed={top.selected(id)}
  aria-busy={visit.state === "live"}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  <span class="frame" class:selected={top.selected(id)}>
    <Sheet
      picture={visit.picture}
      preview={visit.preview}
      width={AGENT.visit.width}
      height={AGENT.visit.sheet}
    >
      <span class="face"
        >{#if searched && visit.engine}<EngineMark engine={visit.engine} size={20} />{:else}<Mark
            {image}
            name={visit.host}
            host={visit.host}
            size={24}
          />{/if}</span
      >
    </Sheet>
    {#if visit.state === "live" || visit.state === "signin"}<span
        class="held"
        title={m.agent_visit_live()}><AgentMark size={12} /></span
      >{/if}
    {#if data.item.more > 0}<span class="more">{m.agent_visit_more({ count: data.item.more })}</span
      >{/if}
  </span>
  {#if !far?.far}
    <span class="caption">
      <span
        class="first"
        class:found={!!data.item.found}
        class:ask={visit.state === "signin"}
        dir="auto"
        >{#if now}<Shimmer text={first} />{:else}{first}{/if}</span
      >
      <span class="second" dir="auto">{second}</span>
    </span>
  {/if}
</div>

<style>
  .visit {
    display: flex;
    flex-direction: column;
    gap: 6px;
    cursor: default;
  }

  .frame {
    position: relative;
    display: block;
    border-radius: var(--home-sheet-radius);
  }

  .face {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }

  /* The agent has this page now: its mark rides the picture's corner. */
  .held {
    position: absolute;
    inset-block-start: 6px;
    inset-inline-end: 6px;
    display: grid;
    place-items: center;
    inline-size: 20px;
    block-size: 20px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }

  .more {
    position: absolute;
    inset-block-end: 6px;
    inset-inline-start: 6px;
    padding: 1px 7px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 16px;
  }

  .failed .frame {
    opacity: 0.55;
  }

  .caption {
    display: grid;
    gap: 1px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .first,
  .second {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .first {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .first.found {
    color: var(--color-label-secondary);
    font-weight: 600;
  }

  .first.ask {
    color: var(--color-accent);
    font-weight: 600;
  }

  .second {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }
</style>
