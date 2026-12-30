// All the pictures a page of pictures knows of, not only those in view: what
// each shows small, how large it is, the page it is from and its colour.
const everywhere = Document.prototype.querySelectorAll;
const swap = String.prototype.replace;
function wallSnapshot(engine, find, lately, omit) {
  const most = 100;
  const all = noPrototype([], null), seen = noPrototype({}, null);
  const plain = (raw) => {
    try { return apply(parseJson, null, ['"' + raw + '"']); } catch { return ""; }
  };
  const add = (one) => {
    if (all.length >= most || !one.url || one.url.length > 2048 || !one.picture ||
        one.picture.length > 2048 || one.title.length > 1000 || seen[one.picture]) return;
    seen[one.picture] = true;
    one.title = apply(cut, one.title, [0, 300]);
    one.site = apply(cut, one.site || "", [0, 100]);
    all[all.length] = noPrototype(one, null);
  };
  if (engine === "google") {
    const scripts = lately();
    for (let i = 0; i < scripts.length && !all.length; i++) {
      const each = /\[0,"[\w-]{8,24}:?",\["(https:\/\/encrypted-tbn\d\.gstatic\.com\/images\?q\\u003dtbn:[^"]{20,500})",(\d{1,5}),(\d{1,5})\],\["(https:(?:[^"\\]|\\.){1,2000})",(\d{1,5}),(\d{1,5})\](?:,null,0,"rgb\((\d{1,3},\d{1,3},\d{1,3})\)")?/g;
      for (let one; all.length < most && (one = apply(test, each, [scripts[i]]));) {
        const rest = apply(cut, scripts[i], [each.lastIndex, each.lastIndex + 8000]);
        const of = apply(test, /"2003":\[null,"[\w-]{8,24}:?","(https?:(?:[^"\\]|\\.){1,2000})","((?:[^"\\]|\\.){0,2000})"(?:(?:,(?:null|\d+|"(?:[^"\\]|\\.)*")){8},"((?:[^"\\]|\\.){0,200})")?/, [rest]);
        if (!of) continue;
        add({
          picture: plain(one[1]), height: +one[5], width: +one[6], full: plain(one[4]),
          tint: one[7], url: plain(of[1]), title: plain(of[2]), site: plain(of[3] || ""),
        });
      }
    }
  } else if (engine === "duckduckgo") {
    const tiles = apply(everywhere, doc, ['[data-testid="zci-images"] li figure']);
    for (let i = 0; i < 160; i++) {
      const tile = apply(item, tiles, [i]);
      if (!tile) break;
      if (omit(tile)) continue;
      const img = select(tile, "img"), link = select(tile, "figcaption a[href]");
      const source = attribute(img, "src") || attribute(img, "data-src");
      const picture = apply(test, /^\/\//, [source]) ? "https:" + source : source;
      const heading = select(tile, "figcaption h3"), publisher = select(tile, "figcaption p");
      const size = apply(test, /^\s*(\d{1,5})\s*×\s*(\d{1,5})\s*$/, [words(select(tile, "img + span"), 24)]);
      if (!link || !size || !apply(test, /^https:\/\//, [picture])) continue;
      add({
        picture, width: +size[1], height: +size[2], url: attribute(link, "href"),
        title: attribute(heading, "title") || words(heading, 300), site: attribute(publisher, "title") || words(publisher, 100),
      });
    }
  }
  if (!all.length) return "";
  let json = apply(jsonText, null, [all]);
  json = apply(swap, json, [/[<>]/g, (one) => one === "<" ? "\\u003c" : "\\u003e"]);
  return json.length > 400000 ? "" : "<!--wall:" + json + "-->";
}
