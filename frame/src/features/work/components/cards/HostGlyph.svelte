<script module lang="ts">
  import { favicons } from "$domain/favicons";
  import type { SiteMark } from "$shared/ui/data/Artifact/site-marks";
  import { siteMark as markOf, siteOrigin as originOf } from "$features/objects";
  import { registrableSite } from "../../lib/run/site";
  export const siteMark = markOf;
  export const siteOrigin = originOf;
</script>

<script lang="ts">
  // The implementation file, not the Artifact module: a small lazy chunk that
  // draws one glyph must not pull the whole result renderer with it.
  import { getContext, onMount } from "svelte";
  import HostGlyph from "$shared/ui/data/Artifact/HostGlyph.svelte";
  import FavIcon from "$shared/ui/FavIcon";
  import type { IconRef } from "$shared/ipc/bindings";
  import { canvasProbe } from "../../lib/canvas-context";
  import { File01Icon } from "../../lib/icons";
  let {
    host = "",
    url = "",
    icon = null,
    file = false,
    size = 16,
    loading = false,
    initial: _initial = true,
  }: {
    host?: string;
    url?: string;
    /** A live tab's own reference, preferred over the cache lookup. */
    icon?: IconRef | null;
    file?: boolean;
    size?: number;
    /** The page is being read: the mark steps back under main's arc. */
    loading?: boolean;
    /** Kept for callers; without a mark nothing stands in, never a letter or a globe. */
    initial?: boolean;
  } = $props();
  const held = $derived(icon ? favicons.image(icon) : null);
  const mark = $derived<SiteMark | null>(
    file ? null : held ? { image: held, tone: favicons.tone(icon) } : siteMark(url || host),
  );
  // A site the cache does not hold is asked for once per canvas; the glyph stands meanwhile.
  const probe = getContext<((origin: string) => void) | undefined>(canvasProbe);
  onMount(() => {
    if (file || mark || !probe) return;
    const origin = siteOrigin(url || host);
    if (!origin) return;
    probe(origin);
    // aws.amazon.com may serve no icon of its own; amazon.com's then stands.
    const bare = new URL(origin).hostname.replace(/^www\./iu, "");
    const site = registrableSite(bare);
    if (site !== bare) probe(`https://${site}`);
  });
</script>

{#if mark || loading}<FavIcon
    image={mark?.image ?? null}
    tone={mark?.tone ?? "mid"}
    {size}
    {loading}
    fallback={file ? File01Icon : undefined}
  />{:else if file}<HostGlyph {host} {file} {size} />{/if}
