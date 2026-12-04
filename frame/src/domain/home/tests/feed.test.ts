import { describe, expect, it, vi } from "vitest";
import type {
  HomeChangedV1,
  HomeMapChangedV1_Serialize,
  HomeMapV1_Serialize,
  HomeSearchV1_Serialize,
  HomeSnapshotV1_Serialize,
} from "$shared/ipc/bindings";
import {
  ended,
  entry,
  first,
  placed,
  snapshot,
  wirePlace,
  wireSearch,
} from "$shared/testing/home-wire";
import { dest, destinations, glanced } from "$shared/testing/map-wire";
import { HomeFeed, type FeedState } from "../feed";

const place = (rows: number) =>
  wirePlace({
    title: "Vercel",
    host: "vercel.com",
    rows: Array.from({ length: rows }, (_, i) => entry(`r${i}`, `Row ${i}`)),
  });
const vercel = (
  changes = [first(1, { title: "Vercel", host: "vercel.com" }), placed(2, place(1), 0, false)],
) => wireSearch({ id: "q-vercel", text: "vercel", at: 1, live: true, changes });
const change = (seq: number, rows: number, search = "q-vercel", map = "map-q-vercel") =>
  ({
    map,
    search,
    change: placed(seq, place(rows), 0, false),
  }) satisfies HomeMapChangedV1_Serialize;

function harness() {
  let onMap: (change: HomeMapChangedV1_Serialize) => void = () => {};
  let onChanged: (changed: HomeChangedV1) => void = () => {};
  const reads: { resolve: (value: HomeSnapshotV1_Serialize | null) => void }[] = [];
  const snapshot = vi.fn(
    (_open: readonly string[]) =>
      new Promise<HomeSnapshotV1_Serialize | null>((resolve) => reads.push({ resolve })),
  );
  const asks: {
    search: string;
    map: string;
    light: boolean;
    resolve: (value: HomeMapV1_Serialize | null) => void;
  }[] = [];
  const map = vi.fn(
    (search: string, id: string, light: boolean) =>
      new Promise<HomeMapV1_Serialize | null>((resolve) =>
        asks.push({ search, map: id, light, resolve }),
      ),
  );
  const states: FeedState[] = [];
  const feed = new HomeFeed(
    {
      snapshot,
      map,
      onMap: async (listener) => {
        onMap = listener;
        return () => {};
      },
      onChanged: async (listener) => {
        onChanged = listener;
        return () => {};
      },
    },
    (state) => states.push(state),
  );
  const rows = () => {
    const held = feed.state.maps.get("q-vercel")?.places[0];
    return held?.kind === "place" ? held.place.sections.length : null;
  };
  return {
    feed,
    snapshot,
    asks,
    reads,
    states,
    rows,
    map: (value: HomeMapChangedV1_Serialize) => onMap(value),
    changed: (value: HomeChangedV1) => onChanged(value),
  };
}

const flush = () => new Promise((done) => setTimeout(done, 0));

