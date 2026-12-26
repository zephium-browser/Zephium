import { afterEach, expect, test, vi } from "vitest";
import type {
  WorkSiteAccessResponseV1,
  WorkSiteAccessV1,
  WorkSiteChangeV1,
  WorkSiteRowV1,
} from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  sites: null as null | ((profile: string) => Promise<WorkSiteAccessResponseV1>),
  set: null as
    null | ((profile: string, change: WorkSiteChangeV1) => Promise<WorkSiteAccessResponseV1>),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workSites: (profile: string) => host.sites!(profile),
    workSetSite: (profile: string, change: WorkSiteChangeV1) => host.set!(profile, change),
  });
});

const { WorkSitesSession, siteOf } = await import("../sites.svelte");

test("a typed site works without the static URL parser", () => {
  class WebViewURL extends URL {}
  Object.defineProperty(WebViewURL, "parse", { value: undefined });
  vi.stubGlobal("URL", WebViewURL);
  try {
    expect(siteOf("HTTPS://App.Example.COM:8443/docs")).toBe("example.com");
    expect(siteOf("example.com:99999")).toBeNull();
    expect(siteOf("https://[")).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const row = (site: string, access: WorkSiteAccessV1 = "always"): WorkSiteRowV1 => ({
  site,
  name: site,
  access,
  sensitive: false,
});
const answer = (
  sites: WorkSiteRowV1[],
  error: WorkSiteAccessResponseV1["error"] = null,
): WorkSiteAccessResponseV1 => ({ version: 1, profile, sites, error });

afterEach(() => {
  host.sites = null;
  host.set = null;
});

test("a list read that started before a change cannot replace the change's answer", async () => {
  const answers: Array<(response: WorkSiteAccessResponseV1) => void> = [];
  host.sites = () => new Promise((done) => answers.push(done));
  host.set = () => new Promise((done) => answers.push(done));
  const session = new WorkSitesSession(profile);
  const reading = session.start();
  const changed = session.set("slack.com", "always");
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  answers[1]!(answer([row("slack.com")]));
  expect(await changed).toBe(true);
  answers[0]!(answer([]));
  await reading;
  expect(session.sites.map((site) => site.site)).toEqual(["slack.com"]);
  session.dispose();
});

test("a list read that started before a change cannot mark the sites unavailable", async () => {
  const answers: Array<(response: WorkSiteAccessResponseV1) => void> = [];
  host.sites = () => new Promise((done) => answers.push(done));
  host.set = () => new Promise((done) => answers.push(done));
  const session = new WorkSitesSession(profile);
  const reading = session.start();
  const changed = session.set("slack.com", "always");
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  answers[1]!(answer([row("slack.com")]));
  expect(await changed).toBe(true);
  answers[0]!(answer([], "unavailable"));
  await reading;
  expect(session.unavailable).toBe(false);
  expect(session.sites.map((site) => site.site)).toEqual(["slack.com"]);
  session.dispose();
});

test("a refused change does not discard the initial site list", async () => {
  const pending: Array<(response: WorkSiteAccessResponseV1) => void> = [];
  host.sites = () => new Promise((done) => pending.push(done));
  host.set = async () => answer([], "unavailable");
  const session = new WorkSitesSession(profile);
  const reading = session.start();
  expect(await session.set("example.com", "always")).toBe(false);
  pending[0]!(answer([row("slack.com")]));
  await reading;
  expect(session.sites[0]?.site).toBe("slack.com");
  session.dispose();
});
