import { versus } from "$features/objects";
import type { ObjectView } from "./types";
import * as m from "$shared/i18n/messages";
import type { WorkArtifactV1 } from "$shared/ipc/bindings";

function additions(current: readonly string[], previous: readonly string[]): string[] {
  const known = new Set(previous);
  return current.filter((name) => !known.has(name));
}

function summary(names: string[], unit: "column" | "row" | "section") {
  if (!names.length) return "";
  const args = { count: names.length, name: names[0]! };
  if (unit === "column")
    return names.length === 1 ? m.work_added_column(args) : m.work_added_columns(args);
  if (unit === "row") return names.length === 1 ? m.work_added_row(args) : m.work_added_rows(args);
  return names.length === 1 ? m.work_added_section(args) : m.work_added_sections(args);
}

export function resultChanges(view: ObjectView, previous: WorkArtifactV1["data"]) {
  let sections: string[] = [];
  if (view.kind === "sheet" && previous.kind === "sheet") {
    const rows = additions(
      view.rows.map((r) => r.cells[0] ?? ""),
      previous.rows.map((r) => r.cells[0] ?? ""),
    );
    const columns = additions(
      view.columns.map((c) => c.label),
      previous.columns.map((c) => c.label),
    );
    const facing = versus(view);
    const change = [
      summary(rows, facing ? "column" : "row"),
      summary(columns, facing ? "row" : "column"),
    ]
      .filter(Boolean)
      .join(" · ");
    return change
      ? { updated: m.work_result_updated({ change }), addedRows: rows, addedColumns: columns }
      : {};
  }
  if (view.kind === "picks" && previous.kind === "picks")
    sections = additions(
      view.items.map((p) => p.name),
      previous.items.map((p) => p.name),
    );
  if (view.kind === "list" && previous.kind === "list")
    sections = additions(
      view.items.map((i) => i.title),
      previous.items.map((i) => i.title),
    );
  if (view.kind === "plan" && previous.kind === "plan")
    sections = additions(
      view.steps.map((i) => i.title),
      previous.steps.map((i) => i.title),
    );
  if (view.kind === "diagram" && previous.kind === "diagram")
    sections = additions(
      view.diagram.nodes.map((n) => n.name),
      previous.nodes.map((n) => n.name),
    );
  if (view.kind === "plot" && previous.kind === "plot")
    sections = [
      ...new Set([
        ...additions(
          view.spec.series.map((s) => s.name),
          previous.series.map((s) => s.name),
        ),
        ...additions(
          view.spec.series.flatMap((s) => s.points.map((p) => String(p.x))),
          previous.series.flatMap((s) => s.points.map((p) => p.x)),
        ),
      ]),
    ];
  return sections.length
    ? {
        updated: m.work_result_updated({ change: summary(sections, "section") }),
        addedSections: sections,
      }
    : {};
}
