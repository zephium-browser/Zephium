<script lang="ts">
  import { onMount } from "svelte";
  import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
  import { agentIntent } from "$domain/agent-sessions";
  import type { SessionAgent } from "$domain/sessions";
  import type { AgentProviderV1 } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { Character } from "$shared/ui/presence";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { agentKind, providerMark } from "../lib/words";

  let {
    profile,
    space,
    chosen,
    onchoose,
  }: {
    profile: string;
    space: string;
    chosen: SessionAgent;
    onchoose: (agent: SessionAgent) => void;
  } = $props();

  // The menu comes as the field's own menus do, after the field.
  const loadMenu = () => import("$shared/ui/Menu");
  // Only the agents installed here are offered; Zephium is always there.
  let providers = $state.raw<AgentProviderV1[]>([]);
  let heard = $state(false);
  async function load() {
    const result = await agentIntent((client) => client.providers(false), { profile, space });
    if (result.kind !== "settled") return;
    const installed = result.value.filter((row) => row.path);
    providers = installed.filter(
      (row, at) =>
        installed.findIndex((one) => agentKind(one.provider) === agentKind(row.provider)) === at,
    );
    heard = true;
  }
  onMount(() => void load());
  // A remembered agent that is gone falls back to Zephium.
  $effect(() => {
    if (
      heard &&
      chosen !== "zephium" &&
      !providers.some((row) => agentKind(row.provider) === chosen)
    )
      onchoose("zephium");
  });

  const MARKS = { anthropic, open_ai: openAi, google, compatible };
  const current = $derived(providers.find((row) => agentKind(row.provider) === chosen));
  const name = $derived(current?.provider.label ?? m.pref_ai_provider_option_0());
  const entries = $derived<MenuEntry[]>([
    {
      kind: "item",
      id: "zephium",
      label: m.pref_ai_provider_option_0(),
      mark: zephiumMark,
      checked: chosen === "zephium",
    },
    ...(providers.length
      ? ([
          { kind: "separator" },
          { kind: "heading", label: m.agent_picker_coding() },
        ] satisfies MenuEntry[])
      : []),
    ...providers.map((row): MenuEntry => ({
      kind: "item",
      id: agentKind(row.provider),
      label: row.provider.label,
      mark: MARKS[providerMark(row.provider)],
      checked: chosen === agentKind(row.provider),
      ...(row.below_floor ? { hint: m.agent_picker_update() } : {}),
    })),
  ]);
</script>

{#snippet zephiumMark()}<Character size={15} />{/snippet}
{#snippet anthropic()}<ProviderMark provider="anthropic" size={15} />{/snippet}
{#snippet openAi()}<ProviderMark provider="open_ai" size={15} />{/snippet}
{#snippet google()}<ProviderMark provider="google" size={15} />{/snippet}
{#snippet compatible()}<ProviderMark provider="compatible" size={15} />{/snippet}
{#snippet trigger()}
  <span class="mark"
    >{#if current}<ProviderMark
        provider={providerMark(current.provider)}
        size={15}
      />{:else}<Character size={15} />{/if}</span
  ><span class="name">{name}</span><span class="chevron"
    ><Icon icon={ArrowDown01Icon} size={12} strokeWidth={2} /></span
  >
{/snippet}

{#await loadMenu() then { default: Menu }}<Menu
    label={m.agent_picker_label({ name })}
    {entries}
    {trigger}
    triggerClass="agent-picker"
    side="top"
    onopenchange={(open) => {
      if (open) void load();
    }}
    onselect={(id) => onchoose(id as SessionAgent)}
  />{/await}

<style>
  :global(.agent-picker) {
    display: flex;
    flex: none;
    align-items: center;
    gap: 7px;
    block-size: 28px;
    padding-inline: 8px 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-label-secondary);
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  :global(.agent-picker:hover),
  :global(.agent-picker[data-state="open"]) {
    background: var(--color-fill);
  }

  :global(.agent-picker:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  .mark {
    display: grid;
    place-items: center;
  }

  .name {
    overflow: hidden;
    max-inline-size: 140px;
    font-size: var(--text-label);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    display: grid;
    padding-inline-start: 1px;
    place-items: center;
    color: var(--color-faint);
  }

  @media (prefers-reduced-motion: reduce) {
    :global(.agent-picker) {
      transition: none;
    }
  }
</style>
