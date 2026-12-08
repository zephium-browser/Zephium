<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { untrack } from "svelte";
  import { ArrowLeft02Icon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import ListRow from "$shared/ui/ListRow";
  import TextArea from "$shared/ui/TextArea";
  import type { AutomationDraft } from "$shared/ipc/bindings";
  import {
    AutomationsSession,
    automationDraft,
    watchable,
    watchProposal,
    type Automation,
    type AutomationProposal,
  } from "$domain/automations";
  import { automationWatch } from "$session/automation-watch.svelte";
  import { preferences } from "$domain/preferences";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import { CATEGORIES, TEMPLATES, proposalOf } from "../lib/templates";
  import { draftRefusalWords, refusalWords } from "../lib/words";
  import AutomationDetail from "./AutomationDetail.svelte";
  import AutomationRow from "./AutomationRow.svelte";
  import ReviewCard from "./ReviewCard.svelte";

  type Review = {
    mode: "new" | "edit";
    proposal: AutomationProposal;
    automation?: Automation;
  };

  let {
    profile = null,
    area = null,
    desks = [],
    desk = null,
    onback,
    onwaiting,
    onsettings,
    framed = false,
    panel = false,
  }: {
    /** The window's profile; null in a private window, where nothing runs. */
    profile?: string | null;
    area?: string | null;
    /** The area's desks an automation can run on. */
    desks?: readonly { id: string; label: string }[];
    /** The desk in front, chosen first. */
    desk?: string | null;
    onback: () => void;
    onwaiting?: () => void;
    /** Opens Settings → AI, where agents are turned on. */
    onsettings?: () => void;
    /** Inside the tool's frame, which names it and closes it. */
    framed?: boolean;
    /** At the panel's width: one narrow column. */
    panel?: boolean;
  } = $props();

  /** Automations are run by agents: with AI off there is nothing that could run one. */
  const agentsOff = $derived(!preferences.aiEnabled());

  let session = $state.raw<AutomationsSession | null>(null);
  $effect(() => {
    const owner = profile;
    const space = area;
    if (!owner || !space) return;
    return untrack(() => {
      const current = new AutomationsSession(owner, space);
      session = current;
      void current.start();
      return () => {
        current.dispose();
        if (session === current) session = null;
      };
    });
  });

  // Next runs and run times are told against a clock that moves while the page stands.
  let now = $state(new Date());
  $effect(() => {
    const timer = setInterval(() => (now = new Date()), 30_000);
    return () => clearInterval(timer);
  });

  let words = $state("");
  let drafting = $state(false);
  let askNote = $state<string | null>(null);
  let turnOnRefused = $state<string | null>(null);
  let review = $state.raw<Review | null>(null);
  let saving = $state(false);
  let refused = $state<string | null>(null);
  let opened = $state<string | null>(null);
  let field = $state<HTMLFormElement>();
  let list = $state<HTMLUListElement>();

  const shown = $derived(opened ? (session?.find(opened) ?? null) : null);
  const deskName = (id: string) => desks.find((one) => one.id === id)?.label ?? null;

  function propose(
    proposal: AutomationProposal,
    mode: Review["mode"] = "new",
    automation?: Automation,
  ) {
    refused = null;
    review = { mode, proposal, automation };
  }

  async function build(text: string, name?: string) {
    const space = area;
    if (!space || drafting) return;
    askNote = null;
    drafting = true;
    const drafted = await automationDraft(text, space, name);
    drafting = false;
    if (area !== space) return;
    if (typeof drafted === "string") askNote = draftRefusalWords(drafted);
    else propose(drafted);
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const text = words.trim();
    if (text) void build(text);
  }

  function submitOnEnter(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.shiftKey || isComposing(event)) return;
    event.preventDefault();
    field?.requestSubmit();
  }

  // "Watch this" from a map or a result arrives here as a review, never as a running watch.
  $effect(() => {
    if (!automationWatch.asked || !area) return;
    untrack(() => {
      const asked = automationWatch.take();
      const url = asked && watchable(asked.url);
      if (!asked || !url) return;
      opened = null;
      propose(watchProposal(url, asked.title, asked.instruction));
    });
  });

  async function confirm(draft: AutomationDraft) {
    const current = review;
    const owner = session;
    if (!current || !owner || saving) return;
    saving = true;
    refused = null;
    const fresh = current.mode === "new" || !current.automation;
    // A new automation is made off; Turn on is its own step, which grants it.
    const written =
      !fresh && current.automation
        ? await owner.update(current.automation, draft)
        : await owner.create({ ...draft, enabled: false });
    const turned =
      fresh && draft.enabled && written.ok && "automation" in written
        ? await owner.setEnabled(written.automation, true)
        : null;
    saving = false;
    if (review !== current) return;
    if (!written.ok) {
      refused = refusalWords(written.refusal);
      return;
    }
    review = null;
    words = "";
    turnOnRefused = turned && !turned.ok ? refusalWords(turned.refusal) : null;
    if ("automation" in written) opened = written.automation.id;
  }

  function edit(automation: Automation) {
    const { name, trigger, recipe, grants } = automation.draft;
    propose({ name, trigger, recipe, grants, summary: recipe.instruction }, "edit", automation);
  }

  function back() {
    if (review) review = null;
    else if (opened) opened = null;
    else onback();
  }

  function rowKeys(event: KeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...(list?.querySelectorAll<HTMLButtonElement>(":scope > li > button") ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLButtonElement);
    if (at === -1) return;
    event.preventDefault();
    const next = Math.min(rows.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1)));
    rows[next]?.focus();
  }

  function pageKeys(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || review || !opened) return;
    event.preventDefault();
    opened = null;
  }
