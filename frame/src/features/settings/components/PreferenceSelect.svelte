<script lang="ts">
  import { preferences, type PreferenceKey } from "$domain/preferences";
  import { fields, type FieldId } from "../lib/catalog";
  import SettingsRow from "./PreferenceRow.svelte";
  import Select from "$shared/ui/Select";

  /** `id` names the row (labels, options, search); `preference` is what it
   *  changes. The catalog's option values are the preference's own values. */
  let {
    id,
    preference,
    disabled = false,
  }: { id: FieldId; preference: PreferenceKey; disabled?: boolean } = $props();
  let field = $derived(fields[id]);
  let options = $derived(
    "options" in field
      ? field.options.map((option) => ({ value: option.value, label: option.label() }))
      : [],
  );
</script>

<SettingsRow {id} {preference}
  ><Select
    label={field.label()}
    labelHidden
    value={preferences.value(preference)}
    disabled={disabled || preferences.saving()}
    {options}
    onchange={(value) => void preferences.set(preference, value)}
  /></SettingsRow
>
