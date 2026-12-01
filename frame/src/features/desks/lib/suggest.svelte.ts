import { SvelteSet } from "svelte/reactivity";
import * as m from "$shared/i18n/messages";
import type { MomentView, ThreadView } from "$shared/ipc/bindings";
import { deskChangeRefusal, deskLabel, desks, type DeskCard } from "$domain/desks";
import { threads } from "$domain/home";
import { belongsTo, followsTopic } from "./belongs";
import { deskToast } from "$session/desk-toast.svelte";

/** Only a search made in the last while is offered a better desk. */
const FRESH_MS = 15 * 60_000;

export type Suggestion = { desk: DeskCard; moment: MomentView; from: string };

/**
 * The newest drawn search on a desk and the one other desk it clearly belongs
 * to, by the threads lane's local check. Nothing is asked of a model, and
 * nothing moves until the person says so.
 */
export function suggestion(
  from: string,
  list: readonly ThreadView[],
  others: readonly DeskCard[],
  now: number,
  dismissed: ReadonlySet<string>,
): Suggestion | null {
  const moments = list.flatMap((thread) => thread.moments);
  const newest = moments.reduce<MomentView | null>(
    (best, one) => ((one.at ?? 0) > (best?.at ?? 0) ? one : best),
    null,
  );
  if (!newest || newest.kind !== "search" || !newest.map_ref || newest.at === null) return null;
  if (now - newest.at > FRESH_MS || dismissed.has(newest.id)) return null;
  const before = moments.filter((one) => one.id !== newest.id).map((one) => one.query);
  if (followsTopic(newest.query, before)) return null;
  const desk = belongsTo(newest.query, others, from);
  return desk ? { desk, moment: newest, from } : null;
}

class Suggest {
  private dismissed = new SvelteSet<string>();
  working = $state(false);
  trouble = $state<string | null>(null);

  current(now = Date.now()): Suggestion | null {
    const front = desks.current?.id ?? null;
    const list = threads.native(front);
    if (!front || !list) return null;
    return suggestion(front, list, desks.listed, now, this.dismissed);
  }

  notNow(found: Suggestion) {
    this.trouble = null;
    this.dismissed.add(found.moment.id);
  }

  async move(found: Suggestion) {
    if (this.working) return;
    this.working = true;
    this.trouble = null;
    const items = [{ kind: "moment" as const, moment: found.moment.id }];
    const name = deskLabel(found.desk);
    const done = await desks.move(found.from, { kind: "desk", id: found.desk.id }, items);
    this.working = false;
    if (!done.ok) {
      if ("refusal" in done) this.trouble = deskChangeRefusal(done.refusal, name);
      return;
    }
    this.dismissed.add(found.moment.id);
    deskToast.say(
      m.desks_moved({ name }),
      async () => (await desks.move(done.to, { kind: "desk", id: found.from }, items)).ok,
    );
  }
}

export const deskSuggest = new Suggest();
