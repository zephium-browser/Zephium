<script lang="ts">
  import { shortcutPrefix, emptyShortcutBackspace } from "$shared/lib/search-shortcuts";
  import * as attention from "$session/attention.svelte";
  import * as m from "$shared/i18n/messages";
  import {
    Alert02Icon,
    ArrowDown01Icon,
    ArrowUp01Icon,
    Cancel01Icon,
    Search01Icon,
  } from "@hugeicons/core-free-icons";
  import { settle } from "$domain/operations";
  import { extensions } from "$domain/extensions";
  import { webext } from "$domain/webext";
  import { tabs } from "$domain/tabs";
  import { surface } from "$domain/surface";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { commands, type AddressCompletion } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import CaptureControl from "$shared/ui/CaptureControl";
  import { preferences } from "$domain/preferences";
  import * as find from "../lib/find.svelte";
  import { flushSync, untrack, type Snippet } from "svelte";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import { isComposing } from "$shared/lib/keyboard";
  import {
    addressSecurity,
    editingAddress,
    restingAddress,
    type SitePage,
  } from "../lib/address-model";
  import {
    createCompletionGate,
    isAcceptRight,
    isForwardInsertion,
    shouldRequestCompletion,
  } from "../lib/autocomplete";

  let {
    compact = false,
    sidebarVisible = true,
    storeAction = true,
    trailing,
  }: {
    compact?: boolean;
    sidebarVisible?: boolean;
    /** Render the non-compact store install row beneath the field. Off in the
     *  top bar, where the page's own header carries the store action. */
    storeAction?: boolean;
    /** Controls that act on the page, at the far end of the field. Told which
     *  page it is, or null where there is no site to describe. */
    trailing?: Snippet<[SitePage | null]>;
  } = $props();

  let input: HTMLInputElement;
  let findInput: HTMLInputElement | undefined = $state();
  let finding = $derived(find.isOpen());
  let findCount = $derived.by(() => {
    const matches = find.count();
    if (matches === null) return "";
    if (matches === 0) return m.find_none();
    const at = find.position();
    return at === null ? String(matches) : m.find_position({ at, of: matches });
  });

  // Whichever field is mounted takes focus when find asks for it, including
  // the one that appears when a compact sidebar opens for the search.
  $effect(() => {
    if (find.focusRequested() === 0 || !finding || !findInput) return;
    untrack(() => {
      findInput?.focus();
      findInput?.select();
    });
  });
  let form: HTMLFormElement;
  let editing = $state(false);
  let pending = $state(false);
  let failed = $state(false);
  // What hangs from the field (its tray) is as wide as the field.
  let fieldWidth = $state(0);
  // Measured width of whatever rides the field's trailing edge (star, tray),
  // so the resting address stays centred on the field itself.
  let trailingWidth = $state(0);
  let composing = false;
  let draft = $state("");
  // Inline completion: `suggestion` is the validated answer for the current
  // draft; `ghostSuffix` is what the mirror draws ahead of the caret.
  let suggestion = $state.raw<AddressCompletion | null>(null);
  let ghostScroll = $state(0);
  const completionGate = createCompletionGate();
  let autocompleteEnabled = $derived(preferences.value("search.autocomplete") !== "false");
  let ghostSuffix = $derived(
    editing && autocompleteEnabled && !compact && !finding && suggestion ? suggestion.suffix : "",
  );
  let activeShortcut = $derived(
    editing ? (shortcutPrefix(draft, preferences.searchShortcuts())?.shortcut ?? null) : null,
  );
  let activeUrl = $derived(tabs.activeTab()?.url ?? "");
  // A failure that fills the pane (a refused or unopened page) names its own
  // address; the page behind it, if any, is not what the person sees. The
  // pane shows it on the same terms as the shell's failedPane.
  let failedUrl = $derived.by(() => {
    const tab = tabs.activeTab();
    const failure = tab?.failure;
    if (!tab || !failure) return null;
    const fills =
      failure.covers_page || (!tab.loading && (!tab.url || tab.availability?.state === "sleeping"));
    return fills ? failure.url : null;
  });
  let activeContent = $derived(tabs.activeTab()?.content ?? "web");
  // The page in front using the camera or microphone says so where its
  // address is, as well as on its tab.
  let activeCapture = $derived(tabs.activeTab()?.capture ?? null);
  // Only a store page actually in front, never one behind Settings or another
  // browser page, offers to install.
  let listedId = $derived(
    webext.isAvailable() && surface.currentPage() === null
      ? extensions.chromeStoreListingId(activeUrl)
      : null,
  );
  let listedInstalled = $derived(listedId === null ? null : webext.named(listedId));
  let removing = $state(false);
  $effect(() => {
    void listedId;
    removing = false;
  });
  $effect(() => {
    if (compact || listedInstalled === null || !webext.isRemovalAsked(listedInstalled.id)) return;
    removing = true;
    webext.settleRemovalAsk();
  });
  // Asked from the store's own page, the question waits in the field; a
  // hidden column comes out with it.
  $effect(() => {
    if (removing) return attention.hold();
  });
  $effect(() => {
    if (webext.error() !== null && webext.review() === null) attention.pulse(4000);
  });
  let placeholder = $derived(
    activeContent === "extension_owned"
      ? "Extension page — enter an address to open a new tab"
      : m.ui_enter_an_address(),
  );
  let zoom = $derived(tabs.activeTab()?.zoom ?? null);
  let standardZoom = $derived(Number(preferences.value("zoom.default")));
  let authoritativeValue = $derived(restingAddress(failedUrl ?? activeUrl));
  let value = $derived(editing ? draft : authoritativeValue);
  let security = $derived(
    failedUrl === null
      ? addressSecurity(activeUrl, tabs.activeTab()?.certificate_exception === true)
      : "none",
  );
  // A web page in front has a site to describe. A new tab, an internal page
  // and a page behind Settings have none.
  let sitePage = $derived<SitePage | null>(
    activeContent === "web" && security !== "none" && surface.currentPage() === null
      ? {
          url: activeUrl,
          security,
          warning:
            security === "untrusted"
              ? m.address_certificate_exception()
              : security === "insecure"
                ? m.address_insecure()
                : null,
          capture: activeCapture,
          privateWindow: tabs.profile()?.kind === "incognito",
          zoom,
          standardZoom,
        }
      : null,
  );

  /** ⌘L edits a page's address in the launcher, which has room for what a
   *  sidebar-wide field cannot show; a click edits it here. False where
   *  there is no page to edit and the field takes the typing. */
  function editInLauncher(): boolean {
    const tab = tabs.activeTab();
    const url = failedUrl ?? tab?.url;
    if (!tab || !url || (tab.content ?? "web") !== "web") return false;
    // Work has no page in front, so there the launcher opens empty.
    if (surface.currentPage() === "work") void commands.runCommand("launcher.toggle");
    else void commands.launcherEdit(tab.id, url);
    return true;
  }

  function focusAddress() {
    input.focus();
    input.select();
  }

  let pendingFocus = $state.raw<{ tab: string | null; cancel: () => void } | null>(null);
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.id !== "url.focus" || input === undefined) return;
    if (untrack(editInLauncher)) return;
    if (untrack(() => compact)) {
      void commands.runCommand("launcher.toggle");
      return;
    }
    if (untrack(() => sidebarVisible)) {
      focusAddress();
      return;
    }
    const release = attention.hold();
    const cancel = () => {
      clearTimeout(timeout);
      window.removeEventListener("blur", cancel);
      pendingFocus = null;
      release();
    };
    const timeout = setTimeout(cancel, 1500);
    window.addEventListener("blur", cancel);
    pendingFocus = { tab: untrack(tabs.activeId), cancel };
    return cancel;
  });
  $effect(() => {
    const request = pendingFocus;
    if (!request) return;
    if (request.tab !== tabs.activeId()) request.cancel();
    else if (sidebarVisible) {
      focusAddress();
      request.cancel();
    }
  });

  function clearSuggestion() {
    completionGate.cancel();
    suggestion = null;
  }

  async function requestCompletion(query: string) {
    if (compact || !autocompleteEnabled || !shouldRequestCompletion(query)) {
      clearSuggestion();
      return;
    }
    const ticket = completionGate.begin(query);
    // The previous suffix belonged to the previous prefix; drop it before
    // awaiting so the ghost can never show a mixed string while typing on.
    suggestion = null;
    try {
      const reply = await commands.addressComplete(ticket.id, query);
      if (!editing) return;
      if (reply.status !== "ok") {
        if (completionGate.isCurrent(ticket)) suggestion = null;
        return;
      }
      const accepted = completionGate.accept(ticket, draft, reply.data);
      // Undefined means a newer keystroke, blur or dismissal retired this
      // ticket; a late answer for "in" can never overwrite "insta".
      if (accepted === undefined) return;
      if (accepted && input && input.value === query) {
        suggestion = accepted;
        ghostScroll = input.scrollLeft;
      } else {
        suggestion = null;
      }
    } catch {
      if (completionGate.isCurrent(ticket)) suggestion = null;
    }
  }

  function acceptSuggestion() {
    const accepted = suggestion;
    if (!accepted) return;
    const next = accepted.completion_text;
    clearSuggestion();
    draft = next;
    flushSync();
    input.value = next;
    input.setSelectionRange(next.length, next.length);
    ghostScroll = input.scrollLeft;
  }

  function submitSuggestion() {
    const accepted = suggestion;
    if (!accepted || pending) return;
    const target = accepted.target;
    clearSuggestion();
    void navigate(target, true);
  }

  async function navigate(submitted: string, blurOnSuccess = false) {
    if (composing || pending || !submitted.trim()) return;
    const id = tabs.activeId();
    const profile = tabs.profile()?.id;
    const opensNewTab = activeContent !== "web";
    pending = true;
    failed = false;
    try {
      const result = await settle(
        id === null
          ? commands.browserOpenUrl(submitted, false)
          : commands.tabsNavigate(id, submitted),
      );
      if (tabs.profile()?.id !== profile) return;
      if (id !== null && tabs.activeId() !== id) {
        if (opensNewTab && result.outcome !== "failed" && result.outcome !== "rejected")
          input.blur();
        return;
      }
      if (result.outcome === "failed" || result.outcome === "rejected") failed = true;
      else if (blurOnSuccess || value === submitted) input.blur();
    } catch {
      if (tabs.activeId() === id) failed = true;
    } finally {
      pending = false;
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const submitted = value;
    clearSuggestion();
    await navigate(submitted);
  }

  function handleInput(event: Event) {
    const target = event.currentTarget;
    if (!(target instanceof HTMLInputElement)) return;
    failed = false;
    const previous = draft;
    const next = target.value;
    const inputType = event instanceof InputEvent ? event.inputType : "";
    const composingNow = composing || (event instanceof InputEvent && event.isComposing);
    draft = next;
    ghostScroll = target.scrollLeft;
    if (composingNow || finding) {
      clearSuggestion();
      return;
    }
    const committedComposition =
      inputType === "insertCompositionText" &&
      next.length > previous.length &&
      target.selectionStart === next.length &&
      target.selectionEnd === next.length;
    if (
      isForwardInsertion(inputType, previous, next, target.selectionStart, target.selectionEnd) ||
      committedComposition
    ) {
      void requestCompletion(next);
    } else {
      // Backspace, Delete, Cut, Undo, paste and any non-forward edit retire the
      // suggestion; no loop can re-fill what the user just removed.
      clearSuggestion();
    }
  }

  function handleCompositionStart() {
    composing = true;
    clearSuggestion();
  }

  function handleCompositionEnd() {
    composing = false;
    if (!input || finding || compact) return;
    draft = input.value;
    if (input.selectionStart === input.value.length && input.selectionEnd === input.value.length) {
      void requestCompletion(input.value);
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (isComposing(event)) return;
    const active = suggestion !== null && ghostSuffix !== "";
    if (event.key === "Backspace" || event.key === "Delete") clearSuggestion();
    if (active) {
      if (event.key === "Enter") {
        event.preventDefault();
        if (event.shiftKey) {
          const literal = draft;
          clearSuggestion();
          void navigate(literal);
        } else {
          submitSuggestion();
        }
        return;
      }
      if (
        event.key === "Tab" &&
        !event.shiftKey &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        acceptSuggestion();
        return;
      }
      if (isAcceptRight(event.key, event, input.selectionStart, input.selectionEnd, draft.length)) {
        event.preventDefault();
        acceptSuggestion();
        return;
      }
      if (event.key === "Escape") {
        // First Escape dismisses the suggestion and keeps editing; a second
        // Escape reaches the existing revert/blur below.
        event.preventDefault();
        clearSuggestion();
        return;
      }
    }
    if (
      event.key === "ArrowLeft" ||
      event.key === "Home" ||
      event.key === "ArrowRight" ||
      event.key === "ArrowUp" ||
      event.key === "ArrowDown"
    ) {
      clearSuggestion();
    }
    if (
      event.key === "Backspace" &&
      !composing &&
      !event.isComposing &&
      event.keyCode !== 229 &&
      emptyShortcutBackspace(draft, preferences.searchShortcuts()) !== null
    ) {
      event.preventDefault();
      draft = "";
      clearSuggestion();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      failed = false;
      input.blur();
    }
  }

  function beginEditing() {
    // Keep the resting chrome quiet while preserving the complete location
    // when the user explicitly enters edit mode.
    const from = textStart();
    clearSuggestion();
    ghostScroll = 0;
    draft = editingAddress(failedUrl ?? activeUrl) || value;
    editing = true;
    flushSync();
    input.select();
    slide(from);
  }

  function endEditing() {
    const from = textStart();
    clearSuggestion();
    ghostScroll = 0;
    editing = false;
    flushSync();
    slide(from);
  }

  // Turning the setting off removes any visible suggestion at once.
  $effect(() => {
    if (!autocompleteEnabled) clearSuggestion();
  });

  let ruler: CanvasRenderingContext2D | null = null;

  /** Where the text visibly begins inside the input, in its current shape. */
  function textStart(): number {
    const style = getComputedStyle(input);
    ruler ??= document.createElement("canvas").getContext("2d");
    if (!ruler) return 0;
    ruler.font = style.font;
    const text = input.value || input.placeholder;
    const width = ruler.measureText(text).width;
    const start = Number.parseFloat(style.paddingInlineStart) || 0;
    const end = Number.parseFloat(style.paddingInlineEnd) || 0;
    const room = input.clientWidth - start - end;
    return style.textAlign === "center" ? start + Math.max(0, (room - width) / 2) : start;
  }

  // Entering and leaving the field is one line of text moving between its
  // resting place, centred, and its working place at the start. The text is
  // swapped at the same moment — the host for the whole address — so it
  // travels half-lit and brightens as it lands. Transform only; the clip
  // around the input keeps it inside the field while it moves.
  function slide(from: number) {
    const offset = from - textStart();
    if (Math.abs(offset) < 1 || reducedMotion()) return;
    input.animate(
      [
        { transform: `translateX(${offset}px)`, opacity: 0.5 },
        { transform: "none", opacity: 1 },
      ],
      { duration: duration("slow"), easing: easing("emphasized") },
    );
  }

  // Editing ends wherever attention goes next: a press anywhere else in the
  // chrome, or the page itself taking focus away from the chrome entirely.
  $effect(() => {
    if (!editing) return;
    const press = (event: PointerEvent) => {
      if (!(event.target instanceof Node) || !form.contains(event.target)) input.blur();
    };
    const away = () => input.blur();
    window.addEventListener("pointerdown", press, true);
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("pointerdown", press, true);
      window.removeEventListener("blur", away);
    };
  });

  let pageRequest = $derived(tabs.activeTab()?.page_request ?? null);
  let pageRequestSerial = $derived(tabs.activeTab()?.page_request_serial ?? 0);
  // In the top bar the field sits in a 44px row with the tabs right below:
  // the download question is asked from a centred card instead (see
  // DownloadRequestOverlay), never spilled over the tab row.
  let inlineRequest = $derived(
    pageRequest !== null &&
      !(pageRequest.kind === "download" && preferences.value("ui.tab-layout") === "horizontal"),
  );

  // What appears only on demand is fetched the first time it is wanted, not
  // at startup; a failed fetch is tried again at the next request.
  let RequestCard = $state.raw<typeof import("./PageRequestCard.svelte").default | null>(null);
  $effect(() => {
    if (pageRequest && RequestCard === null)
      void import("./PageRequestCard.svelte").then(
        (module) => (RequestCard = module.default),
        () => {},
      );
  });
</script>

<!--
  The input stays mounted in both shapes. Rust's synchronous presentation
  barrier commits and verifies the authoritative host through this exact
  element before revealing page content, so unmounting it at rail width would
  reject every presentation and leave page content permanently concealed. In
  compact mode it is present and correct but unpainted, and the launcher is the
  visible way to reach it.
-->
<form bind:this={form} class="shrink-0" class:pb-2={!compact} onsubmit={submit} role="search">
  <!--
    A refused navigation rings the field, following the shared Field
    convention. The message is announced rather than drawn: a block of text
    appearing under the address bar would push the whole chrome down.
  -->
  <div
    data-shortcut={activeShortcut?.id}
    class:sr-only={compact}
    class:flex={!compact}
    bind:clientWidth={fieldWidth}
    style:--address-width={fieldWidth ? `${fieldWidth}px` : undefined}
    style:--address-centering={compact ? "20px" : `${Math.max(0, trailingWidth - 6)}px`}
    class:shadow-[inset_0_0_0_1px_var(--color-danger)]={failed}
    class="address-field h-[34px] items-center gap-2 rounded-row bg-address ps-2.5 pe-1 shadow-[var(--shadow-tile)] transition-[background-color,box-shadow] duration-[var(--motion-fast)] ease-[var(--ease-out)] [--address-centering:20px] focus-within:bg-address-hover focus-within:shadow-[var(--shadow-field-focus)] hover:bg-address-hover"
  >
    {#if !compact && activeCapture && !editing}
      <CaptureControl
        site={activeUrl}
        capture={activeCapture}
        onOpen={(x, y) => {
          const id = tabs.activeId();
          if (id !== null) tabs.openMediaMenu(id, x, y);
        }}
      />
    {/if}

    <!--
      Resting, the text centres on the field rather than on the input. The
      trailing tray takes 26px and the field's own gutters differ by 6px, so
      the input's centre sits 10px left of the field's; padding twice that on
      the leading edge puts it back. Editing drops the padding and returns to
      the start, where a long URL has to begin.
    -->
    <span class="address-clip">
      <span class="address-edit" class:address-edit-finding={finding}>
        <!-- Stays mounted and correct while find borrows the field: native
             verifies the page's address through it before showing the page.
             At rest a host too long to fit loses its start, not its end, so
             the site that owns it stays visible: right-to-left only clips. -->
        <input
          bind:this={input}
          class:sr-only={finding}
          tabindex={finding ? -1 : undefined}
          aria-hidden={finding || undefined}
          data-zephium-address
          type="text"
          aria-label={activeShortcut
            ? m.search_shortcut_label({ name: activeShortcut.name })
            : m.ui_address_and_search()}
          autocomplete="off"
          autocapitalize="off"
          enterkeyhint="go"
          {placeholder}
          spellcheck="false"
          {value}
          oninput={handleInput}
          oncompositionstart={handleCompositionStart}
          oncompositionend={handleCompositionEnd}
          onkeydown={handleKeydown}
          onpointerdown={() => clearSuggestion()}
          onscroll={(event) => (ghostScroll = event.currentTarget.scrollLeft)}
          aria-invalid={failed || undefined}
          aria-describedby={failed ? "address-error" : undefined}
          onfocus={beginEditing}
          onblur={endEditing}
          style:text-align={editing ? "start" : "center"}
          style:direction={editing ? null : "rtl"}
          style:padding-left={editing ? "0" : "var(--address-centering)"}
          class="address-input min-w-0 flex-1 bg-transparent text-[13.5px] text-ellipsis text-label-secondary outline-none placeholder:text-faint focus:text-text"
        />
        {#if ghostSuffix}
          <!-- Ghost mirror: identical metrics to the input above, translated
               by its horizontal scroll so the suffix sits exactly after the
               caret. Pointer events pass through; the clip keeps it inside
               the address area and never over the trailing tray. -->
          <span
            class="address-ghost"
            aria-hidden="true"
            data-address-ghost
            style:transform={`translateX(${-ghostScroll}px)`}
          >
            <span class="address-ghost-prefix">{draft}</span><span class="address-ghost-suffix"
              >{ghostSuffix}</span
            >
          </span>
        {/if}
      </span>
      {#if finding}
        <span class="find-glyph" aria-hidden="true"><Icon icon={Search01Icon} size={14} /></span>
        <input
          bind:this={findInput}
          type="search"
          class="find-input"
          aria-label={m.find_placeholder()}
          placeholder={m.find_placeholder()}
          autocomplete="off"
          spellcheck="false"
          enterkeyhint="search"
          value={find.text()}
          oninput={(event) => {
            const field = event.currentTarget;
            find.setText(field.value);
            if (field.value !== find.text()) field.value = find.text();
          }}
          onkeydown={(event) => {
            if (isComposing(event)) return;
            if (event.key === "Enter") {
              event.preventDefault();
              find.step(!event.shiftKey, tabs.activeId());
            } else if (event.key === "Escape") {
              event.preventDefault();
              find.hide();
            }
          }}
        />
      {/if}
    </span>

    {#if finding}
      <span class="find-count" role="status" aria-live="polite">{findCount}</span>
      {#if find.failed()}
        <span class="find-count" role="alert">{m.find_step_failed()}</span>
      {/if}
      <IconButton
        icon={ArrowUp01Icon}
        label={m.find_previous()}
        size={14}
        buttonSize={24}
        disabled={!find.count()}
        onclick={() => find.step(false, tabs.activeId())}
      />
      <IconButton
        icon={ArrowDown01Icon}
        label={m.find_next()}
        size={14}
        buttonSize={24}
        disabled={!find.count()}
        onclick={() => find.step(true, tabs.activeId())}
      />
      <IconButton
        icon={Cancel01Icon}
        label={m.find_done()}
        size={14}
        buttonSize={24}
        onclick={() => find.hide()}
      />
    {:else if !compact}
      {#if trailing}<span class="address-trailing" bind:clientWidth={trailingWidth}
          >{@render trailing(sitePage)}</span
        >{/if}
    {/if}
  </div>
  {#if !compact && storeAction && listedInstalled}
    {#if removing}
      <div
        class="store-remove"
        role="group"
        aria-label={m.webext_remove_confirm({ name: listedInstalled.name })}
      >
        <span>{m.webext_remove_confirm({ name: listedInstalled.name })}</span>
        <Button size="compact" variant="secondary" onclick={() => (removing = false)}
          >{m.webext_keep()}</Button
        >
        <Button
          size="compact"
          variant="danger"
          onclick={() => {
            removing = false;
            if (listedInstalled) void webext.uninstall(listedInstalled.id);
          }}>{m.webext_remove()}</Button
        >
      </div>
    {:else}
      <Button
        variant="secondary"
        size="compact"
        class="mt-2 w-full"
        onclick={() => (removing = true)}>{m.webext_store_remove()}</Button
      >
    {/if}
  {:else if !compact && storeAction && listedId !== null}
    <Button
      variant="primary"
      size="compact"
      class="mt-2 w-full"
      pending={webext.isInstalling()}
      data-extension-store-install
      title="Install this extension in Zephium"
      onclick={() => {
        const id = tabs.activeId();
        if (id !== null) void webext.prepare(id);
      }}
    >
      {webext.isPreparing()
        ? "Preparing…"
        : webext.isInstalling()
          ? m.webext_store_installing()
          : m.webext_store_install()}
    </Button>
    {#if webext.error() !== null && webext.review() === null}
      <p class="mt-1 text-[11px] leading-4 text-danger" role="alert">{webext.error()}</p>
    {/if}
  {/if}
  {#if failed}<p id="address-error" role="alert" class="sr-only">{m.browser_nav_failed()}</p>{/if}
  {#if pageRequest && compact}
    <p class="popup-notice" role="status" title={m.page_request_waiting()}>
      <Icon icon={Alert02Icon} size={14} />
    </p>
  {:else if pageRequest && inlineRequest && RequestCard}
    {#key `${tabs.activeId()}:${pageRequestSerial}:${JSON.stringify(pageRequest)}`}
      <RequestCard tab={tabs.activeId()!} serial={pageRequestSerial} request={pageRequest} />
    {/key}
  {/if}
</form>

<style>
  .store-remove {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-block-start: 8px;
    color: var(--color-label-secondary);
    font-size: 11px;
    line-height: 14px;
  }

  .store-remove > span {
    flex: 1;
    min-inline-size: 0;
  }

  .popup-notice {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    margin: 8px 0 0;
    color: var(--color-label-secondary);
    font-size: 11px;
  }

  .find-glyph {
    display: grid;
    place-items: center;
    flex: none;
    margin-inline-end: 6px;
    color: var(--color-faint);
  }

  .find-input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 13.5px;
    outline: none;
    user-select: text;
  }

  .find-input::placeholder {
    color: var(--color-faint);
  }

  .find-input::-webkit-search-cancel-button {
    display: none;
  }

  .find-count {
    flex: none;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--color-faint);
    white-space: nowrap;
  }

  /* The input's travel is clipped here rather than by the field, whose tray
     opens a panel below it that must not be cut off. */
  .address-clip {
    display: flex;
    flex: 1;
    min-width: 0;
    align-self: stretch;
    overflow: clip;
  }

  .address-edit {
    position: relative;
    display: flex;
    flex: 1;
    min-width: 0;
    align-self: stretch;
    overflow: clip;
  }

  .address-trailing {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  /* Find borrows the field: the wrapper stops taking space so the search
     input and glyph lay out exactly as before while the address input stays
     mounted but visually hidden. */
  .address-edit-finding {
    display: contents;
  }

  /* Both the field and its ghost mirror share one explicit font contract so
     the suffix can never drift at any DPI or text scale. */
  .address-input {
    font-family: inherit;
    font-size: 13.5px;
    font-style: inherit;
    font-weight: inherit;
    letter-spacing: inherit;
    line-height: normal;
  }

  .address-ghost {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    overflow: hidden;
    pointer-events: none;
    user-select: none;
    white-space: pre;
    font-family: inherit;
    font-size: 13.5px;
    font-style: inherit;
    font-weight: inherit;
    letter-spacing: inherit;
    line-height: normal;
    color: var(--color-faint);
    will-change: transform;
  }

  .address-ghost-prefix {
    visibility: hidden;
  }

  .address-ghost-suffix {
    color: var(--color-faint);
  }
</style>
