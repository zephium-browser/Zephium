<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import {
    Alert02Icon,
    Download01Icon,
    LinkSquare02Icon,
    LockIcon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type {
    OperationAdmission,
    PageRequestAnswer,
    PageRequestView,
  } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { settle } from "$domain/operations";
  import Icon from "$shared/ui/Icon";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";

  let { tab, serial, request }: { tab: string; serial: number; request: PageRequestView } =
    $props();
  let always = $state(false);
  let answering = $state(false);
  let failed = $state(false);
  let username = $state("");
  let password = $state("");
  let fields = $state<HTMLDivElement>();

  // Signing in: the site, or the proxy in front of it, asks for a username
  // and password. Only the host is shown; the server's own text never is.
  let auth = $derived(request.kind === "http_auth" ? request : null);
  $effect(() => {
    if (auth) fields?.querySelector("input")?.focus();
  });

  function signIn() {
    if (!auth || !username || answering) return;
    const credentials = { username, password };
    username = "";
    password = "";
    void applyAnswer(commands.tabsAnswerSignIn(tab, auth.request, credentials));
  }

  function cancelSignIn() {
    if (!auth || answering) return;
    password = "";
    void applyAnswer(commands.tabsAnswerSignIn(tab, auth.request, null));
  }

  // The card sits inside the address form, so Enter must not submit that.
  function signInKey(event: KeyboardEvent) {
    if (isComposing(event)) return;
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      signIn();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancelSignIn();
    }
  }

  // A link for another app, and a new tab the page could not open, wait here
  // under the field, in chrome the page cannot draw over, until answered.
  let app = $derived(request.kind === "external_app" ? request : null);
  // A hung page: the person may wait for it or reload it in a fresh view.
  let hung = $derived(request.kind === "unresponsive");
  let navigationRefused = $derived(request.kind === "navigation_refused" ? request : null);
  // A site that wants to save a file: asked once per site, or for a download
  // nobody clicked even where the site is allowed.
  let download = $derived(request.kind === "download" ? request : null);
  // AutoFill on a page that is not encrypted: a password filled there
  // crosses the network readable.
  let fill = $derived(request.kind === "insecure_autofill" ? request : null);
  let title = $derived(
    download
      ? download.allowed
        ? m.page_request_download_unclicked_title({ site: download.site })
        : m.page_request_download_title({ site: download.site })
      : fill
        ? m.page_request_autofill_insecure_title()
        : auth
          ? auth.proxy
            ? m.page_request_sign_in_proxy_title({ host: auth.host })
            : m.page_request_sign_in_title({ host: auth.host })
          : app
            ? app.app
              ? m.page_request_app_title({ app: app.app })
              : m.page_request_app_missing({ scheme: app.scheme })
            : hung
              ? m.page_request_unresponsive_title()
              : navigationRefused
                ? navigationRefused.embedded
                  ? m.page_request_embedded_refused_title()
                  : m.page_request_navigation_refused_title()
                : m.page_request_popup_title(),
  );
  let detail = $derived(
    download
      ? download.filename
      : fill
        ? m.page_request_autofill_insecure_detail({ host: fill.host })
        : app
          ? app.app
            ? app.site
              ? m.page_request_app_detail({ site: app.site })
              : m.page_request_app_detail_page()
            : null
          : hung
            ? m.page_request_unresponsive_detail()
            : navigationRefused
              ? navigationRefused.embedded
                ? m.page_request_embedded_refused_detail()
                : m.page_request_navigation_refused_detail()
              : request.kind === "popup" && request.host
                ? request.host
                : null,
  );
  let openable = $derived(
    app ? app.app !== null : request.kind === "popup" && request.host !== null,
  );
  // The site asking, when its profile can keep allowing its pop-ups.
  let popupSite = $derived(request.kind === "popup" ? request.site : null);

  // The answer names the request shown, so it never lands on a newer one.
  function answer(value: PageRequestAnswer) {
    if (answering) return;
    return applyAnswer(commands.tabsAnswerPageRequest(tab, serial, value));
  }

  async function applyAnswer(admission: Promise<OperationAdmission>) {
    answering = true;
    failed = false;
    const result = await settle(admission);
    answering = false;
    failed = result.outcome === "failed" || result.outcome === "rejected";
  }
