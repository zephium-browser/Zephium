import { commands } from "vitest/browser";

/** A fixture's connected DOM and backing stores. WebKit may omit the JS heap counter. */
export async function frameFootprint() {
  const tree = document.createTreeWalker(document, NodeFilter.SHOW_ALL);
  let nodes = 1;
  while (tree.nextNode()) nodes++;
  const canvases = [...document.querySelectorAll("canvas")];
  const images = [...document.images].filter((image) => image.complete);
  const memory = (performance as Performance & { memory?: { usedJSHeapSize: number } }).memory;
  return {
    nodes,
    elements: document.getElementsByTagName("*").length,
    canvases: canvases.length,
    canvasRgbaBytes: canvases.reduce((sum, canvas) => sum + canvas.width * canvas.height * 4, 0),
    loadedImages: images.length,
    imageRgbaBytes: images.reduce(
      (sum, image) => sum + image.naturalWidth * image.naturalHeight * 4,
      0,
    ),
    jsHeapBytes: memory?.usedJSHeapSize ?? null,
    processes: (await commands.webkitFootprint()).processes,
  };
}
