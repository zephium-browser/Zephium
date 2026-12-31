// One of the page's own pictures, brought before everything else on it at the
// size its pixels are for. -1: it has none at that address. 0: it is coming.
((wanted, at, side) => {
  const key = Symbol.for("picture-before");
  const full = (value) => {
    try {
      return new URL(value, document.baseURI).href;
    } catch {
      return "";
    }
  };
  const all = (words) => (words || "").split(/\s+/).map((word) => full(word.replace(/,$/, "")));
  const shown = (el) => [full(el.currentSrc), ...["src", "srcset"].flatMap((name) => all(el.getAttribute(name)))];
  // A page of results keeps what is not in view in lists, by the picture's name.
  const lists = ["ldi", "pim", "ldilf"].map((name) => globalThis.google?.[name]);
  const kept = (el) => [
    ...all(el.dataset.src),
    ...all(el.dataset.srcset),
    ...lists.map((list) => full(el.id && list?.[el.id])),
  ];
  const parts = (img) => [img, ...(img.closest("picture")?.querySelectorAll("source") ?? [])];
  const find = (url) => {
    const images = [...document.images];
    const by = (names) => images.find((img) => parts(img).some((el) => names(el).includes(url)));
    let img = by(shown);
    if (!img) {
      img = by(kept);
      if (!img) return null;
      // Nobody looks at the page, so what loads it in view may never run.
      img.removeAttribute("srcset");
      img.src = url;
    } else if (img.srcset) {
      // The page has it in several sizes, and this is how wide it gets.
      img.sizes = `${side * 2}px`;
    }
    img.loading = "eager";
    img.decoding = "sync";
    return img;
  };
  const held = (document[key] ??= { box: document.createElement("div"), images: wanted.map(find) });
  const img = held.images[at];
  if (!img) return -1;
  if (!img.complete) return 0;
  const long = Math.max(img.naturalWidth, img.naturalHeight);
  if (!long) return -1;
  const drawn = /\.svg([?#]|$)/i.test(img.currentSrc);
  const by = Math.min(side / long, drawn ? Infinity : 0.5);
  const [width, height] = [img.naturalWidth, img.naturalHeight].map((n) => Math.floor(n * by));
  const style = (more) =>
    `all:initial;display:block;width:${width}px;height:${height}px;${more}`.replaceAll(";", " !important;");
  const { box } = held;
  const host = img.closest("picture") ?? img;
  if (!box.isConnected) document.body.append(box);
  if (host.parentNode !== box) box.replaceChildren(host);
  host.style.cssText = img.style.cssText = style("");
  box.style.cssText = style("position:fixed;left:0;top:0;background:#fff;z-index:2147483647;");
  // Whatever came up last lies over all the rest.
  box.popover = "manual";
  if (box.matches(":popover-open")) box.hidePopover();
  box.showPopover();
  scrollTo({ left: 0, top: 0, behavior: "instant" });
  const r = img.getBoundingClientRect();
  return [innerWidth, innerHeight, Math.ceil(r.left), Math.ceil(r.top), Math.floor(r.right), Math.floor(r.bottom)];
})
