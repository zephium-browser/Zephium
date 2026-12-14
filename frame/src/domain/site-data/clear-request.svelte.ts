import { tabs } from "$domain/tabs";
import { pageSite } from "./site-data";

/** A confirmation belongs to one profile and one web origin. */
type ClearRequest = { profile: string; origin: string; host: string };

let request = $state.raw<ClearRequest | null>(null);

export const pending = () => request;

export function ask(url: string | null | undefined): boolean {
  const profile = tabs.profile()?.id;
  const site = pageSite(url);
  if (!profile || !site) return false;
  request = { profile, ...site };
  return true;
}

export function dismiss() {
  request = null;
}
