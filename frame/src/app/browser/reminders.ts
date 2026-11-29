import { events } from "$shared/ipc/native-events";

/** Stand-in for the Tasks tool's `revealTask(profile, id)` from `$features/tasks`;
 *  repoint this one line to it when the new tool lands. Loaded on the first reminder,
 *  so the window's startup carries none of it. */
const revealTask = (profile: string, id: string) =>
  void import("$domain/tasks").then(({ taskSession }) => taskSession(profile, "page").load(id));

const ID = /^[\w-]{1,64}$/u;
/** Native switches the window's profile before it says which task; the projection of
 *  that switch can arrive a moment after. Waits this long for it, then lets go. */
const SETTLE_MS = 200;
const SETTLE_TRIES = 10;

/** A clicked reminder selects its task. Native has already opened Tasks in the window
 *  that owns the task's profile and sent this to that window alone. */
export function followReminders(profile: () => string | undefined): Promise<() => void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const listening = events.reminderActivated.listen(({ payload }) => {
    clearTimeout(timer);
    if (!payload || typeof payload.profile !== "string" || typeof payload.task !== "string") return;
    if (!ID.test(payload.profile) || !ID.test(payload.task)) return;
    let tries = 0;
    const reveal = () => {
      if (profile() === payload.profile) revealTask(payload.profile, payload.task);
      else if (++tries < SETTLE_TRIES) timer = setTimeout(reveal, SETTLE_MS);
    };
    reveal();
  });
  return listening.then((stop) => () => {
    clearTimeout(timer);
    stop();
  });
}