describe("Home's feed", () => {
  it("listens before it reads, then folds what came during the read onto the snapshot", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    expect(h.snapshot).toHaveBeenCalledTimes(1);
    h.map(change(2, 5));
    h.map(change(3, 2));
    h.reads[0]!.resolve(snapshot([vercel()]));
    await flush();
    // Seq 2 is already in the snapshot; seq 3 folds on top.
    expect(h.rows()).toBe(2);
    h.map(change(3, 9));
    expect(h.rows()).toBe(2);
    h.map(change(4, 3));
    expect(h.rows()).toBe(3);
  });

  it("reads again when native says this scope changed, and not for another scope", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.reads[0]!.resolve(snapshot([vercel()]));
    await flush();
    h.changed({ profile: "profile-a", space: "space-b" });
    expect(h.snapshot).toHaveBeenCalledTimes(1);
    h.changed({ profile: "profile-a", space: "space-a" });
    expect(h.snapshot).toHaveBeenCalledTimes(2);
    h.reads[1]!.resolve(snapshot([]));
    await flush();
    expect(h.feed.state.searches).toEqual([]);
  });

  it("drops what it held when the profile or space changes, and a late read for the old scope", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.feed.follow("profile-b", "space-a");
    expect(h.feed.state.scope).toBeNull();
    h.reads[0]!.resolve(snapshot([vercel()]));
    await flush();
    expect(h.feed.state.searches).toEqual([]);
    h.reads[1]!.resolve({ ...snapshot([vercel()]), profile: "profile-b" });
    await flush();
    expect(h.feed.state.scope).toEqual({ profile: "profile-b", space: "space-a" });
    expect(h.feed.state.searches).toHaveLength(1);
  });

  it("refuses a snapshot for another scope, and says when native could not answer", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.reads[0]!.resolve({ ...snapshot([vercel()]), space: "space-z" });
    await flush();
    expect(h.feed.state).toMatchObject({ searches: [], unavailable: false });
    h.feed.refresh();
    h.reads[1]!.resolve(null);
    await flush();
    expect(h.feed.state.unavailable).toBe(true);
  });

  it("drops a late change for a forgotten search, or for a map it no longer has", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.reads[0]!.resolve(snapshot([vercel()]));
    await flush();
    const before = h.feed.state;
    h.map(change(3, 4, "q-gone", "map-q-gone"));
    h.map(change(3, 4, "q-vercel", "map-other"));
    expect(h.feed.state).toBe(before);
    h.feed.refresh();
    h.reads[1]!.resolve(snapshot([]));
    await flush();
    h.map(change(5, 4));
    expect(h.feed.state.maps.size).toBe(0);
  });

  it("stops listening, and holds nothing, once stopped", async () => {
    const h = harness();
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.reads[0]!.resolve(snapshot([vercel()]));
    await flush();
    h.feed.stop();
    expect(h.feed.state.searches).toEqual([]);
    h.map(change(3, 4));
    expect(h.feed.state.maps.size).toBe(0);
  });
});

it("accepts a new desk and its unsaved and failed search flags only from the scoped snapshot", async () => {
  const h = harness();
  h.feed.follow("profile-a", "space-a");
  await h.feed.start();
  const snapshotFor = (id: string) => ({
    ...snapshot([{ ...vercel(), unsaved: true, failed: false }]),
    desk: { id, pages: [], pictures_dropped: false, held: 0, unreadable: 0, assets: [] },
  });
  h.reads[0]!.resolve(snapshotFor("desk-a"));
  await flush();
  expect(h.feed.state.desk?.id).toBe("desk-a");
  expect(h.feed.state.searches[0]?.unsaved).toBe(true);
  h.feed.refresh();
  h.reads[1]!.resolve({ ...snapshotFor("desk-away"), space: "space-away" });
  await flush();
  expect(h.feed.state.desk?.id).toBe("desk-a");
  h.feed.refresh();
  h.reads[2]!.resolve({
    ...snapshotFor("desk-b"),
    searches: [{ ...vercel(), failed: true }],
  });
  await flush();
  expect(h.feed.state.desk?.id).toBe("desk-b");
  expect(h.feed.state.searches[0]?.failed).toBe(true);
});

it("releases the replay history while keeping the current projection and sequence", async () => {
  const h = harness();
  h.feed.follow("profile-a", "space-a");
  await h.feed.start();
  const search = vercel();
  h.reads[0]!.resolve(snapshot([search]));
  await flush();
  expect(search.map!.changes).toHaveLength(2);
  expect(h.feed.state.searches[0]!.map!.changes).toHaveLength(0);
  expect(h.rows()).toBe(1);
  h.map(change(3, 5));
  expect(h.rows()).toBe(5);
});

