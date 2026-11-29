<script lang="ts">
  import { onMount } from "svelte";
  import { Alert02Icon } from "@hugeicons/core-free-icons";
  import {
    accountFoot,
    accountSession as session,
    creditsLeft,
    creditsTotal,
    planName,
    positive,
    shortDate,
  } from "$domain/account";
  import { commands } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { IS_WINDOWS } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import AccountSignIn from "./AccountSignIn.svelte";

  /**
   * The Account tool: who you are, your plan and what it has left, drawn as
   * the thing itself rather than a list of settings. Rust owns every value and
   * outcome; this shows its last answer and sends the person's intent.
   */
  onMount(() => {
    // Opening Account is the person asking: read the server now.
    void session.retain().then(() => session.refresh());
    return () => session.release();
  });

  const account = $derived(session.account());
  const foot = accountFoot();
  const busy = $derived(session.pending());
  const usage = $derived(account?.signed_in ? account.usage : null);
  const subscription = $derived(account?.signed_in ? account.subscription : null);
  const per = $derived(usage?.credit_units ?? null);
  const offline = $derived(!!account?.available && session.unavailable());

  // When the values shown were last answered, for the offline line.
  let answered = $state<number | null>(null);
  $effect(() => {
    if (account && !session.unavailable()) answered = Date.now();
  });
  const asOf = $derived(
    answered === null
      ? null
      : new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(answered),
  );

  let broken = $state<string | null>(null);
  const photo = $derived(foot.avatar && foot.avatar !== broken ? foot.avatar : null);
  const name = $derived(account?.name?.trim() || null);

  const paid = $derived(!!subscription?.plan);
  const plan = $derived(planName(account?.plan) ?? m.account_panel_plan_free());
  const status = $derived.by(() => {
    if (usage?.free_paused) return m.account_panel_free_paused();
    const until = shortDate(subscription?.paid_until);
    if (subscription?.cancel_at_period_end && until) return m.account_panel_ends({ date: until });
    if (subscription?.status === "active" && until) return m.account_panel_renews({ date: until });
    if (usage?.one_time) return m.account_panel_one_time();
    return null;
  });
  const canManage = $derived(paid && account?.billing === true);
  const canUpgrade = $derived(
    !paid &&
      account?.billing === true &&
      !account.billing_review &&
      account.offers.some((offer) => offer.kind === "plan"),
  );

  const percent = $derived(usage?.used_percent ?? null);
  const fill = $derived(Math.min(100, Math.max(0, percent ?? 0)));
  const left = $derived(usage ? creditsLeft(usage.remaining, per) : null);
  const resetsIn = $derived.by(() => {
    if (!usage?.resets_at || usage.one_time) return null;
    const at = new Date(usage.resets_at).getTime();
    if (!Number.isFinite(at)) return null;
    const days = Math.ceil((at - Date.now()) / 86_400_000);
    if (days < 0) return null;
    return days <= 1 ? m.account_panel_resets_tomorrow() : m.account_panel_resets_in({ days });
  });
  /** Only what the server states, and in credits only when it says what a credit is. */
  const rows = $derived.by(() => {
    if (!usage || !per) return [];
    const out: { label: string; value: string }[] = [];
    const used = creditsTotal(usage.allowance_used, per);
    const total = creditsLeft(usage.allowance_total, per);
    if (used !== null && total !== null)
      out.push({
        label: m.account_panel_allowance_used(),
        value: m.account_panel_of({ used, total }),
      });
    const bought = creditsLeft(usage.purchased_remaining, per);
    if (bought !== null && positive(usage.purchased_remaining))
      out.push({ label: m.account_panel_bought_left(), value: bought });
    const bonus = creditsLeft(usage.bonus_remaining, per);
    if (bonus !== null && positive(usage.bonus_remaining)) {
      const until = shortDate(usage.bonus_expires_at);
      out.push({
        label: until ? m.account_panel_bonus_until({ date: until }) : m.account_panel_bonus(),
        value: bonus,
      });
    }
    const today = creditsTotal(usage.spent_today, per);
    const limit = creditsLeft(usage.daily_limit, per);
    if (today !== null && limit !== null)
      out.push({
        label: m.account_panel_today(),
        value: m.account_panel_of({ used: today, total: limit }),
      });
    else if (today !== null && positive(usage.spent_today))
      out.push({ label: m.account_panel_today(), value: today });
    return out;
  });

  const server = $derived.by(() => {
    if (!account?.custom_server) return null;
    try {
      return new URL(account.server).host;
    } catch {
      return null;
    }
  });
  const notices = $derived([
    ...(account?.update_required
      ? [{ text: m.account_update_required(), tone: "warning" as const }]
      : []),
    ...(account?.signup_open === false ? [{ text: m.account_panel_signups_closed() }] : []),
  ]);

  const run = (id: string) => void commands.runCommand(id).catch(() => {});
