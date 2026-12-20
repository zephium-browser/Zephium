import { expect, test } from "vitest";
import type {
  WorkArtifactDataV1_Deserialize,
  WorkCellValue,
  WorkCellValue_Deserialize,
  WorkCriterionKind,
} from "$shared/ipc/bindings";
import { correctedMatrix } from "../lib/correct";

function corrected(
  value: WorkCellValue_Deserialize,
  text: string,
  kind: WorkCriterionKind = { kind: "text" },
): WorkCellValue | null {
  const data: WorkArtifactDataV1_Deserialize = {
    kind: "comparison_matrix",
    subjects: [{ name: "Tower Bridge" }],
    criteria: [{ name: "Price", kind }],
    cells: [[{ value, evidence: [0] }]],
    notes: [],
  };
  const next = correctedMatrix(data, 0, 0, text);
  return next?.kind === "comparison_matrix" ? next.cells[0]![0]!.value : null;
}

test("a money correction reads a comma decimal mark instead of dropping it", () => {
  const money: WorkCellValue_Deserialize = { kind: "money", amount: "1234.56", currency: "EUR" };
  expect(corrected(money, "1 350,00 EUR")).toEqual({
    kind: "money",
    amount: "1350.00",
    currency: "EUR",
  });
  expect(corrected(money, "\u2212€1\u202f350,00")).toEqual({
    kind: "money",
    amount: "-1350.00",
    currency: "EUR",
  });
  expect(corrected(money, "1.350,00 EUR")).toEqual({
    kind: "money",
    amount: "1350.00",
    currency: "EUR",
  });
  expect(corrected({ ...money, currency: "USD" }, "$1,350.00")).toEqual({
    kind: "money",
    amount: "1350.00",
    currency: "USD",
  });
  expect(corrected(money, "1,350")).toEqual({ kind: "money", amount: "1350", currency: "EUR" });
});

test("a measurement correction keeps a comma decimal and a dot decimal alike", () => {
  const size: WorkCellValue_Deserialize = { kind: "measurement", value: "12.5" };
  const kind: WorkCriterionKind = { kind: "measurement", unit: "kg", basis: "listed" };
  expect(corrected(size, "13,5 kg", kind)).toEqual({ kind: "measurement", value: "13.5" });
  expect(corrected(size, "13.5 kg", kind)).toEqual({ kind: "measurement", value: "13.5" });
});

test("words that hold no number stay text", () => {
  const money: WorkCellValue_Deserialize = { kind: "money", amount: "1234.56", currency: "EUR" };
  expect(corrected(money, "about a thousand")).toEqual({ kind: "text", text: "about a thousand" });
});

test.each(["1,2,3", "12.34,56", "1,23.45", "12,", "1 35,00", "1/2", "2 or 3", "1".repeat(65)])(
  "keeps %s as text",
  (text) => {
    const money: WorkCellValue_Deserialize = { kind: "money", amount: "1", currency: "EUR" };
    expect(corrected(money, text)).toEqual({ kind: "text", text });
  },
);
