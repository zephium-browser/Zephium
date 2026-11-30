type Target = { kind: "desk" | "needs" } | { kind: "tab" | "page" | "session"; id: string };

function identifier(value: unknown): value is string {
  return typeof value === "string" && /^[0-7][0-9A-HJKMNP-TV-Z]{25}$/u.test(value);
}

export function controlTarget(
  payload: unknown,
  profile: { id: string; kind: string } | null | undefined,
  space: string | null | undefined,
): Target | null {
  if (!profile || profile.kind === "incognito" || !space || !payload || typeof payload !== "object")
    return null;
  if (!(
    "profile" in payload &&
    payload.profile === profile.id &&
    "space" in payload &&
    payload.space === space
  ))
    return null;
  if (["tab", "page", "desk", "session"].filter((field) => field in payload).length !== 1)
    return null;
  if ("tab" in payload) return identifier(payload.tab) ? { kind: "tab", id: payload.tab } : null;
  if ("page" in payload)
    return identifier(payload.page) ? { kind: "page", id: payload.page } : null;
  if ("session" in payload && payload.session === "needs") return { kind: "needs" };
  if ("session" in payload && identifier(payload.session))
    return { kind: "session", id: payload.session };
  if ("desk" in payload && payload.desk === true) return { kind: "desk" };
  return null;
}
