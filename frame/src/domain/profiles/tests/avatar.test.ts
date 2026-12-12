import { expect, test } from "vitest";
import { drawn, initialsOf } from "../avatar";

const profile = (name: string) => ({
  id: "01JABCDEFGHJKMNPQRSTVWXYZ0",
  name,
  avatar: { style: "initials" as const, color: 3, symbol: 0, revision: 1 },
});

test("a profile named without letters draws a mark instead of an empty avatar", () => {
  expect(initialsOf("🎉")).toBe("");
  expect(drawn(profile("🎉")).initials).toBe("?");
  expect(drawn(profile("🙂🙂")).initials).toBe("?");
  expect(drawn(profile("Ada Lovelace")).initials).toBe("AL");
});
