import { describe, expect, it } from "vitest";
import { render } from "vitest-browser-svelte";
import { dnsMark } from "$shared/brand/dns";
import DnsProviderLogo from "../components/DnsProviderLogo.svelte";

const rustSources = import.meta.glob<string>("../../../../../crates/zephium-core/src/network.rs", {
  query: "?raw",
  import: "default",
  eager: true,
});

const svgSources = import.meta.glob<string>("../../../shared/brand/marks/dns/*.svg", {
  query: "?raw",
  import: "default",
  eager: true,
});

/** Every built-in preset id, read from the Rust catalog so a new preset cannot ship without a mark. */
function builtinPresetIds(): string[] {
  const source = Object.values(rustSources)[0] ?? "";
  const catalog = source.slice(
    source.indexOf("pub const DOH_PRESETS"),
    source.indexOf("pub fn doh_preset"),
  );
  return [...catalog.matchAll(/id: "([a-z0-9_]+)"/g)].flatMap((match) =>
    match[1] ? [match[1]] : [],
  );
}

describe("DNS provider logos", () => {
  it("gives all 16 built-in presets their provider's bundled mark", () => {
    const ids = builtinPresetIds();
    expect(ids).toHaveLength(16);
    for (const id of ids) {
      const mark = dnsMark(id);
      expect(mark, id).not.toBeNull();
      for (const art of [mark!.light, mark!.dark].filter(Boolean)) {
        expect(art, id).not.toMatch(/^https?:/i);
      }
    }
    // Nine providers, each with one mark shared by its variants.
    expect(new Set(ids.map((id) => dnsMark(id)!.light)).size).toBe(9);
  });

  it("ships self-contained vector marks with a view box and no external references", () => {
    const sources = Object.entries(svgSources);
    expect(sources.length).toBeGreaterThanOrEqual(7);
    for (const [file, svg] of sources) {
      expect(svg, file).toMatch(/viewBox="0 0 \d+(\.\d+)? \d+(\.\d+)?"/);
      expect(svg, file).toMatch(/<path [^>]*d="[^"]+"/);
      // The SVG namespace is an identifier, not a fetch; anything else is.
      const body = svg.replace(' xmlns="http://www.w3.org/2000/svg"', "");
      expect(body, file).not.toMatch(/https?:|url\(|<image|<script|xlink:href/i);
    }
  });

  it("has no mark for unknown or inherited ids", () => {
    for (const id of ["system", "custom", "some_future_provider", "constructor", "__proto__"]) {
      expect(dnsMark(id), id).toBeNull();
    }
  });

  it("renders a uniform aria-hidden tile with an image or a native icon", async () => {
    for (const id of [...builtinPresetIds(), "system", "custom", "unknown_id"]) {
      const screen = await render(DnsProviderLogo, { id, size: 28 });
      const tile = screen.container.querySelector<HTMLElement>(".dns-logo");
      expect(tile, id).not.toBeNull();
      expect(tile!.getAttribute("aria-hidden")).toBe("true");
      const box = tile!.getBoundingClientRect();
      expect([box.width, box.height], id).toEqual([28, 28]);
      if (dnsMark(id)) {
        const image = tile!.querySelector("img");
        expect(image, id).not.toBeNull();
        expect(image!.getAttribute("src"), id).not.toMatch(/^https?:/i);
        await expect
          .poll(() => image!.complete && image!.naturalWidth > 0, { timeout: 2000 })
          .toBe(true);
      } else {
        expect(tile!.dataset.kind).toBe("neutral");
        expect(tile!.querySelector("svg"), id).not.toBeNull();
        expect(tile!.querySelector("img"), id).toBeNull();
      }
      await screen.unmount();
    }
  });
});
