import type { AgentNeedV1, AgentRequestV1, Question } from "$shared/ipc/bindings";

export type AgentRequestCardProps = {
  need: AgentNeedV1;
  density: "inline" | "list";
};

export function fromNeed(need: AgentNeedV1): AgentRequestV1 {
  return { id: need.request, item: null, kind: need.kind, options: need.options };
}

export function selectChoice(question: Question, selected: string[], choice: string) {
  if (!question.options.some((option) => option.label === choice)) return selected;
  if (!question.multiple) return [choice];
  return selected.includes(choice)
    ? selected.filter((label) => label !== choice)
    : [...selected, choice];
}
