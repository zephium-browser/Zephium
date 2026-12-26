import { expect, test, vi } from "vitest";
import type {
  WorkContextSelectionV1,
  WorkEnvironmentSnapshot,
  WorkRelation,
} from "$shared/ipc/bindings";
import {
  connectRequest,
  remainingContext,
  removeRequestLinks,
  requestReady,
} from "../lib/workspace/request";
import { snapshot } from "./environment-fixtures";

const context = {
  environment: snapshot.id,
  items: [{ element: "result-card", revision: "artifact" }],
};
const link: WorkRelation = {
  id: "link",
  from: "objective-card",
  to: "result-card",
  kind: "uses",
  origin: { kind: "user" },
};

function canvas(current: WorkEnvironmentSnapshot) {
  return {
    snapshot: current,
    flushView: vi.fn(async () => true),
    edit: vi.fn(async () => true),
  };
}

test("only the original selection can survive a removed element", () => {
  const missing: WorkContextSelectionV1 = {
    environment: snapshot.id,
    items: [{ element: "removed", revision: "7" }],
  };
  expect(remainingContext(snapshot, missing)).toBeNull();
  expect(remainingContext(snapshot, { ...missing, tabs: true })).toEqual({
    environment: snapshot.id,
    items: [],
    tabs: true,
  });
  expect(remainingContext({ ...snapshot, id: "other" }, context)).toBeNull();
  expect(remainingContext(snapshot, context)).toBe(context);
});

test("an unavailable or revised item never grants access to the replacement revision", () => {
  const held = { ...context, tabs: true };
  expect(remainingContext(snapshot, held, context.items)).toBe(held);
  expect(remainingContext(snapshot, held, [])).toEqual({ ...held, items: [] });
  const changed = [{ element: "result-card", revision: "newer" }];
  expect(remainingContext(snapshot, held, changed)).toEqual({ ...held, items: [] });
  expect(remainingContext(snapshot, context, changed)).toBeNull();
  expect(remainingContext({ ...snapshot, elements: [] }, context, context.items)).toBeNull();
});

test("a missing selection stops attachment before any edit", async () => {
  const session = canvas({ ...snapshot, elements: [] });
  expect(await connectRequest(session, "objective", context, () => true, new Set())).toBe(false);
  expect(session.edit).not.toHaveBeenCalled();
  expect(session.flushView).not.toHaveBeenCalled();
});

test("a card added while the view saves does not need another add", async () => {
  const session = canvas({ ...snapshot, elements: [] });
  session.flushView.mockImplementation(async () => {
    session.snapshot = snapshot;
    return true;
  });
  expect(await connectRequest(session, "objective", null, () => true, new Set())).toBe(true);
  expect(session.edit).not.toHaveBeenCalled();
});

test("an unconfirmed view or a changed canvas stops the request", async () => {
  const session = canvas({ ...snapshot, elements: [] });
  session.flushView.mockResolvedValueOnce(false);
  expect(await connectRequest(session, "objective", null, () => true, new Set())).toBe(false);
  const active = vi.fn(() => false).mockReturnValueOnce(true);
  expect(await connectRequest(session, "objective", null, active, new Set())).toBe(false);
  expect(session.edit).not.toHaveBeenCalled();
});

test("only a confirmed uses relation connects a retained selection", async () => {
  const session = canvas({ ...snapshot, relations: [{ ...link, kind: "supports" }] });
  expect(await connectRequest(session, "objective", context, () => true, new Set())).toBe(false);
  expect(session.edit).toHaveBeenCalledExactlyOnceWith(
    {
      kind: "relate",
      relation: "uses",
      from: link.from,
      to: link.to,
    },
    expect.any(Function),
  );
  session.snapshot = { ...snapshot, relations: [link] };
  expect(await connectRequest(session, "objective", context, () => true, new Set())).toBe(true);
  expect(session.edit).toHaveBeenCalledOnce();
  expect(requestReady(snapshot, "objective", context)).toBe(false);
});

test("removing a selection keeps existing, replaced and still selected relations", async () => {
  const saved = { ...link, id: "created", to: "changed" };
  const replaced = { ...link, id: "replacement", to: "updated" };
  const session = canvas({ ...snapshot, relations: [link, saved, replaced] });
  const links = new Set(["created", "removed", "link"]);
  session.edit.mockImplementation(async () => {
    session.snapshot = { ...snapshot, relations: [link, replaced] };
    return true;
  });
  expect(await removeRequestLinks(session, links, context, () => false)).toBe(false);
  expect(session.edit).not.toHaveBeenCalled();
  expect(await removeRequestLinks(session, links, context, () => true)).toBe(true);
  expect(session.edit).toHaveBeenCalledExactlyOnceWith({ kind: "unrelate", relation: saved.id });
  expect(await removeRequestLinks(session, links, context, () => true)).toBe(true);
  expect(session.edit).toHaveBeenCalledOnce();
});

test("an edit without a confirmed removal does not release the request", async () => {
  const session = canvas({ ...snapshot, relations: [link] });
  expect(await removeRequestLinks(session, new Set([link.id]), null, () => true)).toBe(false);
  expect(session.edit).toHaveBeenCalledOnce();
});
