import type { SpaceLookInputV1 } from "$shared/ipc/bindings";

/** A new space wears nothing: no icon, no hue, the window's own theme. */
export const FRESH_LOOK: SpaceLookInputV1 = { icon: null, color: 0, theme: null };
