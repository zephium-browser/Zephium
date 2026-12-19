<script lang="ts">
  import { tick, untrack } from "svelte";
  import { MediaLibrary } from "$domain/resources";
  import { commands } from "$shared/ipc/bindings";
  import { events } from "$shared/ipc/native-events";
  import { isComposing } from "$shared/lib/keyboard";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";
  import Icon from "$shared/ui/Icon";
  import { File01Icon, Image01Icon, Pdf01Icon, Upload01Icon } from "../lib/icons";
  import * as m from "$shared/i18n/messages";
  import PickZone from "./bar/PickZone.svelte";
  import "./bar/pick.css";
  let {
    profile,
    kind = "document",
    attachedIds = [],
    pending = false,
    scope,
    onattach,
  }: {
    profile: string;
    /** Which half of the library this palette shows. */
    kind?: "document" | "image";
    attachedIds?: readonly string[];
    pending?: boolean;
    scope?: () => object;
    onattach: (ids: string[]) => void;
  } = $props();
  const IMAGES = /\.(png|jpe?g|gif|webp|avif|heic|heif|svg|bmp|tiff?)$/iu;
  let lifetime = 0;
  const library = $derived.by(() => {
    void kind;
    scope?.();
    return new MediaLibrary(profile);
  });
  const extension = (title: string) =>
    title.match(/\.([a-z0-9]{1,5})$/iu)?.[1]?.toUpperCase() ?? "";
  const items = $derived(
    library.items.filter((item) => IMAGES.test(item.title) === (kind === "image")),
  );
  const showList = $derived(items.length > 0 || !!library.next || !!library.failure);
  let selected = $state<string[]>([]);
  let importing = $state(false);
  let failure = $state<string | null>(null);
  $effect(() => {
    const list = library;
    const current = lifetime;
    selected = [];
    failure = null;
    importing = false;
    untrack(() => void list.reload());
    const stop = events.resourceChanged.listen(({ payload }) => {
      if (current === lifetime && payload.profile === list.profile && payload.kind === "media")
        void list.reload();
    });
    return () => {
      lifetime++;
      list.dispose();
      void stop.then((unlisten) => unlisten());
    };
  });
  const eligible = $derived(
    selected.filter((id) => items.some((item) => item.id === id) && !attachedIds.includes(id)),
  );
  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
  }
  let picker: HTMLElement;
  async function loadPage(event: MouseEvent) {
    const source = library;
    const query = source.query;
    const refresh = source.failure === "refresh";
    const start = refresh ? 0 : items.length;
    const trigger = event.currentTarget;
    await (refresh ? source.reload() : source.more());
    // A keyboard user loses their place when the pager disappears or moves below new rows.
    if (event.detail !== 0) return;
    await tick();
    if (!picker?.isConnected || library !== source || source.query !== query || source.loading)
      return;
    if (document.activeElement !== trigger && document.activeElement !== document.body) return;
    const controls = picker.querySelectorAll<HTMLInputElement | HTMLButtonElement>(
      "li input, button",
    );
    Array.from(controls)
      .slice(start)
      .find((control) => !control.disabled)
      ?.focus();
  }
  async function importFile() {
    if (pending || importing) return;
    // The native dialog can outlive the picker that asked for the file.
    const current = lifetime;
    const origin = scope?.();
    const owner = profile;
    const active = () => current === lifetime && origin === scope?.() && owner === profile;
    importing = true;
    failure = null;
    try {
      const result = await commands.mediaImport(owner);
      if (!active()) return;
      if (result.status !== "ok") {
        failure = m.work_media_import_failed();
        return;
      }
      const outcome = result.data;
      if (outcome.kind === "imported") {
        await library.reload();
        if (active()) onattach([outcome.record.id]);
      } else if (outcome.kind === "refused") {
        failure =
          outcome.error === "capacity"
            ? m.work_media_import_too_large()
            : m.work_media_import_failed();
      }
    } catch {
      if (active()) failure = m.work_media_import_failed();
    } finally {
      if (active()) importing = false;
    }
  }
