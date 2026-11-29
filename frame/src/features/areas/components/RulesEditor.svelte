<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Shield01Icon } from "@hugeicons/core-free-icons";
  import type { AgentModeRule, AreaV1_Serialize as Area } from "$shared/ipc/bindings";
  import type { AreasSession } from "$domain/areas";
  import Icon from "$shared/ui/Icon";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import Switch from "$shared/ui/Switch";
  import { untrack } from "svelte";
  import WriteNote from "./WriteNote.svelte";
  import type { AreaWrites } from "../lib/area-writes.svelte";
  import {
    AGENT_MODES,
    MAX_RULES_TEXT_BYTES,
    RULE_SWITCHES,
    ruleOn,
    rulesTextFits,
    textBytes,
    withRule,
    type RuleSwitch,
  } from "../lib/rules";
  import { MODE_WORDS } from "../lib/summaries";

  let {
    area,
    writes,
    session,
    agents,
  }: {
    area: Area | null;
    writes: AreaWrites | null;
    session: AreasSession | null;
    /** AI on: the switches about agents show; the plain words stay either way. */
    agents: boolean;
  } = $props();

  const LABELS: Record<RuleSwitch, () => string> = {
    start_on_ready: m.area_rule_start_on_ready,
    review_finished: m.area_rule_review_finished,
    open_pages: m.area_rule_open_pages,
    close_pages: m.area_rule_close_pages,
    start_helper_agents: m.area_rule_start_helper_agents,
  };
  const modes = AGENT_MODES.map((value) => ({ value, label: MODE_WORDS[value]() }));

  // The words are a draft until they land. While the person is not typing, the
  // draft follows what Rust holds, so a change made elsewhere shows here.
  const stored = $derived(area?.settings.rules.text ?? "");
  let draft = $state(untrack(() => area?.settings.rules.text ?? ""));
  let editing = $state(false);
  let typing: ReturnType<typeof setTimeout> | undefined;
  let mine = $state<string | null>(null);
  $effect(() => {
    const now = stored;
    if (!untrack(() => editing) && !untrack(() => writes?.saving("text"))) draft = now;
  });
  const fits = $derived(rulesTextFits(draft));
  const near = $derived(textBytes(draft) > MAX_RULES_TEXT_BYTES * 0.9);

  async function saveText() {
    clearTimeout(typing);
    typing = undefined;
    const text = draft;
    if (!writes || !area || text === stored || !rulesTextFits(text)) return;
    const state = await writes.write("text", (now) =>
      now.settings.rules.text === text ? null : [{ rules: { ...now.settings.rules, text } }],
    );
    // Changed elsewhere: what is there now shows, and the person's words wait to be put back.
    if (state.kind === "conflict") {
      mine = text;
      editing = false;
      draft = stored;
    } else if (state.kind === "applied") mine = null;
  }

  function type(text: string) {
    draft = text;
    editing = true;
    clearTimeout(typing);
    typing = setTimeout(() => void saveText(), 600);
  }

  function useMine() {
    if (mine === null) return;
    draft = mine;
    mine = null;
    void saveText();
  }

  // A switch shows the position asked for, marked as on its way, until Rust answers.
  let asked = $state<Partial<Record<RuleSwitch, boolean>>>({});
  let askedMode = $state<AgentModeRule | null>(null);
  async function flip(rule: RuleSwitch, on: boolean) {
    if (!writes) return;
    asked = { ...asked, [rule]: on };
    await writes.write(rule, (now) => [{ rules: withRule(now.settings.rules, rule, on) }]);
    // A later flip of the same switch is still on its way: it keeps its mark.
    if (writes.saving(rule)) return;
    const left = { ...asked };
    delete left[rule];
    asked = left;
  }

  async function pickMode(value: string) {
    const mode = AGENT_MODES.find((one) => one === value);
    if (!writes || !mode) return;
    askedMode = mode;
    await writes.write("mode", (now) => [{ rules: { ...now.settings.rules, agent_mode: mode } }]);
    if (!writes.saving("mode")) askedMode = null;
  }

  const switchOn = (rule: RuleSwitch) =>
    asked[rule] ?? (area ? ruleOn(area.settings.rules, rule) : false);
  const modeShown = $derived(askedMode ?? area?.settings.rules.agent_mode ?? "edits");
  const problem = $derived(
    agents
      ? (([...RULE_SWITCHES, "mode"] as const)
          .map((key) => writes?.state(key) ?? null)
          .find((state) => state && state.kind !== "saving" && state.kind !== "applied") ?? null)
      : null,
  );
