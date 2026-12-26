import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { CanvasItem } from "../lib/canvas-model";
import { asksOf } from "../components/asks/asks";
import AskCard from "../components/asks/AskCard.svelte";
import PartRow from "../components/run/PartRow.svelte";
import { budgetAsk, runWith } from "./ask-fixtures";

const views = vi.hoisted(() => ({ question: vi.fn(), helper: vi.fn() }));
vi.mock("../components/run/slots", async (original) => ({
  ...(await original<typeof import("../components/run/slots")>()),
  askCard: () => views.question,
  partContent: () => views.helper,
}));

async function row(id: string, shape: "ask" | "helper", answer = vi.fn()) {
  const ask = asksOf(runWith([budgetAsk]))[0];
  const item: CanvasItem = {
    id,
    kind: "part",
    type: "part",
    title: id,
    detail: "",
    status: "",
    part: {
      title: id,
      state: "waiting",
      helper: "computer",
      shape,
      pages: [],
      ask: shape === "ask" ? { props: { ask, actions: { answer } } } : undefined,
    },
  };
  const screen = await render(PartRow, { item, selected: false, onopen: vi.fn(), onlist: vi.fn() });
  screen.container.style.height = "230px";
  return screen.getByRole("region", { name: id, exact: true });
}

test("two waiting rows can recover one question view without answering it", async () => {
  const answer = vi.fn().mockResolvedValue(true);
  const load = views.question.mockRejectedValue(new Error("offline"));
  const first = await row("a", "ask", answer);
  const second = await row("b", "ask");
  const retry = first.getByRole("button", { name: "Try again" });
  await expect.element(retry).toBeEnabled();
  await expect.element(second.getByRole("alert")).toBeVisible();
  expect(load).toHaveBeenCalledTimes(3);

  let finish!: () => void;
  load.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = () => resolve({ default: AskCard });
    }),
  );
  await retry.click();
  await expect.element(retry).toBeDisabled();
  finish();
  const choice = { name: "Under $3,000", exact: true };
  await expect.element(first.getByRole("button", choice)).toBeVisible();
  await expect.element(second.getByRole("button", choice)).toBeVisible();
  expect(load).toHaveBeenCalledTimes(4);
  expect(answer).not.toHaveBeenCalled();
  await first.getByRole("button", choice).click();
  expect(answer).toHaveBeenCalledExactlyOnceWith(budgetAsk.id, "Under $3,000");
});

test("a helper view that exhausts its retries offers another load on the same row", async () => {
  const load = views.helper.mockRejectedValue(new Error("offline"));
  const screen = await row("work", "helper");
  const retry = screen.getByRole("button", { name: "Try again" });
  await expect.element(retry).toBeVisible();
  expect(load).toHaveBeenCalledTimes(3);
  load.mockResolvedValueOnce(await import("../components/parts/ComputerPart.svelte"));
  await retry.click();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  expect(load).toHaveBeenCalledTimes(4);
});
