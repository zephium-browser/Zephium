import type { DeskAgentAskV1, DeskAgentChoiceV1 } from "$shared/ipc/bindings";

export type AskSelection = DeskAgentChoiceV1 | number;
export const activeAsk = ({ state }: DeskAgentAskV1) =>
  state === "waiting" || state === "decide_elsewhere";

export function answerChoices(ask: DeskAgentAskV1): AskSelection[] {
  if (!activeAsk(ask)) return [];
  const choices = ask.choices.filter(
    (choice) =>
      choice === "deny" || (choice === "allow" && ask.state === "waiting" && !ask.options.length),
  );
  return ask.state === "waiting"
    ? [...ask.options.map((option) => option.index), ...choices]
    : choices;
}
