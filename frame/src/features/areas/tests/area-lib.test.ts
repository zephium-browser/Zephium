import { describe, expect, test, vi } from "vitest";
import type { AreaRules, AreaV1_Serialize as Area } from "$shared/ipc/bindings";
import { AreaWrites } from "../lib/area-writes.svelte";
import { choiceReady, disposalOf, holdsWork } from "../lib/disposal";
import { holder } from "../lib/held";
import {
  addRepo,
  connectionId,
  parseRepo,
  repoProblem,
  validRepoPart,
  withoutConnection,
} from "../lib/repos";
import { ruleOn, rulesTextFits, withRule } from "../lib/rules";
import { connectionsSummary, rulesSummary } from "../lib/summaries";
import { typeAheadMatch } from "../lib/type-ahead";
import { githubLine, githubProblem } from "../lib/github-words";

const RULES: AreaRules = {
  text: "",
  start_on_ready: true,
  agent_mode: "edits",
  review_finished: false,
  allow: [],
};
const NONE = { repos: [], folders: [] };

describe("repositories", () => {
  test("owner/name and github.com addresses are repositories", () => {
    expect(parseRepo("crynta/zephium")).toEqual({ owner: "crynta", repo: "zephium" });
    expect(parseRepo(" https://github.com/crynta/zephium.git ")).toEqual({
      owner: "crynta",
      repo: "zephium",
    });
    expect(parseRepo("github.com/o/r/pull/12#x")).toEqual({ owner: "o", repo: "r" });
  });

  test("other hosts, sign-ins, ports and bad names are not", () => {
    for (const input of [
      "",
      "zephium",
      "https://github.com.evil.com/o/r",
      "https://user@github.com/o/r",
      "https://github.com:443/o/r",
      "http://gitlab.com/o/r",
      "git@github.com:o/r.git",
      ".hidden/r",
      "-o/r",
      "o/r r",
      "o/репо",
      `${"a".repeat(101)}/r`,
    ])
      expect(parseRepo(input), input).toBeNull();
    expect(validRepoPart("a_b.c-d")).toBe(true);
    expect(validRepoPart(".a")).toBe(false);
  });

  test("a repository already there, or one past the bound, is refused", () => {
    const one = addRepo(NONE, { owner: "Org", repo: "Repo" }, "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P");
    expect(repoProblem({ owner: "org", repo: "repo" }, one)).toBe("duplicate");
    expect(repoProblem(null, one)).toBe("shape");
    let full = NONE as typeof one;
    for (let at = 0; at < 16; at++) full = addRepo(full, { owner: "o", repo: `r${at}` });
    expect(repoProblem({ owner: "o", repo: "new" }, full)).toBe("full");
    expect(withoutConnection(one, one.repos[0]!.id).repos).toEqual([]);
  });

  test("a new connection id is a ULID", () => {
    const id = connectionId(1_700_000_000_000, new Uint8Array(10).fill(255));
    expect(id).toMatch(/^[0-9A-HJKMNP-TV-Z]{26}$/u);
    expect(id.slice(0, 10)).toBe("01HF7YAT00");
    expect(id.slice(10)).toBe("ZZZZZZZZZZZZZZZZ");
    expect(connectionId()).not.toBe(connectionId());
  });
});

describe("rules", () => {
  test("a switch sets its own field, allowances stay unique and ordered", () => {
    expect(ruleOn(RULES, "start_on_ready")).toBe(true);
    const closing = withRule(RULES, "close_pages", true);
    const both = withRule(closing, "open_pages", true);
    expect(both.allow).toEqual(["open_pages", "close_pages"]);
    expect(withRule(both, "open_pages", true).allow).toEqual(["open_pages", "close_pages"]);
    expect(withRule(both, "close_pages", false).allow).toEqual(["open_pages"]);
    expect(withRule(RULES, "review_finished", true)).toEqual({ ...RULES, review_finished: true });
  });

  test("plain words are bounded in bytes and refuse NUL", () => {
    expect(rulesTextFits("é".repeat(2000))).toBe(true);
    expect(rulesTextFits(`${"é".repeat(2000)}a`)).toBe(false);
    expect(rulesTextFits("a\0b")).toBe(false);
  });

  test("summaries name the mode and the first line", () => {
    expect(rulesSummary({ ...RULES, text: "Never merge\nsecond" }, true)).toBe(
      "Can edit files · Never merge",
    );
    expect(rulesSummary(RULES, false)).toBe("No rules yet");
    expect(connectionsSummary(NONE)).toBe("Nothing connected");
    const one = addRepo(NONE, { owner: "o", repo: "r" });
    expect(connectionsSummary(one)).toBe("1 repository");
  });
});

describe("type-ahead", () => {
  const names = ["Home", "Health", "Studio", "hobbies"];
  test("a prefix lands on the first match from where focus is", () => {
    expect(typeAheadMatch(names, "s", 0)).toBe(2);
    expect(typeAheadMatch(names, "he", 0)).toBe(1);
    expect(typeAheadMatch(names, "x", 0)).toBe(-1);
  });
  test("one letter pressed again steps through the names it starts", () => {
    expect(typeAheadMatch(names, "h", 0)).toBe(1);
    expect(typeAheadMatch(names, "hh", 1)).toBe(3);
    expect(typeAheadMatch(names, "hhh", 3)).toBe(0);
  });
});