it("coalesces a refresh burst and resynchronizes an overflowing event queue", async () => {
  const h = harness();
  h.feed.follow("profile-a", "space-a");
  await h.feed.start();
  for (let seq = 1; seq <= 64; ++seq) h.map(change(seq, 1));
  h.reads[0]!.resolve(snapshot([vercel()]));
  await flush();
  expect(h.snapshot).toHaveBeenCalledTimes(1);
  expect(h.feed.state.maps.get("q-vercel")?.seq).toBe(64);
  h.feed.refresh();
  for (let seq = 65; seq < 130; ++seq) h.map(change(seq, 2));
  for (let i = 0; i < 20; ++i) h.feed.refresh();
  expect(h.snapshot).toHaveBeenCalledTimes(2);
  h.reads[1]!.resolve(snapshot([]));
  await flush();
  expect(h.snapshot).toHaveBeenCalledTimes(3);
  expect(h.rows()).toBe(1);
  h.map(change(131, 3));
  h.reads[2]!.resolve(snapshot([vercel()]));
  await flush();
  expect(h.rows()).toBe(3);
});

it("releases a partial registration and retries only on demand", async () => {
  const remove = vi.fn();
  const read = vi.fn(async () => snapshot([vercel()]));
  const onChanged = vi.fn(async () => () => {}).mockRejectedValueOnce(new Error("offline"));
  const feed = new HomeFeed(
    { snapshot: read, map: async () => null, onMap: async () => remove, onChanged },
    () => {},
  );
  feed.follow("profile-a", "space-a");
  await feed.start();
  expect(remove).toHaveBeenCalledOnce();
  expect(read).not.toHaveBeenCalled();
  expect(feed.state.unavailable).toBe(true);
  feed.refresh();
  await flush();
  expect(read).toHaveBeenCalledOnce();
  expect(feed.state.searches).toHaveLength(1);
});

it("drops listeners that finish registering after a restart", async () => {
  const stale = vi.fn();
  const live = vi.fn();
  let resolve!: (remove: () => void) => void;
  const onMap = vi
    .fn(async (): Promise<() => void> => live)
    .mockImplementationOnce(
      () =>
        new Promise((done) => {
          resolve = done;
        }),
    );
  const read = vi.fn(async () => snapshot([]));
  const feed = new HomeFeed(
    { snapshot: read, map: async () => null, onMap, onChanged: async () => () => {} },
    () => {},
  );
  const first = feed.start();
  feed.stop();
  feed.follow("profile-a", "space-a");
  await feed.start();
  resolve(stale);
  await first;
  expect(stale).toHaveBeenCalledOnce();
  expect(live).not.toHaveBeenCalled();
  expect(read).toHaveBeenCalledOnce();
  feed.stop();
  expect(live).toHaveBeenCalledOnce();
});

