// Runs in the inspector frontend process. Only aggregate counts leave it.
const target = globalThis.WI?.assumingMainTarget();
if (!target?.HeapAgent) return "null";
globalThis.WI.heapManager.enable();
const { snapshotData } = await target.HeapAgent.snapshot();
const { version, type, nodes, nodeClassNames } = JSON.parse(snapshotData);
if (type !== "Inspector" || version !== 3 || nodes.length % 4) return "null";
const classes = nodeClassNames.map(() => [0, 0]);
let bytes = 0;
for (let i = 4; i < nodes.length; i += 4) {
  const row = classes[nodes[i + 2]];
  ++row[0];
  row[1] += nodes[i + 1];
  bytes += nodes[i + 1];
}
// Keep only engine class names. A page-defined constructor can contain user text.
const names = [
  "Object",
  "Array",
  "Function",
  "string",
  "String",
  "Map",
  "Set",
  "ArrayBuffer",
  "Uint8Array",
  "ImageBitmap",
  "ImageData",
  "HTMLCanvasElement",
  "HTMLImageElement",
  "WebAssembly.Instance",
];
return JSON.stringify({
  objects: nodes.length / 4 - 1,
  bytes,
  classes: Object.fromEntries(
    names.map((name) => [
      name,
      classes[nodeClassNames.indexOf(name)] ?? [0, 0],
    ]),
  ),
});
