<script lang="ts">
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import { accountFoot, accountSession, creditsLeft, shortDate } from "$domain/account";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";

  /**
   * The account in the profile menu: who is signed in, their plan and how much
   * of it is spent, in one row that opens the Account tool. Signed out, it is
   * the way in. It is a menu item: the menu owns its keyboard travel.
   */
  let { onopen }: { onopen: () => void } = $props();

  const foot = accountFoot();
  const account = $derived(accountSession.account());
  const usage = $derived(foot.signedIn ? (account?.usage ?? null) : null);
  let broken = $state<string | null>(null);
  const photo = $derived(foot.avatar && foot.avatar !== broken ? foot.avatar : null);
  const who = $derived(foot.name ?? foot.email ?? "");
  const credits = $derived(usage ? creditsLeft(usage.remaining, usage.credit_units) : null);
  const renews = $derived(usage?.one_time ? null : shortDate(usage?.resets_at));
  const fill = $derived(Math.min(100, Math.max(0, foot.used ?? 0)));
  const reading = $derived.by(() => {
    if (!usage) return null;
    if (usage.free_paused) return m.account_panel_free_paused();
    if (credits !== null) return m.account_panel_credits_left({ amount: credits });
    if (foot.used === null) return null;
    return renews
      ? m.account_panel_card_used_renews({ percent: foot.used, date: renews })
      : m.account_panel_card_used({ percent: foot.used });
  });
  const label = $derived(
    !account
      ? m.account_menu()
      : foot.signedIn
        ? m.account_panel_card_label({ who, plan: foot.plan ?? m.account_panel_plan_free() })
        : m.account_panel_sign_in(),
  );
</script>

<button
  type="button"
  role="menuitem"
  class="ui-menu-item account-card"
  data-state={!account ? "unknown" : foot.signedIn ? "signed-in" : "signed-out"}
  aria-label={label}
  onclick={onopen}
>
  {#if !account}
    <!-- Not answered yet: the row keeps its final size, and says nothing. -->
    <span class="disc" aria-hidden="true"></span>
    <span class="lines" aria-hidden="true"
      ><span class="plate wide"></span><span class="plate"></span></span
    >
  {:else if foot.signedIn}
    <span class="disc" aria-hidden="true"
      >{#if photo}<img
          src={photo}
          alt=""
          draggable="false"
          onerror={() => (broken = photo)}
        />{:else}{foot.initials}{/if}</span
    >
    <span class="lines">
      <span class="head">
        <span class="who">{who}</span>
        <span class="plan">{foot.plan ?? m.account_panel_plan_free()}</span>
      </span>
      {#if reading !== null}<span class="usage" data-tone={foot.tone}>
          {#if foot.used !== null}<span class="meter" aria-hidden="true"
              ><span class="fill" style:--fill={fill / 100}></span></span
            >{/if}
          <span class="reading">{reading}</span>
        </span>{:else if foot.email && foot.name}<span class="reading">{foot.email}</span>{/if}
    </span>
  {:else}
    <span class="disc ghost" aria-hidden="true"></span>
    <span class="lines">
      <span class="who">{m.account_panel_sign_in()}</span>
      <span class="reading">{m.account_panel_signed_out_line()}</span>
    </span>
    <span class="chevron" aria-hidden="true"><Icon icon={ArrowRight01Icon} size={14} /></span>
  {/if}
</button>

<style>
  .account-card {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    min-block-size: 64px;
    padding-block: 8px;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    text-align: start;
  }

  .account-card:hover,
  .account-card:focus-visible {
    outline: none;
    background: var(--row-active);
  }

  .account-card:focus-visible {
    box-shadow: inset 0 0 0 2px var(--color-ring);
  }

  .account-card:active {
    background: var(--row-pressed);
  }

  /* Initials on the menu's own plate: the profiles carry the colour, and the
     account is the same in all of them. */
  .disc {
    display: grid;
    flex: none;
    inline-size: 28px;
    block-size: 28px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-active);
    color: var(--color-text);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.03em;
    place-items: center;
  }

  .disc img {
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }

  .disc.ghost {
    background: var(--color-fill);
  }

  .lines {
    display: grid;
    flex: 1;
    gap: 5px;
    min-inline-size: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
  }

  .who {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: -0.005em;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plan {
    flex: none;
    padding-inline: 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.02em;
    line-height: 16px;
  }

  .usage {
    display: grid;
    gap: 5px;
  }

  .meter {
    display: block;
    block-size: 4px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-track);
  }

  /* Drawn by scale, so the meter never lays anything out as it changes. */
  .fill {
    display: block;
    block-size: 100%;
    border-radius: inherit;
    background: color-mix(in srgb, var(--color-text) 70%, transparent);
    transform: scaleX(var(--fill));
    transform-origin: left center;
  }

  .fill:dir(rtl) {
    transform-origin: right center;
  }

  .usage[data-tone="high"] .fill {
    background: var(--color-warning);
  }

  .usage[data-tone="full"] .fill {
    background: var(--color-danger);
  }

  .reading {
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    line-height: 14px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    display: grid;
    flex: none;
    color: var(--color-faint);
    place-items: center;
  }

  .chevron:dir(rtl) {
    scale: -1 1;
  }

  .plate {
    display: block;
    inline-size: 40%;
    block-size: 10px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .plate.wide {
    inline-size: 64%;
  }

  @media (forced-colors: active) {
    .meter {
      border: 1px solid CanvasText;
    }

    .fill {
      background: Highlight;
    }
  }
</style>