describe("disposal", () => {
  const live = [{ id: "a" }, { id: "b" }];
  test("nothing is chosen for the person", () => {
    expect(choiceReady(null, "a", live)).toBe(false);
    expect(disposalOf(null)).toBeNull();
  });
  test("a move names another live area; the trash is always a choice", () => {
    expect(choiceReady({ kind: "move", to: "b" }, "a", live)).toBe(true);
    expect(choiceReady({ kind: "move", to: "a" }, "a", live)).toBe(false);
    expect(choiceReady({ kind: "move", to: "gone" }, "a", live)).toBe(false);
    expect(disposalOf({ kind: "move", to: "b" })).toEqual({ move_to: "b" });
    expect(disposalOf({ kind: "trash" })).toBe("trash");
    expect(holdsWork({ tasks: 0, projects: 0, pages: 9 })).toBe(false);
  });
});

describe("GitHub words", () => {
  test("the CLI's errors say what to run; device errors say what happened", () => {
    expect(githubProblem({ kind: "github", error: "auth" }, "import")).toContain("gh auth login");
    expect(githubProblem({ kind: "github", error: "auth" }, "device")).not.toContain("gh");
    expect(githubProblem({ kind: "expired" }, "device")).toContain("expired");
    expect(githubLine(null)).toBe("Checking…");
    expect(
      githubLine({ status: { state: "connected", login: "octo", paused: null }, error: null }),
    ).toBe("Connected as octo");
  });
});

function area(revision: string, rules: AreaRules = RULES): Area {
  return {
    space: { id: "s", name: "S", icon: null, color: 0, theme: null, tabs: 0, previews: [] },
    settings: { space: "s", revision, rules, connections: NONE, default_agent: null },
    counts: { needs_you: 0, today: 0, open: 0 },
  };
}

describe("area writes", () => {
  test("writes go one at a time, each built on what the last one left", async () => {
    let stored = area("1");
    const sent: AreaRules[] = [];
    const session = {
      find: () => stored,
      update: vi.fn(async (_space: string, set: { rules?: AreaRules }[]) => {
        await new Promise((resolve) => setTimeout(resolve, 5));
        sent.push(set[0]!.rules!);
        stored = area(String(Number(stored.settings.revision) + 1), set[0]!.rules!);
        return { kind: "applied" as const, area: stored };
      }),
    };
    const writes = new AreaWrites(session as never, "s");
    const first = writes.write("open_pages", (now) => [
      { rules: withRule(now.settings.rules, "open_pages", true) },
    ]);
    const second = writes.write("close_pages", (now) => [
      { rules: withRule(now.settings.rules, "close_pages", true) },
    ]);
    expect(writes.saving("open_pages")).toBe(true);
    await Promise.all([first, second]);
    expect(sent.at(-1)!.allow).toEqual(["open_pages", "close_pages"]);
    expect(writes.state("close_pages")).toEqual({ kind: "applied" });
  });

  test("a conflict and an unseen reply are kept apart from refusals", async () => {
    const replies = [
      { kind: "refused" as const, error: "conflict" as const },
      { kind: "unknown" as const },
      { kind: "refused" as const, error: "invalid" as const },
    ];
    const session = { find: () => area("1"), update: async () => replies.shift()! };
    const writes = new AreaWrites(session as never, "s");
    const build = () => [{ rules: RULES }];
    expect(await writes.write("x", build)).toEqual({ kind: "conflict" });
    expect(await writes.write("x", build)).toEqual({ kind: "unknown" });
    expect(await writes.write("x", build)).toEqual({ kind: "refused", error: "invalid" });
  });

  test("an earlier answer never overwrites a later write's state", async () => {
    let release: (() => void) | null = null;
    const session = {
      find: () => area("1"),
      update: () =>
        new Promise<{ kind: "unknown" }>(
          (resolve) => (release = () => resolve({ kind: "unknown" })),
        ),
    };
    const writes = new AreaWrites(session as never, "s");
    const first = writes.write("x", () => [{ rules: RULES }]);
    void writes.write("x", () => null);
    await vi.waitFor(() => expect(release).not.toBeNull());
    release!();
    await first;
    expect(writes.saving("x")).toBe(true);
  });
});

describe("held sessions", () => {
  test("one session per profile, started once and disposed after the last release", async () => {
    vi.useFakeTimers();
    try {
      type Made = Record<"start" | "refresh" | "dispose", ReturnType<typeof vi.fn>>;
      const made: Made[] = [];
      const hold = holder(() => {
        const one = {
          start: vi.fn(async () => {}),
          refresh: vi.fn(async () => {}),
          dispose: vi.fn(),
        };
        made.push(one);
        return one;
      });
      const a = hold("p");
      const b = hold("p");
      expect(made).toHaveLength(1);
      expect(made[0]!.start).toHaveBeenCalledOnce();
      a.release();
      a.release();
      b.release();
      // Handing over to the next surface keeps it listening.
      const c = hold("p");
      vi.advanceTimersByTime(5000);
      expect(made[0]!.dispose).not.toHaveBeenCalled();
      // Taken up again, it reads again behind what it shows.
      expect(made[0]!.refresh).toHaveBeenCalledOnce();
      c.release();
      vi.advanceTimersByTime(5000);
      expect(made[0]!.dispose).toHaveBeenCalledOnce();
      hold("p");
      expect(made[0]!.start).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
