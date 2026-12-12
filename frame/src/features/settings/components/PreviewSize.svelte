<script lang="ts">
  import { preferences } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import { fields } from "../lib/catalog";

  const key = "tabs.preview-size";
  const field = fields[key];
  const pixels = /^[1-9][0-9]{0,3}$/;

  function dimensions(value: string) {
    const [width, height, extra] = value.split("x");
    return width && height && extra === undefined && pixels.test(width) && pixels.test(height)
      ? { width, height }
      : { width: "390", height: "844" };
  }

  let draft = $state<{ width: string; height: string } | null>(null);
  let saved = $derived(preferences.value(key));
  let size = $derived(draft ?? dimensions(saved));
  let validWidth = $derived(pixels.test(size.width));
  let validHeight = $derived(pixels.test(size.height));
  let value = $derived(`${size.width}x${size.height}`);
  let canSave = $derived(validWidth && validHeight && value !== saved && !preferences.saving());

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!canSave) return;
    const submitted = draft;
    await preferences.set(key, value);
    if (submitted === draft && !preferences.saveFailed() && saved === value) draft = null;
  }
</script>

<SettingsGroup title={field.label()} description={field.description()}>
  <form data-setting={key} onsubmit={save}>
    <Field
      label={m.pref_tabs_preview_width()}
      value={size.width}
      inputmode="numeric"
      autocomplete="off"
      maxlength={8}
      error={validWidth ? undefined : m.pref_tabs_preview_invalid()}
      oninput={(event) => (draft = { ...size, width: event.currentTarget.value })}
    />
    <Field
      label={m.pref_tabs_preview_height()}
      value={size.height}
      inputmode="numeric"
      autocomplete="off"
      maxlength={8}
      error={validHeight ? undefined : m.pref_tabs_preview_invalid()}
      oninput={(event) => (draft = { ...size, height: event.currentTarget.value })}
    />
    <Button type="submit" disabled={!canSave}>{m.search_save()}</Button>
  </form>
</SettingsGroup>

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 12px;
    padding: 14px 18px;
  }

  form :global(.ui-field) {
    flex: 1 1 100px;
  }
</style>
