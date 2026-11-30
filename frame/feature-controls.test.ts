import { readFile } from "node:fs/promises";
import { expect, it } from "vitest";
import { CONTROLLED, DEBT, JUSTIFIED, scanControls } from "./feature-controls.ts";

const rules = (source: string, file = "home/components/Probe.svelte") =>
  scanControls(file, source).map((one) => one.rule);

it("flags a raw button's own plate, by element or by its class", () => {
  expect(
    rules(`<button type="button" class="go">Go</button>
<style>
  .go { block-size: 28px; border-radius: var(--radius-control); background: var(--color-fill); }
</style>`),
  ).toEqual(["button-plate"]);
  expect(
    rules(`<div class="row"><button type="button">Go</button></div>
<style>
  .row button { padding: 2px 6px; background: none; }
</style>`),
  ).toEqual(["button-plate"]);
  expect(
    rules(`<button type="button" class={["tab", on && "on"]}>Go</button>
<style>
  .on { background: var(--color-fill-active); }
</style>`),
  ).toEqual(["button-plate"]);
});

it("leaves primitives, layout and other elements alone", () => {
  expect(
    rules(`<script>import Button from "$shared/ui/Button";</script>
<Button variant="quiet" class="open">Open</Button><div class="box"><button type="button" class="ui-menu-item">A</button></div>
<style>
  .box :global(.open) { margin-inline-start: auto; }
  .box { padding: 12px; background: var(--color-raised); }
  .box button { flex: none; }
</style>`),
  ).toEqual([]);
});

it("names the token for a size the type scale already names", () => {
  const found = scanControls(
    "home/components/Probe.svelte",
    `<p>Hi</p>
<style>
  p { font-size: 13px; }
  h3 { font-size: 17px; }
</style>`,
  );
  expect(found).toEqual([
    { line: 3, rule: "type-token", detail: "font-size: 13px is var(--text-body)" },
  ]);
});

it("lets a justified selector through only in its own file", () => {
  const source = `<button type="button" class="tool">T</button>
<style>
  .tool { block-size: 36px; background: transparent; }
</style>`;
  const { file } = JUSTIFIED[0]!;
  expect(rules(source, file)).toEqual([]);
  expect(rules(source)).toEqual(["button-plate"]);
});

it("keeps every justified case and debt entry on a surface the check covers", async () => {
  for (const path of [...JUSTIFIED.map((one) => one.file), ...Object.keys(DEBT)]) {
    expect(CONTROLLED).toContain(path.split("/")[0]);
    await expect(
      readFile(`${import.meta.dirname}/src/features/${path}`, "utf8"),
    ).resolves.toBeTruthy();
  }
  for (const surface of ["home", "inbox", "capture"])
    expect(Object.keys(DEBT).some((path) => path.startsWith(`${surface}/`))).toBe(false);
});
