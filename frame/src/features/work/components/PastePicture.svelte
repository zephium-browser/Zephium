<script lang="ts">
  import { onMount } from "svelte";
  import { holdChromeModal } from "$domain/surface";
  import { loadNotePicture } from "$features/notes";
  import { IMAGE_BYTES } from "$shared/lib/note-picture";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";

  let {
    file,
    busy,
    here,
    create,
    place,
    onclose,
  }: {
    file: File;
    busy: boolean;
    here: () => boolean;
    create: (source: object, markdown: string) => Promise<string | null>;
    place: (id: string) => Promise<boolean>;
    onclose: () => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let picture = $state("");
  let saved = $state<string | null>(null);
  let writing = $state(false);
  let error = $state<"image" | "save" | "place" | null>(null);
  const draft = { markdown: "" };
  let mounted = false;
  const current = () => mounted && dialog.open && here();

  onMount(() => {
    const sheet = dialog;
    const dismiss = onclose;
    sheet.addEventListener("close", dismiss);
    sheet.showModal();
    mounted = true;
    const release = holdChromeModal();
    void loadNotePicture()
      .then(({ readPicture }) => readPicture(file, IMAGE_BYTES, current))
      .then((src) => {
        if (!current()) return;
        if (src?.startsWith("data:image/png;base64,")) picture = src;
        else error = "image";
      })
      .catch(() => {
        if (current()) error = "image";
      });
    return () => {
      mounted = false;
      sheet.removeEventListener("close", dismiss);
      sheet.close();
      release();
    };
  });

  async function add() {
    if (!picture || busy || writing || !current()) return;
    writing = true;
    error = null;
    try {
      // The note and its card are separate writes. A second attempt can use the receipt.
      draft.markdown ||= `# ${m.note_image()}\n\n![](${picture})\n`;
      const id = saved ?? (await create(draft, draft.markdown));
      if (!current()) return;
      if (!id) {
        error = "save";
        return;
      }
      saved = id;
      const placed = await place(id);
      if (!current()) return;
      if (placed) dialog.close();
      else error = "place";
    } catch {
      if (current()) error = saved ? "place" : "save";
    } finally {
      writing = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-label={m.work_paste_picture()}>
  <p>{m.work_paste_picture()}</p>
  {#if picture}
    <img src={picture} alt={m.note_image()} />
  {:else if !error}
    <span role="status">{m.surface_loading()}</span>
  {/if}
  {#if error}
    <p role="alert">
      {error === "image"
        ? m.note_image_paste_failed()
        : error === "save"
          ? m.work_note_failed()
          : m.work_picture_saved()}
    </p>
  {/if}
  <footer>
    <Button onclick={() => dialog.close()}
      >{writing || error ? m.panel_close() : m.action_cancel()}</Button
    >
    {#if picture}
      <Button variant="primary" pending={writing} disabled={busy} onclick={add}
        >{saved ? m.work_tool_attach() : m.work_save_note()}</Button
      >
    {/if}
  </footer>
</dialog>

<style>
  dialog {
    box-sizing: border-box;
    inline-size: min(360px, calc(100vw - 32px));
    max-block-size: calc(100vh - 32px);
    margin: auto;
    padding: 20px;
    overflow: auto;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-card);
    color: var(--color-text);
    background: var(--color-raised);
    box-shadow: var(--shadow-overlay);
    font-size: var(--text-body);
    line-height: 1.5;
  }

  p {
    margin: 0 0 12px;
  }

  img {
    display: block;
    max-inline-size: 100%;
    max-block-size: min(36vh, 220px);
    margin: 12px auto;
    border-radius: var(--radius-control);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-block-start: 16px;
  }
</style>