</script>

<div class="page-request" role="alertdialog" aria-label={title} data-zephium-page-request>
  <div class="head">
    <Icon
      icon={auth ? LockIcon : app ? LinkSquare02Icon : download ? Download01Icon : Alert02Icon}
      size={14}
    />
    <div class="words">
      <p class="title">{title}</p>
      {#if detail}<p class="detail">{detail}</p>{/if}
    </div>
  </div>
  {#if auth}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {:else if auth.retry}
      <p class="notice" role="alert">{m.page_request_sign_in_retry()}</p>
    {/if}
    {#if auth.insecure}
      <p class="notice">{m.page_request_sign_in_insecure()}</p>
    {/if}
    <div class="fields" bind:this={fields}>
      <Field
        label={m.page_request_sign_in_username()}
        bind:value={username}
        autocomplete="off"
        autocapitalize="off"
        spellcheck={false}
        onkeydown={signInKey}
      />
      <Field
        label={m.page_request_sign_in_password()}
        type="password"
        bind:value={password}
        autocomplete="off"
        onkeydown={signInKey}
      />
    </div>
    <div class="actions">
      <Button size="compact" variant="ghost" disabled={answering} onclick={cancelSignIn}>
        {m.page_request_cancel()}
      </Button>
      <Button size="compact" variant="primary" disabled={answering || !username} onclick={signIn}>
        {m.page_request_sign_in_submit()}
      </Button>
    </div>
  {:else if download}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    {#if download.unclicked}
      <p class="notice">{m.page_request_download_unclicked()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {download.allowed ? m.page_request_cancel() : m.page_request_not_now()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {download.allowed ? m.page_request_download_once() : m.page_request_download_allow()}
      </Button>
    </div>
  {:else if fill}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {m.page_request_cancel()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {m.page_request_autofill_insecure_fill()}
      </Button>
    </div>
  {:else if hung}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {m.page_request_wait()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {m.navigation_error_reload()}
      </Button>
    </div>
  {:else}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    {#if app?.app && app.site}
      <label class="always">
        <input type="checkbox" bind:checked={always} />
        {m.page_request_app_always({ site: app.site })}
      </label>
    {:else if popupSite}
      <label class="always">
        <input type="checkbox" bind:checked={always} />
        {m.page_request_popup_always({ site: popupSite })}
      </label>
    {/if}
    <div class="actions">
      <Button
        size="compact"
        variant="ghost"
        onclick={() => answer(popupSite && always && !openable ? "always_allow" : "dismiss")}
      >
        {openable ? m.page_request_cancel() : m.page_request_dismiss()}
      </Button>
      {#if openable}
        <Button
          size="compact"
          variant="primary"
          onclick={() => answer((app || popupSite) && always ? "always_allow" : "allow")}
        >
          {m.page_request_open()}
        </Button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .page-request {
    display: grid;
    gap: 8px;
    margin-block-start: 8px;
    padding: 10px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: var(--color-text);
  }

  .head {
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }

  .head > :global(svg) {
    flex: none;
    margin-block-start: 2px;
    color: var(--color-muted);
  }

  .words {
    min-inline-size: 0;
  }

  .title {
    margin: 0;
    font-size: 12px;
    font-weight: 500;
    line-height: 16px;
    overflow-wrap: anywhere;
  }

  .detail {
    margin: 0;
    color: var(--color-muted);
    font-size: 11px;
    line-height: 14px;
    overflow-wrap: anywhere;
  }

  .notice {
    margin: 0;
    color: var(--color-danger);
    font-size: 11px;
    line-height: 14px;
  }

  .fields {
    display: grid;
    gap: 6px;
  }

  .always {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--color-muted);
    font-size: 11px;
    line-height: 14px;
  }

  .actions {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
  }
</style>
