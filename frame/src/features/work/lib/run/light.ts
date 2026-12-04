import type { WorkExecutionFact, WorkPageV1 } from "$shared/ipc/bindings";
import { pageFrameUrl, recordMediaUrl } from "$domain/resources";

/** What a folded run keeps on screen: its answer in one line and one picture. */
export type RunLight = {
  /** The person's request, else the name the run gave itself. */
  request: string;
  /** The answer's headline; null while there is none. */
  headline: string | null;
  /** One display-size picture: a compared thing's own, else a page the run read. */
  picture: string | null;
  /** Pages the run read and citations its objects rest on, each once. */
  sources: number;
  settled: boolean;
};

const TEXT = 160;
const SETTLED = new Set(["completed", "needs_review", "cancelled", "failed", "interrupted"]);

const clip = (text: string) =>
  text.length > TEXT ? `${text.slice(0, TEXT - 1).trimEnd()}…` : text;

function headlineOf(run: WorkExecutionFact): string | null {
  for (const artifact of [...run.artifacts].reverse()) {
    const data = artifact.data;
    if (data.kind === "reply") {
      const line = data.headline?.trim() || data.text.trim();
      if (line) return clip(line);
    }
  }
  const named = run.title?.trim();
  return named && run.artifacts.length ? clip(named) : null;
}

function thingPicture(run: WorkExecutionFact): string | null {
  for (const artifact of run.artifacts) {
    const data = artifact.data;
    const media =
      data.kind === "picks"
        ? data.items.find((item) => item.record_media)?.record_media
        : data.kind === "sheet"
          ? data.rows.find((row) => row.entity?.record_media)?.entity?.record_media
          : null;
    const url = media ? recordMediaUrl(media) : null;
    if (url) return url;
  }
  return null;
}

function pageOf(url: string): string {
  try {
    const parsed = new URL(url);
    return `${parsed.hostname.replace(/^www\./u, "")}${parsed.pathname.replace(/\/$/u, "")}`;
  } catch {
    return url;
  }
}

export function runLight(run: WorkExecutionFact, pages: readonly WorkPageV1[] = []): RunLight {
  const read = (run.steps ?? []).filter(
    (step) => step.kind.kind === "read" && step.status === "succeeded",
  );
  const seen = new Set<string>();
  for (const step of read) if (step.kind.kind === "read") seen.add(pageOf(step.kind.url));
  for (const artifact of run.artifacts)
    for (const link of artifact.evidence ?? []) {
      const record = run.provider_evidence?.find((entry) => entry.id === link.extraction_id);
      const url = record?.evidence.citations[link.source_id - 1]?.url;
      seen.add(url ? pageOf(url) : `${link.extraction_id}:${link.source_id}`);
    }
  const ids = new Set(read.map((step) => step.id));
  const framed = pages.find(
    (page) => page.execution === run.id && ids.has(page.step) && page.frame,
  );
  return {
    request: clip(run.spec.request?.trim() || run.title?.trim() || ""),
    headline: headlineOf(run),
    picture:
      thingPicture(run) ??
      (framed?.frame ? pageFrameUrl(framed.attempt, framed.step, framed.frame.generation) : null),
    sources: seen.size,
    settled: SETTLED.has(run.status),
  };
}
