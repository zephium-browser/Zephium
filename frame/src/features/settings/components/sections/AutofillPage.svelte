<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import {
    commands,
    type AutofillVaultView,
    type SavedCardView,
    type SavedLoginView,
  } from "$shared/ipc/bindings";
  import { preferences } from "$domain/preferences";
  import { tabs } from "$domain/tabs";
  import Badge from "$shared/ui/Badge";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Switch from "$shared/ui/Switch";

  let vault = $state<AutofillVaultView | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Saved Passwords search, reveal, and add/edit form
  let loginSearch = $state("");
  let revealedId = $state<string | null>(null);
  let revealedPassword = $state<string | null>(null);
  let showLoginForm = $state(false);
  let editingLoginId = $state<string | null>(null);
  let loginOrigin = $state("");
  let loginUsername = $state("");
  let loginPassword = $state("");

  // Payment Cards add/edit form (ZERO CVV input or storage!)
  let showCardForm = $state(false);
  let editingCardId = $state<string | null>(null);
  let cardNickname = $state("");
  let cardholderName = $state("");
  let cardPan = $state("");
  let cardExpMonth = $state("");
  let cardExpYear = $state("");

  let activeSpaceId = $derived(tabs.activeSpace()?.id ?? null);
  let activeSpaceName = $derived(vault?.space_name ?? tabs.activeSpace()?.name ?? "Current Space");
  let savePasswordsPref = $derived(preferences.value("autofill.save-passwords") !== "false");
  let saveCardsPref = $derived(preferences.value("autofill.save-cards") !== "false");
  let saveFormsPref = $derived(preferences.value("autofill.save-forms") !== "false");

  let filteredLogins = $derived.by(() => {
    const items = vault?.logins ?? [];
    const q = loginSearch.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (item) =>
        item.host.toLowerCase().includes(q) ||
        item.origin.toLowerCase().includes(q) ||
        item.username.toLowerCase().includes(q),
    );
  });

  function clearNoticeLater(message: string) {
    notice = message;
    setTimeout(() => {
      if (notice === message) notice = null;
    }, 3000);
  }

  async function refresh() {
    loading = true;
    error = null;
    revealedId = null;
    revealedPassword = null;
    try {
      vault = await commands.autofillVaultList(activeSpaceId);
    } catch {
      error = "Could not load Autofill vault.";
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  $effect(() => {
    void activeSpaceId;
    void refresh();
  });

  function startAddLogin() {
    editingLoginId = null;
    loginOrigin = "";
    loginUsername = "";
    loginPassword = "";
    showLoginForm = true;
    error = null;
  }

  function startEditLogin(item: SavedLoginView) {
    editingLoginId = item.id;
    loginOrigin = item.origin;
    loginUsername = item.username;
    loginPassword = "";
    showLoginForm = true;
    error = null;
  }

  async function submitLogin(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = null;
    try {
      const res = await commands.autofillLoginSave({
        id: editingLoginId,
        space_id: activeSpaceId,
        origin: loginOrigin.trim(),
        username: loginUsername.trim(),
        password: loginPassword,
      });
      if (!res.ok) {
        error = res.error ?? "Could not save login.";
        return;
      }
      loginPassword = "";
      showLoginForm = false;
      await refresh();
      clearNoticeLater("Password saved.");
    } finally {
      busy = false;
    }
  }

  async function toggleReveal(id: string) {
    if (revealedId === id) {
      revealedId = null;
      revealedPassword = null;
      return;
    }
    const plain = await commands.autofillLoginReveal(id, activeSpaceId);
    if (plain !== null) {
      revealedId = id;
      revealedPassword = plain;
    }
  }

  async function copyUsername(username: string) {
    try {
      await navigator.clipboard.writeText(username);
      clearNoticeLater("Username copied to clipboard.");
    } catch {
      error = "Could not copy username.";
    }
  }

  async function copyPassword(id: string) {
    const plain = await commands.autofillLoginReveal(id, activeSpaceId);
    if (plain === null) {
      error = "Could not decrypt password.";
      return;
    }
    try {
      await navigator.clipboard.writeText(plain);
      clearNoticeLater("Password copied to clipboard.");
    } catch {
      error = "Could not copy password.";
    }
  }

  async function deleteLogin(id: string) {
    if (busy) return;
    busy = true;
    try {
      await commands.autofillLoginDelete(id, activeSpaceId);
      await refresh();
    } finally {
      busy = false;
    }
  }

  function startAddCard() {
    editingCardId = null;
    cardNickname = "";
    cardholderName = "";
    cardPan = "";
    cardExpMonth = "";
    cardExpYear = "";
    showCardForm = true;
    error = null;
  }

  function startEditCard(card: SavedCardView) {
    editingCardId = card.id;
    cardNickname = card.nickname;
    cardholderName = card.cardholder_name;
    cardPan = "";
    cardExpMonth = String(card.exp_month).padStart(2, "0");
    cardExpYear = String(card.exp_year);
    showCardForm = true;
    error = null;
  }

  async function submitCard(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = null;
    try {
      const month = Number.parseInt(cardExpMonth.trim(), 10) || 0;
      const year = Number.parseInt(cardExpYear.trim(), 10) || 0;
      const res = await commands.autofillCardSave({
        id: editingCardId,
        space_id: activeSpaceId,
        nickname: cardNickname.trim(),
        cardholder_name: cardholderName.trim(),
        pan: cardPan.trim().length > 0 ? cardPan.trim() : null,
        exp_month: month,
        exp_year: year,
      });
      if (!res.ok) {
        error = res.error ?? "Could not save payment card.";
        return;
      }
      cardPan = "";
      showCardForm = false;
      await refresh();
      clearNoticeLater("Payment card saved.");
    } finally {
      busy = false;
    }
  }

  async function deleteCard(id: string) {
    if (busy) return;
    busy = true;
    try {
      await commands.autofillCardDelete(id, activeSpaceId);
      await refresh();
    } finally {
      busy = false;
    }
  }

  async function deleteFormEntry(id: string) {
    await commands.autofillFormEntryDelete(id, activeSpaceId);
    await refresh();
  }

  async function clearAllFormEntries() {
    if (busy) return;
    busy = true;
    try {
      await commands.autofillFormEntriesClear(activeSpaceId);
      await refresh();
      clearNoticeLater("Saved form answers cleared.");
    } finally {
      busy = false;
    }
  }

  async function removeNeverSave(origin: string, category: string) {
    await commands.autofillNeverSaveRemove(origin, category, activeSpaceId);
    await refresh();
  }

  function brandLabel(brand: string): string {
    switch (brand) {
      case "visa":
        return "Visa";
      case "mastercard":
        return "Mastercard";
      case "amex":
        return "Amex";
      case "discover":
        return "Discover";
      case "jcb":
        return "JCB";
      case "diners_club":
        return "Diners Club";
      case "unionpay":
        return "UnionPay";
      default:
        return "Card";
    }
  }
</script>

<div class="autofill-page" data-setting="autofill.root">
  <div class="vault-header">
    <div class="vault-scope">
      <Badge tone="accent" dot>Vault: {activeSpaceName}</Badge>
      <span class="vault-hint">Isolated to this Space · Encrypted with Windows DPAPI</span>
    </div>
    {#if notice}
      <p class="vault-notice" role="status">{notice}</p>
    {/if}
    {#if error}
      <p class="vault-error" role="alert">{error}</p>
    {/if}
  </div>

  <SettingsGroup title={m.autofill_group_preferences()}>
    <SettingsRow
      settingId="autofill.save-passwords"
      title={m.autofill_pref_passwords()}
      description={m.autofill_pref_passwords_help()}
    >
      <Switch
        label={m.autofill_pref_passwords()}
        labelHidden
        checked={savePasswordsPref}
        onchange={(checked) => void preferences.set("autofill.save-passwords", String(checked))}
      />
    </SettingsRow>
    <SettingsRow
      settingId="autofill.save-cards"
      title={m.autofill_pref_cards()}
      description={m.autofill_pref_cards_help()}
    >
      <Switch
        label={m.autofill_pref_cards()}
        labelHidden
        checked={saveCardsPref}
        onchange={(checked) => void preferences.set("autofill.save-cards", String(checked))}
      />
    </SettingsRow>
    <SettingsRow
      settingId="autofill.save-forms"
      title={m.autofill_pref_forms()}
      description={m.autofill_pref_forms_help()}
    >
      <Switch
        label={m.autofill_pref_forms()}
        labelHidden
        checked={saveFormsPref}
        onchange={(checked) => void preferences.set("autofill.save-forms", String(checked))}
      />
    </SettingsRow>
  </SettingsGroup>

  <SettingsGroup title={m.autofill_group_passwords()}>
    <div class="group-toolbar">
      <Field
        label="Search passwords"
        labelHidden
        placeholder="Search by site or username…"
        bind:value={loginSearch}
      />
      <Button variant="secondary" disabled={loading || vault?.is_private} onclick={startAddLogin}>
        Add password
      </Button>
    </div>

    {#if showLoginForm}
      <form class="editor-card" onsubmit={(e) => void submitLogin(e)}>
        <div class="editor-grid">
          <Field
            label="Website (https://…)"
            placeholder="https://example.com"
            autocomplete="off"
            spellcheck={false}
            bind:value={loginOrigin}
          />
          <Field
            label="Username"
            placeholder="alice@example.com"
            autocomplete="off"
            spellcheck={false}
            bind:value={loginUsername}
          />
          <Field
            label="Password"
            type="password"
            autocomplete="new-password"
            bind:value={loginPassword}
          />
        </div>
        <div class="editor-actions">
          <Button type="submit" variant="primary" pending={busy}>Save</Button>
          <Button
            variant="ghost"
            onclick={() => {
              showLoginForm = false;
              loginPassword = "";
            }}>Cancel</Button
          >
        </div>
      </form>
    {/if}

    {#if filteredLogins.length === 0}
      <p class="empty-copy">{loading ? "Loading…" : "No saved passwords in this Space."}</p>
    {:else}
      <div class="vault-list">
        {#each filteredLogins as item (item.id)}
          <div class="vault-row">
            <div class="vault-row-main">
              <strong>{item.host}</strong>
              <span class="vault-meta">{item.username || "(no username)"}</span>
              {#if revealedId === item.id && revealedPassword !== null}
                <code class="revealed-secret">{revealedPassword}</code>
              {:else}
                <span class="masked-secret">••••••••••••</span>
              {/if}
            </div>
            <div class="vault-row-actions">
              <Button variant="ghost" size="compact" onclick={() => void toggleReveal(item.id)}>
                {revealedId === item.id ? "Hide" : "Reveal"}
              </Button>
              {#if item.username}
                <Button
                  variant="ghost"
                  size="compact"
                  onclick={() => void copyUsername(item.username)}
                >
                  Copy user
                </Button>
              {/if}
              <Button variant="ghost" size="compact" onclick={() => void copyPassword(item.id)}>
                Copy pass
              </Button>
              <Button variant="ghost" size="compact" onclick={() => startEditLogin(item)}>
                Edit
              </Button>
              <Button variant="danger" size="compact" onclick={() => void deleteLogin(item.id)}>
                Delete
              </Button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </SettingsGroup>

  <SettingsGroup title={m.autofill_group_cards()} description={m.autofill_cvv_notice()}>
    <div class="group-toolbar">
      <span class="cvv-banner">{m.autofill_cvv_notice()}</span>
      <Button variant="secondary" disabled={loading || vault?.is_private} onclick={startAddCard}>
        Add card
      </Button>
    </div>

    {#if showCardForm}
      <form class="editor-card" onsubmit={(e) => void submitCard(e)}>
        <div class="editor-grid">
          <Field
            label="Nickname (optional)"
            placeholder="Personal, Work…"
            maxlength={64}
            autocomplete="off"
            bind:value={cardNickname}
          />
          <Field
            label="Cardholder name"
            placeholder="Alice Example"
            autocomplete="off"
            bind:value={cardholderName}
          />
          <Field
            label={editingCardId ? "Card number (leave blank to keep)" : "Card number"}
            placeholder="4242 4242 4242 4242"
            inputmode="numeric"
            autocomplete="off"
            bind:value={cardPan}
          />
          <div class="expiry-pair">
            <Field label="Month (MM)" placeholder="12" maxlength={2} bind:value={cardExpMonth} />
            <Field label="Year (YYYY)" placeholder="2029" maxlength={4} bind:value={cardExpYear} />
          </div>
        </div>
        <p class="cvv-banner">{m.autofill_cvv_notice()}</p>
        <div class="editor-actions">
          <Button type="submit" variant="primary" pending={busy}>Save card</Button>
          <Button
            variant="ghost"
            onclick={() => {
              showCardForm = false;
              cardPan = "";
            }}>Cancel</Button
          >
        </div>
      </form>
    {/if}

    {#if (vault?.cards ?? []).length === 0}
      <p class="empty-copy">{loading ? "Loading…" : "No saved payment cards in this Space."}</p>
    {:else}
      <div class="vault-list">
        {#each vault?.cards ?? [] as card (card.id)}
          <div class="vault-row">
            <div class="vault-row-main">
              <strong>
                {brandLabel(card.brand)} •••• {card.last4}
                {#if card.nickname}
                  <span class="vault-meta"> · {card.nickname}</span>
                {/if}
              </strong>
              <span class="vault-meta">
                {#if card.cardholder_name}{card.cardholder_name} ·
                {/if}
                Exp {String(card.exp_month).padStart(2, "0")}/{String(card.exp_year).slice(-2)}
              </span>
            </div>
            <div class="vault-row-actions">
              <Button variant="ghost" size="compact" onclick={() => startEditCard(card)}>
                Edit
              </Button>
              <Button variant="danger" size="compact" onclick={() => void deleteCard(card.id)}>
                Delete
              </Button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </SettingsGroup>

  <SettingsGroup title={m.autofill_group_forms()}>
    <div class="group-toolbar">
      <span class="vault-meta">
        {(vault?.form_entries ?? []).length} saved answers in this Space
      </span>
      <Button
        variant="danger"
        disabled={busy || (vault?.form_entries ?? []).length === 0}
        onclick={() => void clearAllFormEntries()}
      >
        {m.autofill_clear_forms()}
      </Button>
    </div>

    {#if (vault?.form_entries ?? []).length === 0}
      <p class="empty-copy">{loading ? "Loading…" : "No saved form answers yet."}</p>
    {:else}
      <div class="vault-list">
        {#each vault?.form_entries ?? [] as entry (entry.id)}
          <div class="vault-row">
            <div class="vault-row-main">
              <strong>{entry.value}</strong>
              <span class="vault-meta">{entry.field_key}</span>
            </div>
            <div class="vault-row-actions">
              <Button
                variant="danger"
                size="compact"
                onclick={() => void deleteFormEntry(entry.id)}
              >
                Delete
              </Button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </SettingsGroup>

  {#if (vault?.never_save ?? []).length > 0}
    <SettingsGroup title={m.autofill_group_never()}>
      <div class="vault-list">
        {#each vault?.never_save ?? [] as item (`${item.origin}:${item.category}`)}
          <div class="vault-row">
            <div class="vault-row-main">
              <strong>{item.origin}</strong>
              <Badge>{item.category}</Badge>
            </div>
            <div class="vault-row-actions">
              <Button
                variant="ghost"
                size="compact"
                onclick={() => void removeNeverSave(item.origin, item.category)}
              >
                Remove
              </Button>
            </div>
          </div>
        {/each}
      </div>
    </SettingsGroup>
  {/if}
</div>

<style>
  .autofill-page {
    display: grid;
    gap: 16px;
  }

  .vault-header {
    display: grid;
    gap: 6px;
    padding: 12px 14px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
  }

  .vault-scope {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }

  .vault-hint,
  .vault-meta,
  .cvv-banner {
    margin: 0;
    font-size: var(--text-label);
    color: var(--color-muted);
  }

  .vault-notice {
    margin: 0;
    font-size: var(--text-label);
    color: var(--color-success);
  }

  .vault-error {
    margin: 0;
    font-size: var(--text-label);
    color: var(--color-danger);
  }

  .group-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
  }

  .editor-card {
    display: grid;
    gap: 10px;
    margin: 0 14px 12px;
    padding: 12px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .editor-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 10px;
  }

  .expiry-pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .empty-copy {
    margin: 0;
    padding: 10px 14px 14px;
    font-size: var(--text-label);
    color: var(--color-muted);
  }

  .vault-list {
    display: grid;
  }

  .vault-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    border-top: 1px solid var(--color-border);
  }

  .vault-row-main {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .vault-row-main strong {
    font-size: var(--text-body);
    font-weight: 500;
    color: var(--color-text);
  }

  .vault-row-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  .revealed-secret {
    font-family: var(--font-mono);
    font-size: var(--text-label);
    color: var(--color-text);
  }

  .masked-secret {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    color: var(--color-faint);
  }
</style>
