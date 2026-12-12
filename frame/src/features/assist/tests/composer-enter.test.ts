import { readFileSync } from "node:fs";
import { compile, parse as component } from "svelte/compiler";
import { expect, test } from "vitest";
import { isComposing } from "$shared/lib/keyboard";

/**
 * A keydown handler cannot be pressed without a browser, so the composer's own
 * handler is taken from its source, compiled on its own and run on Svelte's
 * client runtime with the few things it reaches stubbed. Same shape as
 * stream-parse.test.ts beside this file.
 */
const source = readFileSync(new URL("../components/Composer.svelte", import.meta.url), "utf8");
const body = component(source, { modern: true }).instance?.content.body ?? [];
const handler = body.find(
  (node) => node.type === "FunctionDeclaration" && node.id?.name === "onkeydown",
);
const span =
  handler &&
  "start" in handler &&
  "end" in handler &&
  typeof handler.start === "number" &&
  typeof handler.end === "number"
    ? { start: handler.start, end: handler.end }
    : null;
if (!span) throw new Error("Composer.svelte has no onkeydown to press");

const code = compile(
  `<script lang="ts">
    let { session, isComposing, busy = false, picking = false, draft = "", field = null, send = () => {} } = $props();
    ${source.slice(span.start, span.end)}
    export function press(event) { onkeydown(event); }
  </script>`,
  { generate: "client", dev: false },
).js.code.replace(/(['"])svelte\/internal\/([^'"]+)\1/gu, (_whole, _quote: string, path: string) =>
  JSON.stringify(import.meta.resolve(`svelte/internal/${path}`)),
);
const { default: Composer } = (await import(
  /* @vite-ignore */ `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`
)) as { default: (anchor: unknown, props: Record<string, unknown>) => { press: Pressed } };

type Key = { key: string; shiftKey?: boolean; isComposing?: boolean; keyCode?: number };
type Pressed = (
  event: Key & {
    shiftKey: boolean;
    isComposing: boolean;
    keyCode: number;
    preventDefault: () => void;
  },
) => void;

/** Press a key in the composer field and say what the handler asked for. */
function press(event: Key, view: { busy?: boolean; picking?: boolean; draft?: string } = {}) {
  const calls: string[] = [];
  const instance = Composer(
    {},
    {
      get session() {
        return { stop: () => calls.push("stop"), cancelPick: () => calls.push("cancel-pick") };
      },
      get isComposing() {
        return isComposing;
      },
      get busy() {
        return view.busy ?? false;
      },
      get picking() {
        return view.picking ?? false;
      },
      get draft() {
        return view.draft ?? "";
      },
      get field() {
        return null;
      },
      get send() {
        return () => calls.push("send");
      },
    },
  );
  let prevented = false;
  instance.press({
    key: event.key,
    shiftKey: event.shiftKey ?? false,
    isComposing: event.isComposing ?? false,
    keyCode: event.keyCode ?? 13,
    preventDefault: () => (prevented = true),
  });
  return { calls, prevented };
}

test.each([
  { name: "an Enter the input method is composing", event: { key: "Enter", isComposing: true } },
  { name: "the legacy 229 Enter some engines send instead", event: { key: "Enter", keyCode: 229 } },
])("$name stays with the input method", ({ event }) => {
  expect(press(event)).toEqual({ calls: [], prevented: false });
});

test("a plain Enter sends, and Shift+Enter keeps the line", () => {
  expect(press({ key: "Enter" })).toEqual({ calls: ["send"], prevented: true });
  expect(press({ key: "Enter", shiftKey: true })).toEqual({ calls: [], prevented: false });
});
