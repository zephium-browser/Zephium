<script lang="ts">
  import { ArrowLeft02Icon, ZapIcon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import ListRow from "$shared/ui/ListRow";
  import TextArea from "$shared/ui/TextArea";
  import * as m from "$shared/i18n/messages";
  import { CATEGORIES, TEMPLATES, type Automation } from "../lib/templates";

  let {
    yours = [],
    onback,
    onbuild,
  }: {
    /** The person's automations; none until native keeps them. */
    yours?: readonly Automation[];
    onback: () => void;
    /** Hands the words to whatever builds automations; absent, the page says it is coming. */
    onbuild?: (words: string) => void;
  } = $props();

  let words = $state("");
  let said = $state(false);
  let field = $state<HTMLFormElement>();

  function build(event: SubmitEvent) {
    event.preventDefault();
    const text = words.trim();
    if (!text) return;
    if (onbuild) onbuild(text);
    else said = true;
  }

  function start(text: string) {
    words = text;
    said = false;
    field?.querySelector("textarea")?.focus();
  }

  function submitOnEnter(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    field?.requestSubmit();
  }
</script>

<section class="library-shell automations">
  <header class="internal-toolbar">
    <IconButton icon={ArrowLeft02Icon} label={m.settings_back()} onclick={onback} />
  </header>
  <div class="scroll">
    <div class="column">
      <h1>{m.left_automations()}</h1>
      <p class="lede">{m.automations_lede()}</p>

      <form class="ask" onsubmit={build} bind:this={field}>
        <TextArea
          label={m.automations_ask()}
          labelHidden
          placeholder={m.automations_ask()}
          rows={2}
          bind:value={words}
          oninput={() => (said = false)}
          onkeydown={submitOnEnter}
          maxlength={2000}
          hint={said ? m.automations_soon() : undefined}
        >
          {#snippet action()}<Button type="submit" variant="primary" disabled={!words.trim()}
              >{m.automations_build()}</Button
            >{/snippet}
        </TextArea>
      </form>

      <section class="yours" aria-labelledby="automations-yours">
        <h2 id="automations-yours">{m.automations_yours()}</h2>
        {#if yours.length}
          <ul>
            {#each yours as one (one.id)}<li>
                <ListRow label={one.title} description={one.schedule}>
                  {#snippet leading()}<Icon icon={ZapIcon} size={16} />{/snippet}
                  {#snippet trailing()}{#if one.needsYou}<span class="dot"></span>{/if}{/snippet}
                </ListRow>
              </li>{/each}
          </ul>
        {:else}<p class="none">{m.automations_none()}</p>{/if}
      </section>

      <section class="templates" aria-labelledby="automations-templates">
        <h2 id="automations-templates">{m.automations_templates()}</h2>
        <div class="categories">
          {#each CATEGORIES as category (category.id)}
            <section class="category" aria-labelledby={`automations-${category.id}`}>
              <h3 id={`automations-${category.id}`}>
                <Icon icon={category.icon} size={14} />{category.title()}
              </h3>
              <ul>
                {#each TEMPLATES.filter((one) => one.category === category.id) as one (one.id)}<li>
                    <ListRow
                      label={one.title()}
                      description={one.detail()}
                      onclick={() => start(one.detail())}
                    />
                  </li>{/each}
              </ul>
            </section>
          {/each}
        </div>
      </section>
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

  .none {
    margin: 0;
    padding: 10px 8px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .categories {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 12px;
  }

  .category {
    padding: 6px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
  }

  h3 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 6px 8px 4px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .dot {
    display: block;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
  }

  @media (forced-colors: active) {
    .dot {
      background: Highlight;
    }
  }
</style>
