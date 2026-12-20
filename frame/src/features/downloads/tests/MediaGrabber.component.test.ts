import { afterEach, expect, inject, test } from "vitest";
import { userEvent } from "vitest/browser";

declare module "vitest" {
  export interface ProvidedContext {
    mediaGrabberRuntime: string;
  }
}

type Drained = {
  media: {
    url: string;
    site: string;
    title: string | null;
    thumbnail: string | null;
  }[];
  intents: {
    kind: "quick" | "picker";
    media: { url: string; title: string | null; images: string[] };
  }[];
};
type Grabber = { drain: (show: boolean) => string };

let counter = 0;
const live: Grabber[] = [];

/**
 * Runs the page script as WebView2 would, in this document. Two test-only
 * substitutions: a unique key per case, and the page address the script reads
 * (the browser always leaves it null). The top-frame guard is lifted because
 * the test runner itself is framed.
 */
function install(href: string): Grabber {
  counter += 1;
  const key = `__zephium_mg_test_${counter}`;
  const source = inject("mediaGrabberRuntime")
    .replace("__ZEPHIUM_MG_KEY__", key)
    .replace("/*__ZEPHIUM_MG_PAGE__*/ null", JSON.stringify(href))
    .replace("if (globalThis.top !== globalThis) return;", "");
  Function(source)();
  const grabber = (globalThis as unknown as Record<string, Grabber | undefined>)[key];
  if (!grabber) throw new Error("the grabber did not install");
  live.push(grabber);
  return grabber;
}

function drain(grabber: Grabber, show = true): Drained {
  return JSON.parse(grabber.drain(show)) as Drained;
}

function video(width: number, height: number, attrs: Record<string, string> = {}) {
  const element = document.createElement("video");
  element.style.cssText = `display:block;width:${width}px;height:${height}px;margin:40px 0 0 40px`;
  for (const [name, value] of Object.entries(attrs)) element.setAttribute(name, value);
  return element;
}

function mount(html: string | HTMLElement) {
  const holder = document.createElement("div");
  holder.dataset.mgFixture = "";
  if (typeof html === "string") holder.innerHTML = html;
  else holder.append(html);
  document.body.append(holder);
  return holder;
}

function pill() {
  const hosts = [...document.querySelectorAll<HTMLElement>("zephium-media-grabber")];
  return hosts.find((host) => host.hasAttribute("data-on")) ?? null;
}

function pillOffset(host: HTMLElement) {
  const match = /translate\((-?\d+)px, (-?\d+)px\)/.exec(host.style.transform);
  return match ? { x: Number(match[1]), y: Number(match[2]) } : null;
}

afterEach(() => {
  for (const grabber of live.splice(0)) grabber.drain(false);
  for (const node of document.querySelectorAll("[data-mg-fixture], zephium-media-grabber"))
    node.remove();
});

test("finds a YouTube watch video under its canonical address", () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s");
  mount(video(640, 360));
  const { media } = drain(grabber);
  expect(media).toHaveLength(1);
  expect(media[0]).toMatchObject({
    url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
    site: "youtube",
  });
});

test("finds YouTube Shorts and anchors the pill top-left", async () => {
  const grabber = install("https://www.youtube.com/shorts/abcdefghijk");
  const player = video(300, 520);
  mount(player);
  drain(grabber);
  expect(drain(grabber).media[0]?.url).toBe("https://www.youtube.com/shorts/abcdefghijk");
  await userEvent.hover(player);
  const host = pill();
  expect(host).not.toBeNull();
  const rect = player.getBoundingClientRect();
  expect(pillOffset(host!)?.x).toBe(Math.round(rect.left + 12));
  expect(pillOffset(host!)?.y).toBe(Math.round(rect.top + 12));
});

test("anchors the pill top-right on a landscape YouTube player", async () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
  const player = video(640, 360);
  mount(player);
  drain(grabber);
  await userEvent.hover(player);
  const host = pill();
  expect(host).not.toBeNull();
  const rect = player.getBoundingClientRect();
  const x = pillOffset(host!)?.x ?? 0;
  expect(x).toBeGreaterThan(rect.left + rect.width / 2);
  expect(x).toBeLessThanOrEqual(Math.round(rect.right - 12));
});

