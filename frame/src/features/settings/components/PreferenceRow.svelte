<script lang="ts">
  import type { Snippet } from "svelte";
  import type { PreferenceKey } from "$domain/preferences";
  import SettingsRow from "$shared/ui/SettingsRow";
  import { fields, type FieldId } from "../lib/catalog";
  import PreferenceControl from "./PreferenceControl.svelte";

  let {
    id,
    preference,
    description,
    children,
  }: { id: FieldId; preference: PreferenceKey; description?: string; children: Snippet } = $props();
  let field = $derived(fields[id]);
</script>

<SettingsRow settingId={id} title={field.label()} description={description ?? field.description()}>
  <PreferenceControl {preference} label={field.label()}>{@render children()}</PreferenceControl>
</SettingsRow>
