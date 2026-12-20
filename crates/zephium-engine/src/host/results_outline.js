// Check builds only. Give equal classes equal numbers, never copy a
// class name or an arbitrary tag. The receiving side validates this again.
const local = get(Element.prototype, "localName");
const split = String.prototype.split;
const indexOf = Array.prototype.indexOf;
readResults = function(engine, limit) {
  const page = results(engine, limit);
  if (limit) return page;
  try {
    const nodes = apply(all, doc, ["main,article,section,div,ol,ul,li,h1,h2,h3,h4,a,p,span,form,button,img"]);
    const classes = [];
    let outline = "";
    for (let i = 0; i < 512; i++) {
      const node = apply(item, nodes, [i]);
      if (!node) break;
      const name = apply(local, node, []);
      const tokens = apply(split, apply(slice, attribute(node, "class"), [0, 256]), [/\s+/, 4]);
      outline += name;
      for (let j = 0; j < tokens.length; j++) {
        const word = tokens[j];
        if (!word) continue;
        let id = apply(indexOf, classes, [word]);
        if (id < 0 && classes.length < 256) {
          id = classes.length;
          classes[id] = word;
        }
        if (id >= 0) outline += ".c" + id;
      }
      outline += "\n";
    }
    return page + "<!--outline:" + outline + "-->";
  } catch { return page; }
};
