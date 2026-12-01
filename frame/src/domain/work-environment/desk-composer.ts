import type { Snippet } from "svelte";

export type DeskComposer = {
  readonly text: string;
  readonly busy: boolean;
  readonly disabled: boolean;
  readonly placeholder: string;
  /** The words go on with an objective already on the desk, as its placeholder says. */
  readonly continuing?: boolean;
  readonly attach?: Snippet<[close: () => void]>;
  readonly chips?: Snippet;
  readonly model?: Snippet;
  change: (text: string) => void;
  submit: () => Promise<string | null>;
  dictate: () => void;
};