</script>

<section
  bind:this={picker}
  class="picker"
  aria-label={kind === "image" ? m.work_env_images() : m.work_env_documents()}
  aria-busy={pending || importing || library.loading}
>
  <Field
    type="search"
    label={m.resource_search()}
    labelHidden
    placeholder={m.resource_search()}
    maxlength={128}
    disabled={pending || importing}
    value={library.query}
    oninput={(event) => {
      selected = [];
      void library.search(event.currentTarget.value);
    }}
    onkeydown={(event) => {
      if (event.key === "Enter" && !isComposing(event)) event.preventDefault();
    }}
  />
  {#if showList}
    <ul>
      {#each items as item (item.id)}
        <li>
          <label class="row">
            <input
              type="checkbox"
              class="pick-check"
              checked={eligible.includes(item.id)}
              disabled={pending || importing || attachedIds.includes(item.id)}
              onchange={() => toggle(item.id)}
            />
            <span class="glyph"
              ><Icon
                icon={item.title.toLowerCase().endsWith(".pdf")
                  ? Pdf01Icon
                  : IMAGES.test(item.title)
                    ? Image01Icon
                    : File01Icon}
                size={15}
              /></span
            >
            <span class="identity">
              <strong>{item.title}</strong>
              <span class="where"
                >{attachedIds.includes(item.id)
                  ? m.work_media_added()
                  : extension(item.title)}</span
              >
            </span>
          </label>
        </li>
      {/each}
      {#if library.failure}
        <li class="more">
          <p role="alert">{m.resource_load_failed()}</p>
          <Button size="compact" disabled={pending || importing} onclick={loadPage}>
            {m.panel_retry()}
          </Button>
        </li>
      {:else if library.next}
        <li class="more">
          {#if library.full}
            <span role="status">{m.resource_refine_search()}</span>
          {:else}
            <Button
              size="compact"
              variant="ghost"
              pending={library.loading}
              disabled={pending || importing}
              onclick={loadPage}>{m.resource_more()}</Button
            >
          {/if}
        </li>
      {/if}
    </ul>
  {/if}
  {#if failure}<p role="alert">{failure}</p>{/if}
  {#if showList}
    <footer>
      <Button
        size="compact"
        variant="ghost"
        disabled={pending || importing}
        onclick={() => void importFile()}
        ><Icon icon={Upload01Icon} size={13} />{importing
          ? m.work_media_importing()
          : m.work_media_import()}</Button
      >
      {#if items.length}
        <Button
          size="compact"
          variant="primary"
          disabled={pending || importing || eligible.length === 0}
          onclick={() => onattach([...eligible])}
          >{m.work_media_add({ count: eligible.length })}</Button
        >
      {/if}
    </footer>
  {:else}
    <PickZone
      icon={kind === "image" ? Image01Icon : File01Icon}
      text={library.loading
        ? m.surface_loading()
        : library.query || library.items.length
          ? m.panel_no_results()
          : m.work_media_none()}
    >
      {#snippet action()}<Button
          size="compact"
          disabled={pending || importing}
          onclick={() => void importFile()}
          >{importing ? m.work_media_importing() : m.work_media_import()}</Button
        >{/snippet}
    </PickZone>
  {/if}
</section>

<style>
  .picker {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 12px;
    min-block-size: 0;
    min-inline-size: 0;
  }

  ul {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-block-size: 0;
    max-block-size: 244px;
    margin: 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }

  .more {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-block-size: 44px;
    padding: 4px 10px;
    border-radius: var(--radius-control);
    transition: background-color var(--motion-fast) var(--ease-smooth);
  }

  .row:hover {
    background: var(--row-active);
  }

  .glyph {
    display: grid;
    flex: none;
    inline-size: 28px;
    block-size: 28px;
    place-items: center;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .identity {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 1px;
    min-inline-size: 0;
  }

  .identity strong {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .where {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  p[role="alert"] {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-caption);
  }

  footer {
    display: flex;
    flex: none;
    justify-content: space-between;
    gap: 8px;
  }
</style>
