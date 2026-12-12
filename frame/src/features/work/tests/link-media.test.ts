import { expect, test } from "vitest";
import { linkVideo, youtubeId, youtubeThumbnail } from "../lib/link-media";
import { environmentItems } from "../lib/project-environment";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import type { MediaAssetV1 } from "$domain/resources";

test("a video id comes from YouTube watch, short and shortened addresses", () => {
  const id = "dQw4w9WgXcQ";
  expect(youtubeId(`https://www.youtube.com/watch?v=${id}&t=4`)).toBe(id);
  expect(youtubeId(`https://m.youtube.com/watch?v=${id}`)).toBe(id);
  expect(youtubeId(`https://youtu.be/${id}?si=x`)).toBe(id);
  expect(youtubeId(`https://youtube.com/shorts/${id}`)).toBe(id);
  expect(youtubeId("https://www.youtube.com/@channel")).toBeNull();
  expect(youtubeId(`https://notyoutube.com/watch?v=${id}`)).toBeNull();
  expect(youtubeId("https://youtu.be/short")).toBeNull();
});

test("a shared live video and a single-video embed use the same poster and keep their start", () => {
  const id = "dQw4w9WgXcQ";
  for (const url of [
    `https://www.youtube.com/live/${id}?si=share&t=1m30s`,
    `https://youtube.com/embed/${id}?start=90`,
  ]) {
    expect(youtubeId(url)).toBe(id);
    expect(youtubeThumbnail(url)).toBe(`https://i.ytimg.com/vi/${id}/hqdefault.jpg`);
    expect(linkVideo("link", url)).toMatchObject({ url, provider: "youtube", startSecs: 90 });
  }
});

test("channel and playlist embeds stay ordinary links even when their names look like video ids", () => {
  for (const url of [
    "https://www.youtube.com/embed/videoseries?list=PLabcdefghijk",
    "https://www.youtube.com/embed/live_stream?channel=some-channel",
    "https://www.youtube.com/live/",
    "https://www.youtube.com/live//dQw4w9WgXcQ",
    "https://www.youtube.com/live/dQw4w9WgXcQ/other",
    "https://www.youtube.com/embed/short",
    "https://youtube.com.example/embed/dQw4w9WgXcQ",
  ]) {
    expect(linkVideo("link", url)).toBeNull();
    expect(youtubeThumbnail(url)).toBeNull();
  }
});

test("a video link keeps its start up to Work's playback limit", () => {
  const url = "https://youtube.com/embed/dQw4w9WgXcQ";
  expect(linkVideo("link", `${url}?start=86400`)).toMatchObject({ startSecs: 86_400 });
  expect(linkVideo("link", `${url}?start=86401`)).not.toHaveProperty("startSecs");
});

test("a timestamp outside the integer range cannot become a playback position", () => {
  const url = `https://youtu.be/dQw4w9WgXcQ?start=${"9".repeat(340)}`;
  expect(linkVideo("link", url)).not.toHaveProperty("startSecs");
});

test("a link's admitted picture is its image, never a media card of its own", () => {
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    profile: "p",
    id: "env",
    space: "s",
    title: "T",
    revision: "2",
    lifecycle: "active",
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
    elements: [
      {
        id: "link",
        area: null,
        reference: { kind: "link", url: "https://youtu.be/x", title: "v" },
      },
      { id: "picture", area: null, reference: { kind: "resource", resource: "r" } },
    ],
    relations: [{ id: "u", from: "link", to: "picture", kind: "uses", origin: { kind: "user" } }],
  };
  const asset: MediaAssetV1 = {
    version: 1,
    kind: "image",
    mime: "image/jpeg",
    bytes: 1,
    digest: "f".repeat(64),
    name: "hqdefault.jpg",
    origin: { kind: "imported" },
  };
  const items = environmentItems(snapshot, [], [], new Map(), new Map([["r", asset]]));
  expect(items.map((item) => item.id)).toEqual(["link"]);
  expect(items[0]!.image).toEqual({ profile: "p", digest: "f".repeat(64) });
});

test("a pasted YouTube link becomes the video it is, starting where it points", () => {
  const poster = { src: "zephium-media://p/d", width: 480, height: 360 };
  expect(
    linkVideo("e1", "https://youtu.be/dQw4w9WgXcQ?t=1m30s", { title: "Talk", poster }),
  ).toEqual({
    kind: "media",
    id: "e1",
    media: "video",
    url: "https://youtu.be/dQw4w9WgXcQ?t=1m30s",
    provider: "youtube",
    title: "Talk",
    poster,
    startSecs: 90,
  });
  expect(linkVideo("e2", "https://example.com/watch?v=dQw4w9WgXcQ")).toBeNull();
});

test("a video link's picture is the poster its video host serves, and nothing else's is", () => {
  const id = "dQw4w9WgXcQ";
  expect(youtubeThumbnail(`https://youtu.be/${id}?t=3`)).toBe(
    `https://i.ytimg.com/vi/${id}/hqdefault.jpg`,
  );
  expect(youtubeThumbnail("https://www.youtube.com/@channel")).toBeNull();
  expect(youtubeThumbnail("https://example.com/video.mp4")).toBeNull();
});

test("a pasted video's card says the video's name when one is known, never the bare host", () => {
  const url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
  const snapshot = (title: string): WorkEnvironmentSnapshot => ({
    version: 1,
    profile: "p",
    id: "env",
    space: "s",
    title: "T",
    revision: "1",
    lifecycle: "active",
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
    elements: [{ id: "link", area: null, reference: { kind: "link", url, title } }],
  });
  const video = (title: string) => {
    const [item] = environmentItems(snapshot(title), [], [], new Map());
    return item?.object?.view.kind === "media" ? item.object.view : undefined;
  };
  expect(video("youtube.com")?.title).toBeUndefined();
  expect(video("www.youtube.com")?.title).toBeUndefined();
  expect(video("A talk on canvases")?.title).toBe("A talk on canvases");
});
