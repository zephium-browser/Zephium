import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import "$styles/panel.css";
import type { CaptureParseV1, ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer } from "$shared/testing/resources/server";
import { CaptureLine } from "../lib/capture-line.svelte";
import Line from "../components/CaptureLine.svelte";
import Reading from "../components/CaptureReading.svelte";

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const native = vi.hoisted(() => ({
  parse: vi.fn<(profile: string, input: CaptureParseV1) => Promise<unknown>>(),
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    captureParse: (owner, input) => native.parse(owner, input) as never,
    resourceCall: (owner, call) => native.resource!(owner, call) as never,
  });
});

const ids = {
  reading: "reading",
  list: "places",
  option: (index: number) => `place-${index}`,
  notes: "notes",
};
const span = (text: string, word: string, kind: string) => {
  const at = text.indexOf(word);
  return at < 0 ? [] : [{ start_utf16: at, end_utf16: at + word.length, kind }];
};
function reply(text: string, patch: object = {}) {
  return {
    status: "ok",
    data: {
      title: text,
      notes: "",
      area: null,
      project: null,
      owner: "you",
      agent: null,
      priority: text.includes("!high") ? "high" : "none",
      date: null,
      time: null,
      repeat: null,
      spans: [
        ...span(text, "friday", "date"),
        ...span(text, "!high", "priority"),
        ...span(text, "@codex", "owner"),
      ],
      ambiguities: [],
      ...patch,
    },
  };
}

let server: ReturnType<typeof resourceTestServer>;
beforeEach(() => {
  vi.clearAllMocks();
  server = resourceTestServer(profile);
  native.resource = (owner, call) => server.call(owner, call);
  native.parse.mockImplementation(async (_owner, input) => reply(input.text));
});

async function mount(options: ConstructorParameters<typeof CaptureLine>[0] = {}) {
  const line = new CaptureLine({ today: () => "2026-11-30", ...options });
  line.begin(profile);
  const field = await render(Line, { props: { line, ids, size: "launcher" } });
  const body = await render(Reading, { props: { line, ids } });
  return { line, field, body, input: field.getByRole("combobox", { name: "New task" }) };
}

test("each token's plate lies under its own words at every size", async () => {
  const { field, input } = await mount();
  const host = field.container.querySelector<HTMLElement>(".line")!;
  host.parentElement!.style.cssText = "display:flex;width:640px;height:60px;";
  await input.fill("Draft the brief friday !high for @codex");
  await expect.poll(() => field.container.querySelectorAll(".token").length).toBe(3);
  const element = input.element() as HTMLInputElement;
  for (const size of ["13px", "21px", "30px"]) {
    host.style.setProperty("--line-size", size);
    const words = field.container.querySelector<HTMLElement>(".token-text")!;
    // The layer's words are as wide as the field's own text, so every glyph lines up.
    const probe = document.createElement("span");
    const style = getComputedStyle(element);
    probe.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
    for (const property of ["fontFamily", "fontSize", "fontWeight", "letterSpacing"] as const)
      probe.style[property] = style[property];
    probe.textContent = element.value;
    document.body.append(probe);
    expect(
      Math.abs(words.getBoundingClientRect().width - probe.getBoundingClientRect().width),
    ).toBeLessThan(1);
    probe.textContent = element.value.slice(0, element.value.indexOf("friday"));
    const date = field.container.querySelector<HTMLElement>('.token[data-kind="date"]')!;
    expect(
      Math.abs(
        date.getBoundingClientRect().left -
          words.getBoundingClientRect().left -
          probe.getBoundingClientRect().width,
      ),
    ).toBeLessThan(1);
    probe.remove();
  }
  expect(
    field.container.querySelector('.token[data-kind="priority"]')?.getAttribute("data-priority"),
  ).toBe("high");
});

test("Backspace right after a token turns it back into words first", async () => {
  const { line, input } = await mount();
  await input.fill("Meet the team friday");
  await expect.poll(() => line.spans.length).toBe(1);
  await userEvent.keyboard("{End}{Backspace}");
  await expect.element(input).toHaveValue('Meet the team "friday"');
  await userEvent.keyboard("{Backspace}");
  await expect.element(input).toHaveValue('Meet the team "friday');
});

test("an ambiguous place opens a list that the arrows and Enter choose from", async () => {
  native.parse.mockImplementation(async (_owner, input) =>
    input.text.includes("#wo ")
      ? reply(input.text, {
          ambiguities: [
            {
              span: { start_utf16: 5, end_utf16: 8, kind: "area" },
              candidates: [
                { kind: "area", id: "a", label: "Work" },
                { kind: "area", id: "b", label: "World trip" },
              ],
            },
          ],
        })
      : reply(input.text),
  );
  const { body, input } = await mount();
  await input.fill("Plan #wo soon");
  const list = body.getByRole("listbox");
  await expect.element(list).toBeVisible();
  await expect.element(input).toHaveAttribute("aria-expanded", "true");
  await expect
    .element(body.getByRole("option", { name: "Work" }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{ArrowDown}{Enter}");
  await expect.element(input).toHaveValue('Plan #"World trip" soon');
  await expect.element(list).not.toBeInTheDocument();
});

test("a save is read-only while on its way, keeps the words on refusal, and can be undone", async () => {
  let answer!: (value: unknown) => void;
  native.resource = () => new Promise((resolve) => (answer = resolve));
  const undo = vi.fn(async () => true);
  const { body, input } = await mount({ undo });
  await input.fill("Call the bank");
  await userEvent.keyboard("{Enter}");
  await expect.element(input).toHaveAttribute("readonly");
  await expect.element(body.getByText("Adding…")).toBeVisible();
  answer({ profile, response: { kind: "error", error: "tasks_off" } });
  await expect.element(body.getByText("Tasks are turned off")).toBeVisible();
  await expect.element(input).toHaveValue("Call the bank");
  await expect.element(input).not.toHaveAttribute("readonly");

  native.resource = (owner, call) => server.call(owner, call);
  await input.click();
  await userEvent.keyboard("{Enter}");
  await expect.element(body.getByText("Added to Inbox")).toBeVisible();
  await expect.element(input).toHaveValue("");
  await body.getByRole("button", { name: "Undo" }).click();
  await expect.element(body.getByText("Taken back")).toBeVisible();
  await expect.element(input).toHaveValue("Call the bank");
  expect(undo).toHaveBeenCalledOnce();
});

test("Zephium not answering still lets the line be added; an overlong one says so", async () => {
  native.parse.mockResolvedValue({ status: "error", error: "unavailable" });
  const { body, input } = await mount();
  await input.fill("Water the plants friday");
  await expect.element(body.getByText("Zephium will read the dates when you add it")).toBeVisible();
  await input.fill("é".repeat(1001));
  await expect.element(body.getByText("That is too long for one task")).toBeVisible();
});
