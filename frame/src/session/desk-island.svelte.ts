/**
 * The desk's island at the window's foot. At rest it holds the desk's tools;
 * the voice island or a working agent's live state takes its place while
 * they speak, and the tools come back when they let go. Voice outranks an
 * agent, and the latest claim of a kind wins.
 */
import type { Snippet } from "svelte";

export type IslandTenant = {
  kind: "voice" | "agent";
  /** What the island shows instead of its tools. */
  content: Snippet;
  /** Read out once as the island changes hands. */
  label: string;
};

const RANK: Record<IslandTenant["kind"], number> = { voice: 2, agent: 1 };

let claims = $state.raw<readonly { tenant: IslandTenant; serial: number }[]>([]);
let serial = 0;

export const deskIsland = {
  /** Who holds the island now, if anyone: the tools are shown otherwise. */
  get tenant(): IslandTenant | null {
    let best: { tenant: IslandTenant; serial: number } | null = null;
    for (const claim of claims)
      if (
        !best ||
        RANK[claim.tenant.kind] > RANK[best.tenant.kind] ||
        (RANK[claim.tenant.kind] === RANK[best.tenant.kind] && claim.serial > best.serial)
      )
        best = claim;
    return best?.tenant ?? null;
  },
  /** Takes the island; the returned release gives it back and is safe to call twice. */
  take(tenant: IslandTenant): () => void {
    const own = ++serial;
    claims = [...claims, { tenant, serial: own }];
    return () => {
      claims = claims.filter((claim) => claim.serial !== own);
    };
  },
};
