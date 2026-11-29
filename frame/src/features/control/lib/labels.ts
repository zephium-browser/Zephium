import * as m from "$shared/i18n/messages";
import { getLocale } from "$shared/i18n/runtime";

const READ = [
  ["tasks.read", m.control_scope_tasks],
  ["desk.read", m.control_scope_desk],
  ["notes.read", m.control_scope_notes],
  ["tabs.read", m.control_scope_tabs],
  ["pages.read", m.control_scope_pages],
  ["time.read", m.control_scope_time],
  ["agents.read", m.control_scope_agents],
  ["needs.read", m.control_scope_needs],
  ["search.read", m.control_scope_search],
] as const;

const WRITE = [
  ["tasks.write", m.control_scope_tasks],
  ["desk.write", m.control_scope_desk],
  ["notes.write", m.control_scope_notes],
  ["tabs.write", m.control_scope_tabs],
  ["spaces.write", m.control_scope_spaces],
] as const;

export function scopeSentence(scopes: string[]): string {
  const granted = new Set(scopes);
  const list = new Intl.ListFormat(getLocale());
  const readable = READ.filter(([scope]) => granted.has(scope)).map(([, label]) => label());
  const writable = WRITE.filter(([scope]) => granted.has(scope)).map(([, label]) => label());
  const parts = [];
  if (readable.length) parts.push(m.control_scope_reads({ items: list.format(readable) }));
  if (writable.length) parts.push(m.control_scope_changes({ items: list.format(writable) }));
  if (scopes.some((scope) => /^(tasks|desk|notes)\.write@task:.+$/u.test(scope))) {
    parts.push(m.control_scope_own_task());
  }
  if (scopes.some((scope) => /^agents\.read@task:.+$/u.test(scope))) {
    parts.push(m.control_scope_own_agents());
  }
  if (granted.has("search.web")) parts.push(m.control_scope_web());
  if (granted.has("agents.write")) parts.push(m.control_scope_send());
  if (granted.has("agents.lifecycle")) parts.push(m.control_scope_lifecycle());
  if (granted.has("agents.handoff")) parts.push(m.control_scope_handoff());
  if (granted.has("act")) parts.push(m.control_scope_approval());
  if (!granted.has("pages.read")) parts.push(m.control_scope_no_pages());
  return parts.join(" · ");
}

export function actionTime(raw: string | null): Date | null {
  if (!raw || !/^\d{1,16}$/u.test(raw)) return null;
  const date = new Date(Number(raw));
  return Number.isFinite(date.getTime()) ? date : null;
}

export function lastUsed(raw: string | null, now = Date.now()): string {
  const at = actionTime(raw);
  if (!at) return m.control_never_used();
  const age = Math.max(0, now - at.getTime());
  const format = new Intl.RelativeTimeFormat(getLocale(), { numeric: "auto" });
  if (age < 60_000) return m.control_used_just_now();
  if (age < 3_600_000) return format.format(-Math.floor(age / 60_000), "minute");
  if (age < 86_400_000) return format.format(-Math.floor(age / 3_600_000), "hour");
  return format.format(-Math.floor(age / 86_400_000), "day");
}