test("resolves the exact TikTok post of a feed card", () => {
  const grabber = install("https://www.tiktok.com/foryou");
  const card = mount(
    `<article><a href="/@maker/video/7300000000000000001">post</a><div><div id="slot"></div></div></article>`,
  );
  card.querySelector("#slot")!.append(video(320, 560));
  expect(drain(grabber).media[0]).toMatchObject({
    url: "https://www.tiktok.com/@maker/video/7300000000000000001",
    site: "tiktok",
  });
});

test("finds an Instagram reel", () => {
  const grabber = install("https://www.instagram.com/reel/C1abcDEF234/");
  mount(video(360, 640));
  expect(drain(grabber).media[0]).toMatchObject({
    url: "https://www.instagram.com/reel/C1abcDEF234/",
    site: "instagram",
  });
});

test("finds a Facebook watch video", () => {
  const grabber = install("https://www.facebook.com/watch/?v=1234567890");
  mount(video(640, 360));
  expect(drain(grabber).media[0]).toMatchObject({
    url: "https://www.facebook.com/watch/?v=1234567890",
    site: "facebook",
  });
});

test("offers a plain HTML5 video file directly", () => {
  const grabber = install("https://example.com/article");
  mount(video(480, 270, { src: "https://cdn.example.com/clip.mp4", preload: "none" }));
  expect(drain(grabber).media[0]).toMatchObject({
    url: "https://cdn.example.com/clip.mp4",
    site: "video",
  });
});

test("ignores videos smaller than 240×140", () => {
  const grabber = install("https://example.com/article");
  mount(video(200, 120, { src: "https://cdn.example.com/tiny.mp4", preload: "none" }));
  expect(drain(grabber).media).toEqual([]);
});

test("keeps the pill hidden while the Space turns it off", async () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
  const player = video(640, 360);
  mount(player);
  drain(grabber, false);
  await userEvent.hover(player);
  expect(pill()).toBeNull();
});

test("the Download half asks for a quick download, the ▾ half for the picker", async () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
  // Narrow enough to sit inside the test runner's viewport.
  const player = video(320, 180);
  mount(player);
  drain(grabber);
  await userEvent.hover(player);
  const host = pill();
  expect(host).not.toBeNull();
  const box = host!.getBoundingClientRect();
  await userEvent.click(host!, { position: { x: 24, y: Math.round(box.height / 2) } });
  let drained = drain(grabber);
  expect(drained.intents.map((intent) => intent.kind)).toEqual(["quick"]);
  expect(drained.intents[0]?.media.url).toBe("https://www.youtube.com/watch?v=dQw4w9WgXcQ");

  await userEvent.hover(player);
  const again = pill()!;
  const width = again.getBoundingClientRect().width;
  // ▾ sits just before the 22px hide button at the end of the pill.
  await userEvent.click(again, { position: { x: Math.round(width - 22 - 14), y: 15 } });
  drained = drain(grabber);
  expect(drained.intents.map((intent) => intent.kind)).toEqual(["picker"]);
});

test("a press the page forges never becomes an intent", async () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
  // Narrow enough to sit inside the test runner's viewport.
  const player = video(320, 180);
  mount(player);
  drain(grabber);
  await userEvent.hover(player);
  const host = pill()!;
  host.dispatchEvent(new MouseEvent("click", { bubbles: true, composed: true }));
  expect(drain(grabber).intents).toEqual([]);
});

/** A feed's gesture layer: sits over the player and takes every pointer event. */
function overlay() {
  const layer = document.createElement("div");
  layer.style.cssText = "position:absolute;inset:0;z-index:5;background:transparent";
  return layer;
}

function nest(depth: number, leaf: HTMLElement) {
  let node: HTMLElement = leaf;
  for (let i = 0; i < depth; i += 1) {
    const wrap = document.createElement("div");
    wrap.append(node);
    node = wrap;
  }
  return node;
}