</script>

<div class="view-body" aria-busy={!area || undefined}>
  {#if !area}
    <p class="quiet">{session?.error ? m.area_unavailable() : m.area_loading()}</p>
    {#if session?.error}<button type="button" class="link" onclick={() => void session.refresh()}
        >{m.area_try_again()}</button
      >{/if}
  {:else}
    <div class="block">
      <label class="block-head" for="area-rules-text">{m.area_rules_words()}</label>
      <textarea
        id="area-rules-text"
        class="words"
        data-view-focus
        value={draft}
        rows={4}
        placeholder={m.area_rules_placeholder()}
        aria-describedby="area-rules-help"
        aria-invalid={!fits || undefined}
        oninput={(event) => type(event.currentTarget.value)}
        onblur={() => {
          editing = false;
          void saveText();
        }}></textarea>
      <p id="area-rules-help" class="help" data-tone={fits ? undefined : "problem"}>
        {fits ? m.area_rules_words_help() : m.area_rules_too_long()}{#if near && fits}<span
            class="count">{textBytes(draft)} / {MAX_RULES_TEXT_BYTES}</span
          >{/if}
      </p>
      <WriteNote state={writes?.state("text") ?? null}
        >{#if mine !== null}<button type="button" onclick={useMine}>{m.area_use_mine()}</button
          >{/if}</WriteNote
      >
    </div>

    {#if agents}
      <div class="block">
        <p class="block-head">{m.area_rules_enforced()}</p>
        <div class="switches">
          {#each RULE_SWITCHES as rule (rule)}
            <div class="switch-row" aria-busy={writes?.saving(rule) || undefined}>
              <Switch
                label={LABELS[rule]()}
                checked={switchOn(rule)}
                disabled={!writes}
                onchange={(on) => void flip(rule, on)}
              />
            </div>
          {/each}
        </div>
        <div class="mode" aria-busy={writes?.saving("mode") || undefined}>
          <span class="mode-label" aria-hidden="true">{m.area_rule_mode()}</span>
          <SegmentedControl
            label={m.area_rule_mode()}
            options={modes}
            value={modeShown}
            size="compact"
            full
            onchange={(value) => void pickMode(value)}
          />
        </div>
        <WriteNote state={problem} />
        <p class="always">
          <Icon icon={Shield01Icon} size={13} strokeWidth={1.8} />
          <span>{m.area_rules_always()}</span>
        </p>
      </div>
    {/if}
  {/if}
</div>

<style>
  .view-body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 8px 12px 14px;
  }

  .block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .block-head,
  .mode-label {
    padding-inline: 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .words {
    min-block-size: 84px;
    max-block-size: 220px;
    padding: 8px 10px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--row-hover);
    box-shadow: var(--row-rim);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    line-height: 1.4;
    outline: none;
    resize: vertical;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
  }

  .words::placeholder {
    color: var(--color-faint);
  }

  .words:focus {
    background: var(--row-active);
    box-shadow: var(--shadow-field-focus);
  }

  .help {
    padding-inline: 2px;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .help[data-tone="problem"] {
    color: var(--color-danger);
  }

  .count {
    margin-inline-start: 4px;
    font-variant-numeric: tabular-nums;
  }

  .switches {
    display: flex;
    flex-direction: column;
  }

  .switch-row {
    padding-block: 5px;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .switch-row[aria-busy],
  .mode[aria-busy] {
    opacity: 0.6;
  }

  .mode {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-block-start: 8px;
  }

  .always {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    padding: 8px 2px 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .always :global(svg) {
    flex: none;
    margin-block-start: 1px;
  }

  .quiet {
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .link {
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    text-decoration: underline;
  }

  @media (prefers-reduced-motion: reduce) {
    .words,
    .switch-row {
      transition: none;
    }
  }
</style>