</script>

<svelte:window onkeydown={pageKeys} />

<section
  class="library-shell automations"
  data-framed={framed || undefined}
  data-panel={panel || undefined}
>
  {#if !framed}<header class="internal-toolbar">
      <IconButton
        icon={ArrowLeft02Icon}
        label={opened || review ? m.automations_back_to_list() : m.settings_back()}
        onclick={back}
      />
    </header>{:else if opened || review}<header class="back-row">
      <Button size="compact" variant="ghost" onclick={back}
        ><Icon icon={ArrowLeft02Icon} size={14} />{m.left_automations()}</Button
      >
    </header>{/if}
  <div class="scroll">
    <div class="column">
      {#if !profile || !area}
        {#if !framed}<h1>{m.left_automations()}</h1>{/if}
        <p class="lede">{refusalWords("private")}</p>
      {:else if agentsOff && !shown}
        {#if !framed}<h1>{m.left_automations()}</h1>{/if}
        <div class="off">
          <p>{m.automations_agents_off()}</p>
          {#if onsettings}<Button variant="secondary" size="compact" onclick={onsettings}
              >{m.automations_turn_on_agents()}</Button
            >{/if}
        </div>
      {:else if review}
        <ReviewCard
          proposal={review.proposal}
          mode={review.mode}
          enabled={review.automation?.draft.enabled ?? true}
          {desks}
          {desk}
          busy={saving}
          refusal={refused}
          onconfirm={(draft) => void confirm(draft)}
          oncancel={() => (review = null)}
        />
      {:else if shown && session}
        <AutomationDetail
          {session}
          automation={shown}
          phase={session.state(shown)}
          desk={deskName(shown.draft.recipe.desk)}
          {now}
          onedit={() => edit(shown)}
          ondeleted={() => (opened = null)}
          {onwaiting}
          refusal={turnOnRefused}
        />
      {:else}
        {#if !framed}<h1>{m.left_automations()}</h1>
          <p class="lede">{m.automations_lede()}</p>{/if}

        <form class="ask" onsubmit={submit} bind:this={field}>
          <TextArea
            label={m.automations_ask()}
            labelHidden
            placeholder={panel ? m.automations_ask_short() : m.automations_ask_example()}
            rows={panel ? 1 : 2}
            bind:value={words}
            oninput={() => (askNote = null)}
            onkeydown={submitOnEnter}
            maxlength={2000}
          >
            {#snippet action()}<Button
                type="submit"
                variant="primary"
                size="compact"
                pending={drafting}
                disabled={!words.trim()}>{m.automations_build()}</Button
              >{/snippet}
          </TextArea>
          {#if askNote}<p class="note" role="status">{askNote}</p>{/if}
        </form>

        <section class="yours" aria-labelledby="automations-yours">
          <h2 id="automations-yours">{m.automations_yours()}</h2>
          {#if session?.items.length}
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <ul bind:this={list} onkeydown={rowKeys}>
              {#each session.items as one (one.id)}<li>
                  <AutomationRow
                    automation={one}
                    phase={session.state(one)}
                    last={session.latest(one.id)}
                    next={session.nextRun(one.id)}
                    {now}
                    onopen={() => {
                      turnOnRefused = null;
                      opened = one.id;
                    }}
                  />
                </li>{/each}
            </ul>
          {:else if session?.error}
            <p class="none">{refusalWords(session.error)}</p>
          {:else if session?.ready}
            <p class="none">{m.automations_none()}</p>
          {:else}
            <span class="loading" aria-hidden="true"><i></i><i></i></span>
          {/if}
        </section>

        {#if session?.items.length}<p class="where">
            {IS_MAC ? m.automations_where_mac() : m.automations_where_pc()}
          </p>{/if}

        <section class="templates" aria-labelledby="automations-templates">
          <h2 id="automations-templates">{m.automations_templates()}</h2>
          <div class="categories">
            {#each CATEGORIES as category (category.id)}
              <section class="category" aria-labelledby={`automations-${category.id}`}>
                <h3 id={`automations-${category.id}`}>
                  <Icon icon={category.icon} size={14} />{category.title()}
                </h3>
                <ul>
                  {#each TEMPLATES.filter((one) => one.category === category.id) as one (one.id)}<li
                    >
                      <ListRow
                        label={one.title()}
                        description={one.detail()}
                        onclick={() => propose(proposalOf(one))}
                      />
                    </li>{/each}
                </ul>
              </section>
            {/each}
          </div>
        </section>
      {/if}
    </div>
  </div>
</section>

<style>
  .automations {
    background: var(--color-page);
  }

  .scroll {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: 28px;
    max-inline-size: 760px;
    margin-inline: auto;
    padding: 24px clamp(16px, 4vw, 48px) 64px;
  }

  h1 {
    margin: 0 0 -20px;
    font-size: var(--text-title);
    font-weight: 600;
    letter-spacing: -0.015em;
  }

  .lede {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-body);
    text-wrap: pretty;
  }

  .ask {
    display: grid;
    gap: 8px;
  }

  .note {
    margin: 0;
    padding-inline: 2px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    text-wrap: pretty;
  }

  h2 {
    margin: 0 0 8px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .yours ul {
    padding: 4px;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-card);
  }

  .none {
    margin: 0;
    padding: 10px 8px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .loading {
    display: grid;
    gap: 6px;
  }

  .loading i {
    block-size: 40px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .categories {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 16px 20px;
  }

  .category {
    display: grid;
    align-content: start;
    gap: 2px;
  }

  .category ul {
    margin-inline: -8px;
  }

  .yours :global(.ui-list-row),
  .category :global(.ui-list-row) {
    color: var(--color-text);
  }

  .where {
    margin: -16px 0 0;
    padding-inline: 2px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .off {
    display: grid;
    justify-items: start;
    gap: 10px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .off p {
    margin: 0;
    text-wrap: pretty;
  }

  .back-row {
    display: flex;
    flex: none;
    padding: 0 10px 4px;
  }

  [data-framed].automations {
    background: transparent;
  }

  [data-framed] .column {
    padding-block-start: 4px;
  }

  [data-panel] .column {
    gap: 22px;
    padding: 2px 16px 32px;
  }

  [data-panel] .yours ul {
    margin-inline: -8px;
    padding: 0;
    background: transparent;
    box-shadow: none;
  }

  [data-panel] .categories {
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
  }

  h3 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 2px 0 4px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
  }
</style>
