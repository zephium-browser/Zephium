import { afterEach, expect, test, vi } from "vitest";
import { tick } from "svelte";
import { render } from "vitest-browser-svelte";
import Table from "../Table.svelte";
import AnswerView from "../AnswerView.svelte";
import Artifact from "../Artifact.svelte";
import type { ArtifactView } from "../artifact";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const view = (content: ArtifactView["content"]): ArtifactView => ({
  key: "a",
  title: "Result",
  content,
  reviewLabel: "Needs review",
  evidence: [{ key: "source", label: "Source 1" }],
});
test("renders hostile document text and delegates evidence inspection without navigation", async () => {
  const onevidence = vi.fn();
  const screen = await render(Artifact, {
    artifact: view({ kind: "document", paragraphs: ["<script>alert(1)</script>"] }),
    onevidence,
  });
  expect(screen.container.querySelector("script")).toBeNull();
  expect(screen.container.textContent).toContain("<script>alert(1)</script>");
  await screen.getByRole("button", { name: "Source 1" }).click();
  expect(onevidence).toHaveBeenCalledExactlyOnceWith({ key: "source", label: "Source 1" });
});
test("does not create a clickable or decoded browser resource from untrusted URLs", async () => {
  const screen = await render(Artifact, {
    artifact: view({
      kind: "browser",
      title: "Unsafe",
      location: "javascript:alert(1)",
      summary: "Historical",
    }),
  });
  expect(screen.container.querySelector("a, img, iframe, canvas")).toBeNull();
  expect(screen.container.textContent).toContain("Location unavailable");
});
test("a stalled CSV write can be retried without confirming a refused retry", async () => {
  let finish!: () => void;
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockReturnValueOnce(new Promise<void>((done) => (finish = done)))
    .mockRejectedValueOnce(new Error("denied"))
    .mockResolvedValue();
  const screen = await render(Table, { caption: "Route", columns: ["City"], rows: [["Rome"]] });
  const button = screen.getByRole("button", { name: "Copy as CSV" }).element() as HTMLButtonElement;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  button.click();
  button.click();
  await tick();
  expect(button).toHaveAttribute("aria-busy", "true");
  await vi.advanceTimersByTimeAsync(10_000);
  expect(write).toHaveBeenCalledExactlyOnceWith("City\r\nRome");
  expect(button).toHaveAttribute("aria-busy", "false");
  expect(screen.getByRole("alert").query()).not.toBeNull();

  button.click();
  await vi.advanceTimersByTimeAsync(0);
  finish();
  await vi.advanceTimersByTimeAsync(0);
  expect(button).toHaveTextContent("Copy as CSV");
  expect(screen.getByRole("alert").query()).not.toBeNull();
  button.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(write).toHaveBeenCalledTimes(3);
  expect(button).toHaveTextContent("Copied");
  expect(screen.getByRole("alert").query()).toBeNull();
});

test("a late copy cannot confirm a different row order", async () => {
  let finish!: () => void;
  const pending = new Promise<void>((done) => (finish = done));
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValue()
    .mockReturnValueOnce(pending);
  const screen = await render(Table, {
    caption: "Route",
    columns: ["City", "Days"],
    rows: [
      ["Rome", "3"],
      ["Lyon", "2"],
    ],
  });
  const button = screen.getByRole("button", { name: "Copy as CSV" });
  await button.click();
  expect(write).toHaveBeenCalledExactlyOnceWith("City,Days\r\nRome,3\r\nLyon,2");
  await screen.getByRole("button", { name: "City" }).click();
  finish();
  await pending;
  await tick();
  expect(button.element()).toBeEnabled();
  await button.click();
  expect(write).toHaveBeenLastCalledWith("City,Days\r\nLyon,2\r\nRome,3");
  await expect.element(screen.getByRole("button", { name: "Copied" })).toBeVisible();
});

const block = (text: string) => ({ type: "codeBlock", content: [{ type: "text", text }] });

test("a late failure from one code block cannot override a newer copy", async () => {
  let deny!: (error: Error) => void;
  const pending = new Promise<void>((_, reject) => (deny = reject));
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValue()
    .mockReturnValueOnce(pending);
  const screen = await render(AnswerView, {
    blocks: [block("one"), block("two")],
    label: "Example",
    page: true,
  });
  const actions = screen.getByRole("button");
  await actions.first().click();
  await actions.last().click();
  expect(write.mock.calls).toEqual([["one"], ["two"]]);
  await expect.element(actions.last()).toHaveTextContent("Copied");
  deny(new Error("denied"));
  await tick();
  expect(screen.getByRole("alert").query()).toBeNull();
  expect(actions.last().element()).toHaveTextContent("Copied");
});

test("a refused copy clears the previous code block confirmation", async () => {
  const write = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValueOnce()
    .mockRejectedValueOnce(new Error("denied"));
  const screen = await render(AnswerView, {
    blocks: [block("one"), block("two")],
    label: "Example",
    page: true,
  });
  const actions = screen.getByRole("button", { name: "Copy", exact: true });
  await actions.first().click();
  const copied = screen.getByRole("button", { name: "Copied", exact: true });
  await expect.element(copied).toBeVisible();
  await actions.first().click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(copied.query()).toBeNull();
  expect(write.mock.calls).toEqual([["one"], ["two"]]);
  await screen.rerender({ blocks: [block("new answer")] });
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
});

test("rejects malformed table dimensions", async () => {
  const screen = await render(Artifact, {
    artifact: view({ kind: "table", columns: ["Cost"], rows: [["12", "extra"]] }),
  });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(screen.container.querySelector("table")).toBeNull();
});
test("checklist facts are presented without frontend completion toggles", async () => {
  const screen = await render(Artifact, {
    artifact: view({ kind: "checklist", items: [{ text: "Review", completed: false }] }),
  });
  expect(screen.container.querySelector('input[type="checkbox"]')).toBeNull();
  await expect.element(screen.getByLabelText("Not completed")).toBeVisible();
});
test("a Work chart of quoted ranges draws range bars and hands back the owner's reference", async () => {
  const onevidence = vi.fn();
  const quote = {
    key: "q",
    label: "Quote",
    origin: "builder.example",
    file: { record: "r", path: "quotes.pdf" },
  };
  const screen = await render(Artifact, {
    artifact: view({
      kind: "chart",
      xLabel: "Builder",
      yLabel: "Quote",
      series: [
        {
          name: "Quote",
          points: [
            { label: "North", value: "$3,000–8,000", evidence: [quote] },
            { label: "South", value: "$4,500" },
          ],
        },
      ],
      basis: { method: "Written quotes" },
    }),
    onevidence,
  });
  await expect
    .element(screen.getByRole("img", { name: /Builder; Quote\. Range chart/u }))
    .toBeInTheDocument();
  await expect.poll(() => screen.container.querySelectorAll(".mark.bar").length).toBe(2);
  await expect.element(screen.getByText("Basis: Written quotes", { exact: true })).toBeVisible();
  await screen.getByText("Exact values", { exact: true }).click();
  await expect.element(screen.getByRole("cell", { name: "$3,000–8,000" })).toBeVisible();
  await screen.getByRole("button", { name: "builder.example" }).click();
  expect(onevidence).toHaveBeenCalledExactlyOnceWith(quote);
});