test("a TikTok For You card with no link resolves its own post and shows the pill unhovered", () => {
  const grabber = install("https://www.tiktok.com/foryou");
  const card = document.createElement("div");
  card.dataset.e2e = "recommend-list-item-container";
  card.style.position = "relative";
  card.innerHTML = `<span data-e2e="video-author-uniqueid">maker.one</span>`;
  const wrapper = document.createElement("div");
  wrapper.id = "xgwrapper-0-7350000000000000123";
  wrapper.append(video(300, 520));
  card.append(wrapper, overlay());
  mount(card);
  const { media } = drain(grabber);
  expect(media[0]).toMatchObject({
    url: "https://www.tiktok.com/@maker.one/video/7350000000000000123",
    site: "tiktok",
  });
  // No pointer, no play event: the card in view carries the pill, top-left.
  const host = pill();
  expect(host).not.toBeNull();
  const rect = wrapper.querySelector("video")!.getBoundingClientRect();
  expect(pillOffset(host!)?.x).toBe(Math.round(rect.left + 12));
});

test("a TikTok card never borrows the next card's address", () => {
  const grabber = install("https://www.tiktok.com/");
  const holder = mount(`
    <div data-e2e="recommend-list-item-container" id="one"><div id="xgwrapper-0-7350000000000000111"></div></div>
    <div data-e2e="recommend-list-item-container"><a href="/@other/video/7350000000000000999">next</a></div>`);
  holder.querySelector("#xgwrapper-0-7350000000000000111")!.append(video(300, 520));
  expect(drain(grabber).media.map((item) => item.url)).toEqual([
    "https://www.tiktok.com/@_/video/7350000000000000111",
  ]);
});

test("an Instagram feed video deep inside its post resolves the post's permalink", () => {
  const grabber = install("https://www.instagram.com/");
  const article = document.createElement("article");
  article.style.position = "relative";
  article.innerHTML = `<header><a href="/maker/">maker</a></header>`;
  article.append(nest(20, video(400, 400)), overlay());
  const footer = document.createElement("div");
  footer.innerHTML = `<a href="/p/C1abcDEF234/"><time datetime="2026-12-01">1d</time></a>`;
  article.append(footer);
  mount(article);
  expect(drain(grabber).media[0]).toMatchObject({
    url: "https://www.instagram.com/p/C1abcDEF234/",
    site: "instagram",
  });
  expect(pill()).not.toBeNull();
});

test("an Instagram photo post offers its photo, not an avatar", () => {
  const grabber = install("https://www.instagram.com/");
  const article = document.createElement("article");
  const avatar = document.createElement("img");
  avatar.alt = "maker's profile picture";
  avatar.style.cssText = "display:block;width:32px;height:32px";
  const photo = document.createElement("img");
  photo.alt = "Sunset over the bay";
  photo.style.cssText = "display:block;width:400px;height:400px";
  // The CDN address the page shows; standing in for currentSrc keeps the test offline.
  Object.defineProperty(photo, "currentSrc", {
    value: "https://scontent-sin6-1.cdninstagram.com/v/t51/123_n.jpg?stp=x",
  });
  article.append(avatar, nest(16, photo));
  const footer = document.createElement("div");
  footer.innerHTML = `<a href="/p/CphotoPost1/"><time>2h</time></a>`;
  article.append(footer);
  mount(article);
  expect(drain(grabber).media[0]).toEqual({
    url: "https://www.instagram.com/p/CphotoPost1/",
    site: "instagram",
    title: "Sunset over the bay",
    thumbnail: "https://scontent-sin6-1.cdninstagram.com/v/t51/123_n.jpg?stp=x",
  });
  // A photo post's pill sits top-right, inside the photo.
  const rect = photo.getBoundingClientRect();
  expect(pillOffset(pill()!)?.x ?? 0).toBeGreaterThan(rect.left + rect.width / 2);
});

test("an Instagram photo from anywhere but its CDN is not offered", () => {
  const grabber = install("https://www.instagram.com/");
  const article = document.createElement("article");
  const photo = document.createElement("img");
  photo.style.cssText = "display:block;width:400px;height:400px";
  Object.defineProperty(photo, "currentSrc", { value: "https://evil.example/123.jpg" });
  article.append(photo);
  mount(article);
  expect(drain(grabber).media).toEqual([]);
});

test("Instagram Reels resolve the reel the page shows", () => {
  const grabber = install("https://www.instagram.com/reels/C9reelCode1/");
  const slide = document.createElement("div");
  slide.style.position = "relative";
  slide.append(video(360, 640), overlay());
  mount(slide);
  expect(drain(grabber).media[0]?.url).toBe("https://www.instagram.com/reel/C9reelCode1/");
  const rect = slide.querySelector("video")!.getBoundingClientRect();
  expect(pillOffset(pill()!)?.x).toBe(Math.round(rect.left + 12));
});

