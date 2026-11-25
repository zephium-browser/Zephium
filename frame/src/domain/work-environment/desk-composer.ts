import type { Snippet } from "svelte";

export type DeskComposer = {
  readonly text: string;
  readonly busy: boolean;
  readonly disabled: boolean;
  readonly placeholder: string;
  readonly tools?: Snippet;
  change: (text: string) => void;
  submit: () => Promise<string | null>;
  dictate: () => void;
};
