export const BEATS = [0, 3600, 7200, 12600] as const;
export const END = 16400;

export function timeline(queryLength: number) {
  return [
    0,
    ...Array.from({ length: queryLength + 1 }, (_, index) => 400 + index * 45),
    1600,
    3600,
    7200,
    7700,
    8200,
    8700,
    9400,
    10600,
    10750,
    11400,
    12600,
    END,
  ];
}

export function frameAt(time: number) {
  const beat = time >= BEATS[3] ? 3 : time >= BEATS[2] ? 2 : time >= BEATS[1] ? 1 : 0;
  const typing = time >= 400 && time < 1600;
  const task =
    time >= 11400
      ? "done"
      : time >= 10750
        ? "running"
        : time >= 9400
          ? "needs_you"
          : time >= BEATS[2]
            ? "running"
            : "todo";
  return {
    beat,
    typing,
    letters: typing ? Math.floor((time - 400) / 45) : 0,
    map: time >= 1600 && time < BEATS[1],
    task,
    lines: time >= 7200 ? Math.min(4, 1 + Math.floor((time - 7200) / 500)) : 0,
    allow: time >= 10600 && time < 10750,
    reviewer: time >= 11400,
    held: time >= END,
  } as const;
}

export type SceneFrame = ReturnType<typeof frameAt>;