describe("folded maps", () => {
  const list = Array.from({ length: 8 }, (_, rank) => dest(`page${rank}`, rank));
  const full = (id: string, live = false) =>
    wireSearch({
      id,
      text: id,
      at: 1,
      kind: "place",
      live,
      changes: [destinations(1, list), ended(2)],
    });
  const light = (id: string) => {
    const search = full(id);
    return {
      ...search,
      map: { ...search.map!, light: true, changes: [destinations(1, list.slice(0, 4)), ended(2)] },
    };
  };
  const whole = (id: string): HomeMapV1_Serialize => ({ ...full(id).map! });
  const named = (h: ReturnType<typeof harness>, id: string) =>
    h.feed.state.maps.get(id)?.destinations?.length ?? null;
  const ready = async (
    h: ReturnType<typeof harness>,
    searches: HomeSearchV1_Serialize[] = [light("q-a"), light("q-b")],
  ) => {
    h.feed.follow("profile-a", "space-a");
    await h.feed.start();
    h.reads[0]!.resolve(snapshot(searches));
    await flush();
  };

  it("holds a folded map light, asks for it whole as it opens and lets it go light as it folds", async () => {
    const h = harness();
    await ready(h);
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
    expect(named(h, "q-a")).toBe(4);
    expect(h.asks).toHaveLength(0);
    h.feed.show(["q-a"]);
    expect(h.asks).toMatchObject([{ search: "q-a", map: "map-q-a", light: false }]);
    h.asks[0]!.resolve(whole("q-a"));
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(false);
    expect(named(h, "q-a")).toBe(8);
    expect(h.feed.state.maps.get("q-b")?.light).toBe(true);
    h.feed.show([]);
    expect(h.asks[1]).toMatchObject({ search: "q-a", light: true });
    h.asks[1]!.resolve(light("q-a").map);
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
    expect(named(h, "q-a")).toBe(4);
  });

  it("names the maps drawn open when it reads Home again", async () => {
    const h = harness();
    await ready(h);
    h.feed.show(["q-b"]);
    h.asks[0]!.resolve(whole("q-b"));
    await flush();
    h.feed.refresh();
    expect(h.snapshot).toHaveBeenLastCalledWith(["q-b"]);
  });

  it("refuses a whole map that answers for a scope or read it no longer shows", async () => {
    const h = harness();
    await ready(h);
    h.feed.show(["q-a"]);
    h.feed.refresh();
    h.asks[0]!.resolve(whole("q-a"));
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
    h.reads[1]!.resolve(snapshot([light("q-a"), light("q-b")]));
    await flush();
    // The read asked for it whole and native sent it light: it is asked for again.
    expect(h.asks.at(-1)).toMatchObject({ search: "q-a", light: false });
    h.feed.follow("profile-b", "space-a");
    h.asks.at(-1)!.resolve(whole("q-a"));
    await flush();
    expect(h.feed.state.maps.size).toBe(0);
  });

  it("keeps only the newest request for a map, and what streamed while it was out", async () => {
    const h = harness();
    await ready(h, [light("q-a")]);
    h.feed.show(["q-a"]);
    h.feed.show([]);
    h.feed.show(["q-a"]);
    expect(h.asks).toHaveLength(2);
    h.map({ map: "map-q-a", search: "q-a", change: glanced(3, list[6]!.id) });
    h.asks[0]!.resolve(whole("q-a"));
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
    h.asks[1]!.resolve(whole("q-a"));
    await flush();
    const map = h.feed.state.maps.get("q-a");
    expect(map?.light).toBe(false);
    expect(map?.glances.has(list[6]!.id)).toBe(true);
    expect(map?.seq).toBe(3);
  });

  it("refuses an answer a newer request replaced, or one for another map", async () => {
    const h = harness();
    await ready(h, [light("q-a")]);
    h.feed.show(["q-a"]);
    h.asks[0]!.resolve({ ...whole("q-a"), id: "map-other" });
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
    h.feed.show([]);
    h.feed.show(["q-b"]);
    h.feed.show(["q-a"]);
    expect(h.asks.at(-1)).toMatchObject({ search: "q-a", light: false });
    h.asks.at(-1)!.resolve(null);
    await flush();
    expect(h.feed.state.maps.get("q-a")?.light).toBe(true);
  });

  it("lets a light map take only its end from the stream", async () => {
    const h = harness();
    await ready(h, [
      {
        ...light("q-a"),
        map: { ...light("q-a").map, live: true, changes: [destinations(1, list.slice(0, 4))] },
      },
    ]);
    const before = h.feed.state.maps.get("q-a");
    h.map({ map: "map-q-a", search: "q-a", change: destinations(3, list) });
    expect(h.feed.state.maps.get("q-a")).toBe(before);
    h.map({ map: "map-q-a", search: "q-a", change: ended(4) });
    expect(h.feed.state.maps.get("q-a")?.end).not.toBeNull();
    expect(named(h, "q-a")).toBe(4);
  });

  it("folds a map still reading only once it ends", async () => {
    const h = harness();
    const reading = full("q-a", true);
    await ready(h, [{ ...reading, map: { ...reading.map!, changes: [destinations(1, list)] } }]);
    h.feed.show(["q-a"]);
    h.feed.show([]);
    expect(h.asks).toHaveLength(0);
    h.map({ map: "map-q-a", search: "q-a", change: ended(3) });
    expect(h.asks).toMatchObject([{ search: "q-a", light: true }]);
  });
});
