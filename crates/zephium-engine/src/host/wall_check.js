// Only counts and flags leave this check. Keep the snapshot itself intact.
const readPage = readResults;
const entries = Performance.prototype.getEntriesByType;
const pageImages = get(Document.prototype, "images");
const countImages = get(HTMLCollection.prototype, "length");
const imageAt = HTMLCollection.prototype.item;
const snapshot = wallSnapshot;
let wallState;
wallSnapshot = function(engine, find, lately, omit) {
  wallState = 1;
  const found = snapshot(engine, find, lately, omit);
  wallState = found ? 3 : 2;
  return found;
};
readResults = function(engine, limit) {
  wallState = 0;
  const page = readPage(engine, limit);
  if (limit !== 6 || !page) return page;
  try {
    const nav = apply(entries, performance, ["navigation"])[0];
    const code = nav && nav.responseStatus;
    const status = typeof code === "number" && code >= 100 && code < 600 ? floor(code) : 0;
    const images = apply(pageImages, doc, []);
    const n = apply(countImages, images, []);
    let pending = 0, lazy = 0;
    for (let i = 0; i < n && i < 100; i++) {
      const img = apply(imageAt, images, [i]);
      if (apply(complete, img, [])) continue;
      pending++;
      if (loading && apply(loading.get, img, []) === "lazy") lazy++;
    }
    const flags = (doc.hidden ? 1 : 0) | (innerWidth > 0 && innerHeight > 0 ? 2 : 0) |
      (apply(ready, doc, []) === "complete" ? 4 : 0);
    return page[0] + "wall/" + status + "/" + flags + "/" + wallState + "/" +
      (n > 100 ? 100 : n) + "/" + pending + "/" + lazy + ";" + apply(slice, page, [1]);
  } catch { return page; }
};
