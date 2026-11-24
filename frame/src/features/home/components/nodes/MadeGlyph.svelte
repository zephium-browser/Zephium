<script lang="ts">
  import {
    Analytics01Icon,
    Calendar03Icon,
    CheckListIcon,
    File01Icon,
    Image01Icon,
    SourceCodeIcon,
    StarIcon,
    Table01Icon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import type { MadeKind } from "$domain/desk-agents";

  let { kind, size = 12 }: { kind: MadeKind; size?: number } = $props();
  const GLYPH = {
    document: File01Icon,
    table: Table01Icon,
    chart: Analytics01Icon,
    checklist: CheckListIcon,
    plan: Calendar03Icon,
    code: SourceCodeIcon,
    picks: StarIcon,
    media: Image01Icon,
  } as const;
</script>

<Icon icon={GLYPH[kind]} {size} />
