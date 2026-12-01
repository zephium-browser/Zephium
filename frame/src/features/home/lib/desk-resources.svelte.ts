import * as m from "$shared/i18n/messages";
import type { DeskElementKind } from "$domain/desks";
import { noteSession, type NoteSession } from "$domain/notes";
import { OwnedObjects, blankObject } from "$domain/resources";

/** Where what the person puts on a desk lives: their notes, and objects of their own. */
export class DeskResources {
  readonly owned: OwnedObjects;
  readonly notes: NoteSession | null;

  constructor(readonly profile: string) {
    this.owned = new OwnedObjects(profile);
    this.notes = noteSession(profile, "desk");
    void this.owned.start().catch(() => {});
  }

  /** A new, empty thing of this kind; its id once native holds it. */
  async make(kind: DeskElementKind): Promise<string | null> {
    if (kind === "note") {
      const session = this.notes;
      if (!session) return null;
      await session.start();
      if (!(await session.create(`# ${m.note_untitled()}\n`))) return null;
      return (await session.flush()) ? (session.note?.id ?? null) : null;
    }
    const { title, data } = blankObject(kind);
    return this.owned.create(title, data);
  }

  stop() {
    this.owned.stop();
  }
}
