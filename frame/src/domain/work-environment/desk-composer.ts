import type { Snippet } from "svelte";

export type DeskComposer = {
  readonly text: string;
  readonly busy: boolean;
  readonly disabled: boolean;
  readonly placeholder: string;
  /** The words go on with an objective already on the desk, as its placeholder says. */
  readonly continuing?: boolean;
  /** Attach and the context going with the request, before the field's switch. */
  readonly lead?: Snippet;
  /** The model and the voice, after it. */
  readonly trail?: Snippet;
  /** The model alone, for a field that sets it apart from the voice. */
  readonly model?: Snippet;
  /** The voice alone. */
  readonly voice?: Snippet;
  change: (text: string) => void;
  submit: () => Promise<string | null>;
  dictate: () => void;
};
