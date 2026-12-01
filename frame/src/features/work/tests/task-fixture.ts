import { afterEach } from "vitest";
import { stage } from "$domain/work-environment";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";

afterEach(() => stage.showToday());

export const fixtureArea = "00000000000000000000000A01";

export function inTask(snapshot: WorkEnvironmentSnapshot): WorkEnvironmentSnapshot {
  return {
    ...snapshot,
    areas: [
      ...snapshot.areas.filter((a) => a.id !== fixtureArea),
      { id: fixtureArea, title: "Research" },
    ],
    elements: snapshot.elements.map((element) => ({
      ...element,
      area: element.area ?? fixtureArea,
    })),
  };
}

export function showFixtureTask() {
  stage.focusTask(fixtureArea);
}
