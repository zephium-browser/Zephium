import * as m from "$shared/i18n/messages";
import { deskChangeRefusal, deskLabel, desks, type DeskCard, type Done } from "$domain/desks";

/** One quiet line after a desk changed, with the way back while it lasts. */
type DeskToast = {
  serial: number;
  text: string;
  undo?: () => Promise<boolean>;
};

const TOAST_MS = 6000;

class Toasts {
  current = $state.raw<DeskToast | null>(null);
  private serial = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;

  say(text: string, undo?: () => Promise<boolean>) {
    clearTimeout(this.timer);
    const toast = { serial: ++this.serial, text, undo };
    this.current = toast;
    this.timer = setTimeout(() => {
      if (this.current === toast) this.current = null;
    }, TOAST_MS);
  }

  dismiss() {
    clearTimeout(this.timer);
    this.current = null;
  }

  async undo() {
    const toast = this.current;
    if (!toast?.undo) return;
    this.dismiss();
    await toast.undo();
  }
}

export const deskToast = new Toasts();

/**
 * Sets a desk aside once native agrees, with Undo while the line lasts. The
 * desk in front gives its place to the next one, or to a new desk.
 * `say` tells a refusal calmly where the caller has no line of its own.
 */
export async function archiveDesk(desk: DeskCard, say = true): Promise<Done> {
  const name = deskLabel(desk);
  const done = await desks.archive(desk.id);
  if (!done.ok) {
    if (say && "refusal" in done) deskToast.say(deskChangeRefusal(done.refusal, name, true));
    return done;
  }
  deskToast.say(m.desks_archived_one({ name }), async () => (await desks.restore(desk.id)).ok);
  if (desk.front) {
    const next = desks.listed.find((one) => one.id !== desk.id);
    await (next ? desks.open(next.id) : desks.create(""));
  }
  return done;
}
