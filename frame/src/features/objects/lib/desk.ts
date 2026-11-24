import { styleSpec, type ChartSpec } from "$shared/ui/data/Chart";
import type { AgentMade, AgentReply } from "$shared/ipc/desk-agent-wire";
import type { MadeView, PickView, ReplyView } from "./types";

const numberOf = (text: string | null | undefined) => {
  if (text === null || text === undefined || text === "") return undefined;
  const value = Number(text);
  return Number.isFinite(value) ? value : undefined;
};

/** The desk's reply to a request, read whole. */
export function deskReply(id: string, reply: AgentReply): ReplyView {
  return { id, kind: "reply", headline: reply.headline, text: reply.text, figures: [], points: [] };
}

/**
 * A thing the agent made on a desk, as the view its kind is drawn with, or
 * null when its kind has none here. Pictures are named by host only: the
 * desk never loads an address the agent read.
 */
export function deskView(made: AgentMade): MadeView | null {
  const base = { id: made.id, title: made.title };
  const data = made.data;
  switch (data.kind) {
    case "reply":
      return {
        ...base,
        kind: "reply",
        headline: data.headline,
        text: data.text,
        figures: (data.figures ?? []).map((figure) => ({
          label: figure.label,
          value: figure.value,
          ...(figure.note ? { note: figure.note } : {}),
        })),
        points: data.points ?? [],
      };
    case "document":
      return {
        ...base,
        kind: "document",
        content: { kind: "document", paragraphs: data.paragraphs },
      };
    case "code":
      return { ...base, kind: "code", language: data.language, text: data.text, notes: [] };
    case "table":
      return {
        ...base,
        kind: "sheet",
        columns: data.columns.map((label) => ({ label, kind: "text" as const })),
        rows: data.rows.map((cells) => ({ cells })),
      };
    case "sheet":
      return {
        ...base,
        kind: "sheet",
        columns: data.columns.map((column) => ({
          label: column.label,
          kind: column.kind,
          ...(column.unit ? { unit: column.unit } : {}),
          ...(column.currency ? { currency: column.currency } : {}),
          ...(column.best ? { best: column.best } : {}),
        })),
        rows: data.rows.map((row) => ({
          cells: row.cells,
          ...(row.entity?.logo_host ? { entity: { logo: row.entity.logo_host } } : {}),
        })),
        ...(data.note ? { note: data.note } : {}),
      };
    case "plot": {
      const spec: ChartSpec = {
        ...styleSpec(data.style),
        series: data.series.map((series) => ({
          name: series.name,
          points: series.points.map((point) => {
            const y2 = numberOf(point.y2);
            return {
              x: point.x,
              y: numberOf(point.y) ?? null,
              ...(y2 !== undefined ? { y2 } : {}),
            };
          }),
        })),
        x: { ...(data.x.label ? { label: data.x.label } : {}), kind: data.x.kind },
        y: {
          ...(data.y.label ? { label: data.y.label } : {}),
          ...(data.y.unit ? { unit: data.y.unit } : {}),
          format: data.y.format,
          ...(data.y.currency ? { currency: data.y.currency } : {}),
        },
        basis: data.basis,
      };
      return { ...base, kind: "plot", spec };
    }
    case "plan":
      return {
        ...base,
        kind: "plan",
        checkable: !!data.checkable,
        ...(data.calendar ? { calendar: true } : {}),
        ...(data.total ? { total: { label: data.total.label, value: data.total.value } } : {}),
        steps: data.steps.map((step) => ({
          ...(step.when ? { when: step.when } : {}),
          ...(step.date ? { date: step.date } : {}),
          title: step.title,
          ...(step.detail ? { detail: step.detail } : {}),
          kind: step.kind,
          ...(step.cost ? { cost: step.cost } : {}),
          ...(step.place ? { place: step.place } : {}),
        })),
      };
    case "list":
      return {
        ...base,
        kind: "list",
        style: data.style,
        items: data.items.map((item) => ({
          title: item.title,
          ...(item.detail ? { detail: item.detail } : {}),
          ...(item.due ? { due: item.due } : {}),
          ...(item.done ? { done: true } : {}),
        })),
      };
    case "checklist":
      return {
        ...base,
        kind: "list",
        style: "todo",
        items: data.items.map((item) => ({
          title: item.text,
          ...(item.completed ? { done: true } : {}),
        })),
      };
    case "picks":
      return {
        ...base,
        kind: "picks",
        facet: data.facet,
        items: data.items.map((item): PickView => {
          const amount = numberOf(item.price?.amount);
          const rating = numberOf(item.rating?.value);
          return {
            name: item.name,
            ...(item.subtitle ? { subtitle: item.subtitle } : {}),
            ...(item.logo_host ? { logo: item.logo_host } : {}),
            ...(item.price
              ? {
                  price: {
                    display: item.price.display,
                    ...(amount !== undefined ? { amount } : {}),
                    ...(item.price.currency ? { currency: item.price.currency } : {}),
                    ...(item.price.was ? { was: item.price.was } : {}),
                  },
                }
              : {}),
            facts: (item.facts ?? []).map((fact) => ({ ...fact })),
            ...(rating !== undefined && item.rating
              ? {
                  rating: {
                    value: rating,
                    max: item.rating.max === 10 ? 10 : 5,
                    ...(item.rating.count ? { count: item.rating.count } : {}),
                  },
                }
              : {}),
            ...(item.why ? { why: item.why } : {}),
            tags: item.tags ?? [],
            recommended: !!item.recommended,
          };
        }),
      };
    default:
      return null;
  }
}
