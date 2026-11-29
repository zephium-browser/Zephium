import { AreasSession } from "$domain/areas";
import type { ProjectsSession } from "$domain/tasks";
import { tabs } from "$domain/tabs";
import { holder, type Session } from "./held";

type Held<T> = { session: T; release(): void };

const areas = holder((profile) => new AreasSession(profile));
// The task domain loads only when an area's projects are asked about.
let projects: ((profile: string) => Held<ProjectsSession>) | null = null;
async function holdProjects(profile: string) {
  if (!projects) {
    const { ProjectsSession } = await import("$domain/tasks");
    projects ??= holder((owner) => new ProjectsSession(owner));
  }
  return projects(profile);
}

/** The persistent profile shown, or null in a private window. */
export function persistentProfile(): string | null {
  const profile = tabs.profile();
  return profile && profile.kind !== "incognito" ? profile.id : null;
}

/** Holds a profile's session while the calling component is mounted and `wanted` says so. */
export function use<T extends Session>(
  hold: (profile: string) => Held<T> | Promise<Held<T>>,
  wanted: () => boolean = () => true,
) {
  let current = $state.raw<T | null>(null);
  $effect(() => {
    const profile = persistentProfile();
    if (!profile || !wanted()) return;
    let one: Held<T> | null = null;
    let gone = false;
    void Promise.resolve(hold(profile)).then((held) => {
      if (gone) return held.release();
      one = held;
      current = held.session;
    });
    return () => {
      gone = true;
      if (!one) return;
      one.release();
      if (current === one.session) current = null;
    };
  });
  return {
    get current() {
      return current;
    },
  };
}

export const useAreas = (wanted?: () => boolean) => use(areas, wanted);
export const useProjects = (wanted?: () => boolean) => use(holdProjects, wanted);