</script>

{#snippet retry()}<Button size="compact" variant="ghost" onclick={() => void session.refresh()}
    >{m.panel_retry()}</Button
  >{/snippet}

<div class="account-panel" aria-busy={account === null || undefined}>
  {#if account === null && !session.unavailable()}
    <!-- Before the first answer: the blocks at their final heights, quiet. -->
    <div class="identity" aria-hidden="true">
      <span class="picture"></span>
      <span class="plates"><span class="plate wide"></span><span class="plate"></span></span>
    </div>
    <div class="placeholder block" aria-hidden="true"></div>
    <div class="placeholder tall block" aria-hidden="true"></div>
  {:else if account === null}
    <div class="state" role="status">
      <p>{m.account_panel_unreachable()}</p>
      {@render retry()}
    </div>
  {:else if !account.available}
    <div class="state" role="status"><p>{m.account_unavailable()}</p></div>
  {:else if !account.signed_in}
    <AccountSignIn look="panel" {notices} />
  {:else}
    {#if offline}<p class="offline" role="status">
        <span>{asOf ? m.account_panel_offline({ time: asOf }) : m.account_panel_unreachable()}</span
        >
        {@render retry()}
      </p>{/if}

    <section class="identity" aria-label={m.account_menu()}>
      <span class="picture"
        >{#if photo}<img
            src={photo}
            alt=""
            draggable="false"
            onerror={() => (broken = photo)}
          />{:else}{foot.initials}{/if}</span
      >
      <span class="names">
        <span class="name">{name ?? account.email}</span>
        {#if name && account.email}<span class="email">{account.email}</span>{/if}
        <button type="button" class="link" onclick={() => run("settings.account")}
          >{m.account_panel_edit()}</button
        >
      </span>
    </section>

    <section class="plan block" tabindex="-1" data-tool-focus aria-label={m.account_panel_plan()}>
      <div class="plan-text">
        <span class="plan-name">{plan}</span>
        {#if status}<span class="status">{status}</span>{/if}
      </div>
      {#if canManage}<Button
          size="compact"
          variant="secondary"
          pending={busy === "manage"}
          disabled={account.portal_open || (!!busy && busy !== "manage")}
          onclick={() => void session.manage()}
          >{account.portal_open
            ? m.account_panel_portal_waiting()
            : m.account_panel_manage()}</Button
        >{:else if canUpgrade}<Button
          size="compact"
          variant="primary"
          onclick={() => run("settings.account")}>{m.account_panel_upgrade()}</Button
        >{/if}
    </section>

    {#if usage}<section class="usage block" aria-label={m.account_panel_usage()}>
        <div class="figure">
          {#if percent !== null}<span class="big">{m.account_panel_percent({ percent })}</span
            >{:else if left !== null}<span class="big">{left}</span>{/if}
          <span class="caption"
            >{percent !== null
              ? m.account_panel_used()
              : left !== null
                ? m.account_panel_credits_word()
                : ""}</span
          >
          {#if resetsIn}<span class="resets">{resetsIn}</span>{/if}
        </div>
        {#if percent !== null}<span
            class="meter"
            data-tone={foot.tone}
            role="meter"
            aria-label={m.account_usage_meter()}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={fill}><span class="fill" style:--fill={fill / 100}></span></span
          >{/if}
        {#if rows.length > 0}<dl class="rows">
            {#each rows as row (row.label)}<div class="row">
                <dt>{row.label}</dt>
                <dd>{row.value}</dd>
              </div>{/each}
          </dl>{/if}
        {#if positive(usage.held)}<p class="quiet">{m.account_panel_held()}</p>{/if}
      </section>{/if}

    {#if foot.canTopUp}<Button
        class="buy"
        variant="secondary"
        disabled={account.checkout_open}
        onclick={() => run("settings.account")}
        >{account.checkout_open ? m.account_panel_checkout() : m.account_panel_buy()}</Button
      >{/if}

    {#if account.vault_fault || account.update_required || account.billing_review || account.unsettled.length > 0 || account.notice || server}<div
        class="notices"
      >
        {#if account.vault_fault}<p class="notice" role="alert">
            <Icon icon={Alert02Icon} size={14} /><span
              >{IS_WINDOWS ? m.account_vault_fault_windows() : m.account_vault_fault_mac()}</span
            >
            <Button
              size="compact"
              variant="ghost"
              pending={busy === "sign_out"}
              disabled={!!busy && busy !== "sign_out"}
              onclick={() => void session.signOut()}>{m.account_sign_in_again()}</Button
            >
          </p>{/if}
        {#if account.update_required}<p class="notice" data-tone="warning">
            <span>{m.account_panel_update()}</span>
            <Button size="compact" variant="ghost" onclick={() => run("settings.about")}
              >{m.account_panel_update_action()}</Button
            >
          </p>{/if}
        {#if account.billing_review}<p class="notice">{m.account_fault_billing_review()}</p>{/if}
        {#if account.unsettled.length > 0}<p class="notice">{m.account_panel_unsettled()}</p>{/if}
        {#if account.notice}<p
            class="notice"
            data-tone={account.notice.warning ? "warning" : undefined}
          >
            {account.notice.text}
          </p>{/if}
        {#if server}<p class="notice">{m.account_panel_custom_server({ server })}</p>{/if}
      </div>{/if}

    <footer>
      <button
        type="button"
        class="link"
        disabled={!!busy}
        aria-busy={busy === "sign_out" || undefined}
        onclick={() => void session.signOut()}>{m.account_sign_out()}</button
      >
    </footer>
  {/if}
</div>

<style>
  .account-panel {
    display: grid;
    align-content: start;
    gap: 12px;
    padding: 4px 16px 16px;
  }

  .identity {
    display: flex;
    align-items: center;
    gap: 12px;
    padding-block: 4px 6px;
  }

  .picture {
    display: grid;
    flex: none;
    inline-size: 48px;
    block-size: 48px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font-size: 17px;
    font-weight: 600;
    letter-spacing: 0.02em;
    place-items: center;
  }

  .picture img {
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }

  .names {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
    justify-items: start;
  }

  .name {
    max-inline-size: 100%;
    overflow: hidden;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.012em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .email {
    max-inline-size: 100%;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .link {
    padding: 0;
    border: 0;
    border-radius: var(--radius-swatch);
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .block {
    border-radius: var(--radius-card);
    background: var(--color-surface);
    outline: none;
  }

  .link:focus-visible,
  .block:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .link:disabled {
    color: var(--color-faint);
  }

  .link:hover:not(:disabled) {
    color: var(--color-text);
  }

  .placeholder {
    block-size: 72px;
  }

  .placeholder.tall {
    block-size: 132px;
  }

  .plan {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 14px 14px 16px;
  }

  .plan-text {
    display: grid;
    flex: 1;
    gap: 3px;
    min-inline-size: 0;
  }

  .plan-name {
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 22px;
  }

  .status {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .usage {
    display: grid;
    gap: 10px;
    padding: 14px 16px 16px;
  }

  .figure {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px;
  }

  .big {
    font-size: 22px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 26px;
  }

  .caption {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .resets {
    margin-inline-start: auto;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .meter {
    display: block;
    block-size: 8px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-track);
  }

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

  .meter[data-tone="high"] .fill {
    background: var(--color-warning);
  }

  .meter[data-tone="full"] .fill {
    background: var(--color-danger);
  }

  .rows {
    display: grid;
    gap: 6px;
    margin: 2px 0 0;
  }

  .row {
    display: flex;
    gap: 12px;
    justify-content: space-between;
    font-size: var(--text-label);
  }

  .row dt {
    color: var(--color-muted);
  }

  .row dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .quiet,
  .notice,
  .offline,
  .state p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .account-panel :global(.buy) {
    justify-self: stretch;
  }

  .notices {
    display: grid;
    gap: 8px;
  }

  .notice,
  .offline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }

  .notice :global(svg) {
    flex: none;
    color: var(--color-warning);
  }

  .notice > span {
    flex: 1;
    min-inline-size: 0;
  }

  .notice[data-tone="warning"] {
    color: var(--color-warning);
  }

  .offline {
    justify-content: space-between;
  }

  .state {
    display: grid;
    justify-items: center;
    gap: 10px;
    padding: 32px 8px;
    text-align: center;
  }

  footer {
    display: flex;
    justify-content: center;
    padding-block-start: 6px;
  }

  .plates {
    display: grid;
    flex: 1;
    gap: 8px;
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
    .block {
      border: 1px solid CanvasText;
    }

    .meter {
      border: 1px solid CanvasText;
    }

    .fill {
      background: Highlight;
    }
  }
</style>
