import type { commands, DownloadView } from "$shared/ipc/bindings";
import { fakeNative } from "$shared/testing/automations";
import { notesTestServer } from "$shared/testing/notes/server";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";

export function toolMemoryFixture(profile: string): Partial<typeof commands> {
  const notes = notesTestServer(profile);
  notes.seed("# Lisbon itinerary\n\nTake the morning train from Porto.");
  const tasks = resourceTestServer(profile);
  tasks.records.set("trip", taskRecord("trip", "Book the train", { area: null }));
  const automations = fakeNative();
  const download: DownloadView = {
    id: "ticket",
    filename: "train-ticket.pdf",
    created_at: "1800000000",
    revision: "1",
    source: "https://example.com",
    received: "4096",
    total: "4096",
    state: "completed",
    insecure: false,
    error: null,
  };
  return {
    noteCall: notes.call,
    resourceCall: tasks.call,
    areaCall: async () => ({ kind: "areas", items: [] }),
    automationCall: (_profile, _area, request) => automations.call(request),
    timeCall: async (_profile, request) =>
      request.kind === "focus_days"
        ? { kind: "focus_days", days: [] }
        : {
            kind: "report",
            buckets: Array.from({ length: request.buckets }, () => ({ browse: 120, work: 60 })),
            previous: { browse: 1800, work: 600 },
            sites: [{ site: "github.com", opens: 3, seconds: 900, series: [], icon: null }],
          },
    downloadCall: async (_profile, request) =>
      request.kind === "updates"
        ? {
            kind: "updates",
            entries: [download],
            removed: [],
            cleanup: { running: false, error: null },
          }
        : {
            kind: "page",
            entries: [download],
            next: null,
            supported: true,
            cleanup: { running: false, error: null },
          },
  };
}
