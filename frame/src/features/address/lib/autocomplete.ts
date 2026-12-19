import type { AddressCompletion } from "$shared/ipc/bindings";

/** A request identity the field uses to ignore answers for older prefixes. */
export type CompletionTicket = { id: number; query: string };

/** The field only asks for completions of a non-empty, untrimmed prefix. */
export function shouldRequestCompletion(value: string): boolean {
  return value.length >= 2 && value.length <= 256 && value.trim() === value;
}

/** Only forward text insertion with the caret at the very end triggers a lookup. */
export function isForwardInsertion(
  inputType: string,
  previous: string,
  next: string,
  caret: number | null,
  end: number | null = caret,
): boolean {
  return (
    inputType === "insertText" &&
    next.length > previous.length &&
    next.startsWith(previous) &&
    caret === next.length &&
    end === next.length
  );
}

/** A completion is usable only when it extends exactly what is still typed. */
export function resolveCompletion(
  current: string,
  completion: AddressCompletion | null | undefined,
): AddressCompletion | null {
  if (!completion || !shouldRequestCompletion(current)) return null;
  if (!completion.suffix || !completion.target) return null;
  if (completion.completion_text !== current + completion.suffix) return null;
  if (completion.completion_text.length <= current.length) return null;
  return completion;
}

/**
 * Orders completion requests. `begin` mints the next ticket, `cancel` retires
 * every in-flight ticket, and `accept` returns `undefined` for a stale answer
 * (ignored) versus `null` for a current answer that offers no completion.
 */
export function createCompletionGate() {
  let sequence = 0;
  return {
    begin(query: string): CompletionTicket {
      sequence += 1;
      return { id: sequence, query };
    },
    cancel(): void {
      sequence += 1;
    },
    isCurrent(ticket: CompletionTicket): boolean {
      return ticket.id === sequence;
    },
    accept(
      ticket: CompletionTicket,
      current: string,
      completion: AddressCompletion | null | undefined,
    ): AddressCompletion | null | undefined {
      if (ticket.id !== sequence || ticket.query !== current) return undefined;
      return resolveCompletion(current, completion);
    },
  };
}

/** ArrowRight accepts only with a collapsed caret at the end and no modifier. */
export function isAcceptRight(
  key: string,
  modifiers: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean },
  start: number | null,
  end: number | null,
  length: number,
): boolean {
  return (
    key === "ArrowRight" &&
    !modifiers.shiftKey &&
    !modifiers.altKey &&
    !modifiers.ctrlKey &&
    !modifiers.metaKey &&
    start === length &&
    end === length
  );
}
