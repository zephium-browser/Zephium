import { keymap } from "$domain/keymap";
import { acceleratorKeys } from "$shared/lib/accelerator";
import { IS_MAC } from "$shared/platform";

/** A command's key as this platform writes it, or nothing when it has none. */
export function commandKeys(id: string): string | undefined {
  const accelerator = keymap.all().find((entry) => entry.id === id)?.accelerator;
  return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
}
