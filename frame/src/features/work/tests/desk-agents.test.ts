import { describe, expect, test } from "vitest";
import type { SessionLink, SessionTile } from "$domain/sessions";
import {
  AGENT_CARD,
  agentCardId,
  agentOfCard,
  agentRound,
  arrowAt,
  cableLinks,
  elapsed,
  halfway,
  landing,
  liveLines,
  sideOf,
} from "../lib/desk-agents";

const link = (fields: Partial<SessionLink> = {}): SessionLink => ({
  id: "l1",
  from: "a",
  to: "b",
  back: false,
  limit: 3,
  round: 0,
  state: "idle",
  ...fields,
});

const tile = (fields: Partial<SessionTile>) =>
  ({ id: "a", tail: [], pair: null, ...fields }) as SessionTile;

describe("desk agents", () => {
  test("card ids round-trip and refuse anything else", () => {
    expect(agentOfCard(agentCardId("s-1"))).toBe("s-1");
    expect(agentOfCard("search:s-1")).toBeNull();
  });

  test("elapsed reads to the minute and the hour, and nothing for a clock gone back", () => {
    const now = 10 * 60 * 60_000;
    expect(elapsed(now - 20_000, now)).toBe("just now");
    expect(elapsed(now - 12 * 60_000, now)).toBe("12 min");
    expect(elapsed(now - 3 * 60 * 60_000, now)).toBe("3 h");
    expect(elapsed(now + 1, now)).toBe("");
    expect(elapsed(0, now)).toBe("");
  });

  test("the round comes from the back line first, then the pair", () => {
    const pair = { round: 1, limit: 2 } as SessionTile["pair"];
    expect(agentRound(tile({ pair }), [link({ back: true, round: 2 })])).toEqual({
      round: 2,
      limit: 3,
    });
    expect(agentRound(tile({ pair }), [link({ round: 2 })])).toEqual({ round: 1, limit: 2 });
    expect(agentRound(tile({}), [])).toBeNull();
  });

  test("live lines drop thinking, fold whitespace and keep the newest", () => {
    const entry = (id: string, kind: string, text: string) => ({ id, kind, text, at: 0 });
    const lines = liveLines(
      tile({
        tail: [
          entry("1", "message", "one"),
          entry("2", "thinking", "hmm"),
          entry("3", "message", "  two\n  lines "),
          entry("4", "command", "   "),
          entry("5", "diff", "three"),
          entry("6", "message", "four"),
        ] as SessionTile["tail"],
      }),
    );
    expect(lines.map((line) => line.text)).toEqual(["two lines", "three", "four"]);
    const plain = liveLines(
      tile({
        tail: [
          entry("1", "command", "/bin/zsh -lc 'touch hello && ls -l hello'"),
          entry(
            "2",
            "message",
            "Created **an empty** file named [hello](/Users/x/hello) with `touch`",
          ),
          entry("3", "command", "pnpm test"),
        ] as SessionTile["tail"],
      }),
    );
    expect(plain.map((line) => line.text)).toEqual([
      "touch hello && ls -l hello",
      "Created an empty file named hello with touch",
      "pnpm test",
    ]);
  });

  test("a newcomer lands clear of what is there", () => {
    const taken = [{ x: -200, y: -150, width: 400, height: 300 }];
    const spot = landing({ x: 0, y: 0 }, taken);
    const clear =
      spot.x >= 200 ||
      spot.x + AGENT_CARD.width <= -200 ||
      spot.y >= 150 ||
      spot.y + AGENT_CARD.height <= -150;
    expect(clear).toBe(true);
  });

  test("cables are drawn only between agents shown on the desk", () => {
    const data = () => ({}) as never;
    expect(cableLinks([link()], new Set(["a", "b"]), data)).toEqual([
      expect.objectContaining({
        id: "cable:l1",
        source: agentCardId("a"),
        target: agentCardId("b"),
      }),
    ]);
    expect(cableLinks([link()], new Set(["a"]), data)).toEqual([]);
  });

  test("a side rail keeps its corners square and stays apart from the line", () => {
    const route = [
      { x: 0, y: 0 },
      { x: 50, y: 0 },
      { x: 50, y: 100 },
      { x: 100, y: 100 },
    ];
    const rail = sideOf(route, 4);
    expect(rail).toEqual([
      { x: 0, y: 4 },
      { x: 46, y: 4 },
      { x: 46, y: 104 },
      { x: 100, y: 104 },
    ]);
    expect(
      sideOf(
        [
          { x: 0, y: 0 },
          { x: 100, y: 0 },
        ],
        -4,
      ),
    ).toEqual([
      { x: 0, y: -4 },
      { x: 100, y: -4 },
    ]);
  });

  test("halfway and the arrowhead follow the line", () => {
    const route = [
      { x: 0, y: 0 },
      { x: 100, y: 0 },
      { x: 100, y: 100 },
    ];
    expect(halfway(route)).toEqual({ x: 100, y: 0 });
    expect(arrowAt(route)).toMatch(/L 100,100 /u);
    expect(arrowAt([{ x: 1, y: 1 }])).toBe("");
  });
});
