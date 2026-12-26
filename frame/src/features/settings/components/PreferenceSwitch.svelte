<script lang="ts">
  import { preferences, type PreferenceKey } from "$domain/preferences";
  import { fields, type FieldId } from "../lib/catalog";
  import SettingsRow from "./PreferenceRow.svelte";
  import Switch from "$shared/ui/Switch";

  /** `id` names the row (labels, search); `preference` is what it changes. */
  let {
    id,
    preference,
    description,
    disabled = false,
  }: {
    id: FieldId;
    preference: PreferenceKey;
    description?: string;
    disabled?: boolean;
  } = $props();
  let field = $derived(fields[id]);
</script>

<SettingsRow {id} {preference} {description}
  ><Switch
    label={field.label()}
    labelHidden
    checked={preferences.value(preference) === "true"}
    disabled={disabled || preferences.saving()}
    onchange={(value) => void preferences.set(preference, String(value))}
  /></SettingsRow
>