test("a YouTube SPA page is named by its own title, not the site's", () => {
  const previous = document.title;
  try {
    document.title = "YouTube";
    const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    const holder = mount(
      `<ytd-watch-metadata><h1><yt-formatted-string>Never Gonna Give You Up</yt-formatted-string></h1></ytd-watch-metadata>`,
    );
    holder.append(video(640, 360));
    expect(drain(grabber).media[0]?.title).toBe("Never Gonna Give You Up");
    holder.querySelector("ytd-watch-metadata")!.remove();
    document.title = "(3) About You - YouTube";
    expect(drain(grabber).media[0]?.title).toBe("About You");
    document.title = "YouTube";
    expect(drain(grabber).media[0]?.title).toBeNull();
  } finally {
    document.title = previous;
  }
});

test("the pill is styled without a style element, so a page's CSP cannot strip it", () => {
  const grabber = install("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
  mount(video(320, 180));
  drain(grabber);
  const host = pill()!;
  expect(host.style.getPropertyValue("position")).toBe("fixed");
  expect(host.style.getPropertyPriority("position")).toBe("important");
});

/** An image the page shows from `src`, without loading it (tests stay offline). */
function photo(src: string, width = 400, height = 400, alt = "") {
  const img = document.createElement("img");
  img.alt = alt;
  img.style.cssText = `display:block;width:${width}px;height:${height}px`;
  Object.defineProperty(img, "currentSrc", { value: src });
  return img;
}

/** Instagram's action row: Like, Comment, Share (each an svg in a role=button). */
function actionRow(shareLabel = "Share") {
  const row = document.createElement("section");
  row.style.cssText = "display:flex;gap:8px;color:rgb(10, 20, 30)";
  for (const label of ["Like", "Comment", shareLabel]) {
    const wrap = document.createElement("span");
    wrap.innerHTML = `<div role="button" tabindex="0"><svg aria-label="${label}" width="24" height="24" viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/></svg></div>`;
    row.append(wrap);
  }
  return row;
}

function carousel(count: number) {
  const article = document.createElement("article");
  const header = document.createElement("header");
  header.innerHTML = `<a href="/maker.one/"><span>maker.one</span></a>`;
  header.append(
    photo("https://scontent.cdninstagram.com/v/avatar.jpg", 32, 32, "maker.one's profile picture"),
  );
  const list = document.createElement("ul");
  list.style.cssText =
    "display:flex;overflow:hidden;width:400px;list-style:none;margin:0;padding:0";
  for (let i = 1; i <= count; i += 1) {
    const li = document.createElement("li");
    li.style.cssText = "flex:none";
    li.append(photo(`https://scontent.cdninstagram.com/v/t51/slide${i}_n.jpg?stp=dst`));
    list.append(li);
  }
  const caption = document.createElement("h1");
  caption.textContent = "Ten photos from the coast";
  const footer = document.createElement("div");
  footer.innerHTML = `<a href="/p/Ccarousel10/"><time>3h</time></a>`;
  article.append(header, nest(12, list), actionRow(), caption, footer);
  return article;
}

function inlineButton() {
  return document.querySelector<HTMLElement>("zephium-post-download");
}

test("an Instagram post gets its Download button right beside Share", () => {
  const grabber = install("https://www.instagram.com/");
  const article = carousel(4);
  mount(article);
  drain(grabber);
  const own = inlineButton();
  expect(own).not.toBeNull();
  const share = article.querySelector('svg[aria-label="Share"]')!.closest("span")!;
  expect(share.nextElementSibling).toBe(own);
  // It takes the action row's own colour, so it reads in light and dark.
  expect(own!.style.getPropertyValue("color")).toBe("rgb(10, 20, 30)");
  // One per post, however often the host polls.
  drain(grabber);
  drain(grabber);
  expect(document.querySelectorAll("zephium-post-download")).toHaveLength(1);
  // The post's media keep no floating pill on top of the row's button.
  expect(pill()).toBeNull();
});

test("one press beside Share saves every slide of a carousel of more than three", async () => {
  const grabber = install("https://www.instagram.com/");
  mount(carousel(10));
  drain(grabber);
  await userEvent.click(inlineButton()!);
  const { intents } = drain(grabber);
  expect(intents).toHaveLength(1);
  expect(intents[0]).toMatchObject({
    kind: "quick",
    media: {
      url: "https://www.instagram.com/p/Ccarousel10/",
      title: "Ten photos from the coast",
    },
  });
  expect(intents[0]!.media.images).toEqual(
    Array.from(
      { length: 10 },
      (_, i) => `https://scontent.cdninstagram.com/v/t51/slide${i + 1}_n.jpg?stp=dst`,
    ),
  );
});

test("Instagram in Indonesian finds Bagikan, and a forged press is ignored", () => {
  const grabber = install("https://www.instagram.com/");
  const article = carousel(2);
  article.querySelector('svg[aria-label="Share"]')!.setAttribute("aria-label", "Bagikan");
  mount(article);
  drain(grabber);
  const own = inlineButton()!;
  expect(own).not.toBeNull();
  own.dispatchEvent(new MouseEvent("click", { bubbles: true, composed: true }));
  expect(drain(grabber).intents).toEqual([]);
});

test("the button beside Share leaves while the Space turns the grabber off", () => {
  const grabber = install("https://www.instagram.com/");
  mount(carousel(2));
  drain(grabber);
  expect(inlineButton()!.style.getPropertyValue("display")).toBe("inline-flex");
  drain(grabber, false);
  expect(inlineButton()!.style.getPropertyValue("display")).toBe("none");
});

test("a TikTok card is named by its caption, never the site's slogan", () => {
  const previous = document.title;
  try {
    document.title = "TikTok - Make Your Day";
    const grabber = install("https://www.tiktok.com/foryou");
    const card = document.createElement("div");
    card.dataset.e2e = "recommend-list-item-container";
    card.innerHTML = `<div data-e2e="video-desc">Sunset run at the beach #fyp</div><span data-e2e="video-author-uniqueid">maker.one</span>`;
    const wrapper = document.createElement("div");
    wrapper.id = "xgwrapper-0-7350000000000000123";
    wrapper.append(video(300, 520));
    card.append(wrapper);
    mount(card);
    expect(drain(grabber).media[0]?.title).toBe("Sunset run at the beach #fyp");
    card.querySelector("[data-e2e='video-desc']")!.remove();
    expect(drain(grabber).media[0]?.title).toBe("@maker.one on TikTok");
  } finally {
    document.title = previous;
  }
});

test("a TikTok photo post keeps its top-left pill and saves every photo", async () => {
  const grabber = install("https://www.tiktok.com/foryou");
  const card = document.createElement("div");
  card.dataset.e2e = "recommend-list-item-container";
  card.style.position = "relative";
  card.innerHTML = `<a href="/@maker.one/photo/7350000000000000777">post</a><div data-e2e="video-desc">Five frames</div>`;
  const swiper = document.createElement("div");
  swiper.className = "swiper";
  for (let i = 1; i <= 5; i += 1)
    swiper.append(photo(`https://p16-sign-sg.tiktokcdn.com/obj/photo${i}.jpeg?x=1`, 300, 400));
  card.append(swiper, overlay());
  mount(card);
  drain(grabber);
  const host = pill();
  expect(host).not.toBeNull();
  const first = swiper.firstElementChild!.getBoundingClientRect();
  expect(pillOffset(host!)?.x).toBe(Math.round(first.left + 12));
  const box = host!.getBoundingClientRect();
  await userEvent.click(host!, { position: { x: 24, y: Math.round(box.height / 2) } });
  const { intents } = drain(grabber);
  expect(intents[0]?.media.url).toBe("https://www.tiktok.com/@maker.one/photo/7350000000000000777");
  expect(intents[0]?.media.title).toBe("Five frames");
  expect(intents[0]?.media.images).toHaveLength(5);
});

test("an Instagram post without an action row keeps the floating pill", () => {
  const grabber = install("https://www.instagram.com/p/Cembed0001/embed/");
  const article = document.createElement("article");
  article.append(video(400, 400));
  mount(article);
  drain(grabber);
  expect(inlineButton()).toBeNull();
  expect(pill()).not.toBeNull();
});
