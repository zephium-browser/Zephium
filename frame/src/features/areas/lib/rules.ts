import type { AgentModeRule, Allowance, AreaRules } from "$shared/ipc/bindings";

/** Rust's bound on the plain words (`MAX_RULES_TEXT_BYTES`). */
export const MAX_RULES_TEXT_BYTES = 4000;

/** What Zephium enforces, each one switch. */
export type RuleSwitch = "start_on_ready" | "review_finished" | Allowance;
export const RULE_SWITCHES: readonly RuleSwitch[] = [
  "start_on_ready",
  "review_finished",
  "open_pages",
  "close_pages",
  "start_helper_agents",
];
export const AGENT_MODES: readonly AgentModeRule[] = ["ask", "read_only", "edits"];

const ALLOWANCES = new Set<string>(["open_pages", "close_pages", "start_helper_agents"]);
const isAllowance = (rule: RuleSwitch): rule is Allowance => ALLOWANCES.has(rule);

export function ruleOn(rules: AreaRules, rule: RuleSwitch): boolean {
  return isAllowance(rule) ? rules.allow.includes(rule) : rules[rule];
}

/** The rules with one switch set, the allowances kept unique and in Rust's order. */
export function withRule(rules: AreaRules, rule: RuleSwitch, on: boolean): AreaRules {
  if (!isAllowance(rule)) return { ...rules, [rule]: on };
  const allow = new Set(rules.allow.filter((one) => one !== rule));
  if (on) allow.add(rule);
  return { ...rules, allow: RULE_SWITCHES.filter(isAllowance).filter((one) => allow.has(one)) };
}

export const textBytes = (text: string) => new TextEncoder().encode(text).length;

/** Plain words Rust keeps: within the bound and without NUL. */
export function rulesTextFits(text: string): boolean {
  return !text.includes("\0") && textBytes(text) <= MAX_RULES_TEXT_BYTES;
}
