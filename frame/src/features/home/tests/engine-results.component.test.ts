import { expect, inject, test } from "vitest";

declare module "vitest" {
  export interface ProvidedContext {
    resultExtractor: string;
    searchFixtures: Record<string, string>;
  }
}
const fixtures = inject("searchFixtures");
const extractor = inject("resultExtractor");
const capture = new Function(
  "document",
  "engine",
  `const apply = Reflect.apply; ${extractor}; return results(engine);`,
) as (doc: Document, engine: string) => string;

for (const [engine, html] of Object.entries(fixtures)) {
  test(`${engine} extracts organic results from its saved DOM despite unrelated page size`, () => {
    const doc = new DOMParser().parseFromString(html, "text/html");
    const result = capture(doc, engine);
    expect(result).toContain("Tokio - An asynchronous Rust runtime");
    expect(result).toContain("non-blocking I/O");
    expect(result).not.toContain("Hosting From");
    expect(result.length).toBeLessThan(2048);
    const noise = doc.createElement("aside");
    noise.textContent = "x".repeat(2500000);
    doc.body.prepend(noise);
    expect(capture(doc, engine)).toBe(result);
  });
}

test("Google excludes organic-looking headings inside questions and ad containers", () => {
  const doc = new DOMParser().parseFromString(fixtures.google!, "text/html");
  const baseline = capture(doc, "google");
  const noise = doc.createElement("div");
  noise.innerHTML =
    '<div class="related-question-pair"><a href="https://example.org/"><h3>An unrelated question</h3></a></div><div data-text-ad><a href="https://example.org/"><h3>Paid placement</h3></a></div>';
  doc.querySelector("#rso")!.prepend(noise);
  expect(capture(doc, "google")).toBe(baseline);
});

test("Brave reports a blocking challenge or consent modal even with results behind it", () => {
  const doc = new DOMParser().parseFromString(fixtures.brave!, "text/html");
  const modal = doc.createElement("div");
  modal.setAttribute("role", "dialog");
  modal.setAttribute("aria-modal", "true");
  doc.body.append(modal);
  for (const message of ["Verify you are human", "Before you continue, accept all cookies"]) {
    modal.textContent = message;
    const result = capture(doc, "brave");
    expect(result).toContain(message);
    expect(result).not.toContain("<article>");
  }
  modal.setAttribute("hidden", "");
  expect(capture(doc, "brave")).toContain("<article>");
});
