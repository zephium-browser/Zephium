import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { GithubCallV1, GithubReplyV1 } from "$shared/ipc/bindings";
import { GithubSession } from "$domain/github";
import GithubConnect from "../components/GithubConnect.svelte";

const native = vi.hoisted(() => ({ github: vi.fn(), open: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    githubCall: ((profile: string, call: GithubCallV1) => native.github(profile, call)) as never,
    browserOpenUrl: native.open as never,
  });
});

const PROFILE = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
let state: GithubReplyV1;
let answers: Partial<Record<GithubCallV1["kind"], (call: GithubCallV1) => GithubReplyV1>>;
const calls: GithubCallV1[] = [];
const disconnected: GithubReplyV1 = {
  kind: "status",
  state: "disconnected",
  login: null,
  paused_reason: null,
};

beforeEach(() => {
  calls.length = 0;
  state = disconnected;
  answers = {};
  native.open.mockImplementation(async () => ({ accepted: true, operation_id: null }));
  native.github.mockImplementation(async (_profile: string, call: GithubCallV1) => {
    calls.push(call);
    const answer = answers[call.kind];
    if (answer) return answer(call);
    if (call.kind === "status") return state;
    return { kind: "error", error: { kind: "unavailable" } };
  });
});

let session: GithubSession | null = null;
afterEach(() => {
  session?.dispose();
  session = null;
  vi.clearAllMocks();
});

async function mount(props: Record<string, unknown> = {}) {
  await page.viewport(360, 480);
  session = new GithubSession(PROFILE);
  await session.start();
  return render(GithubConnect, { session, ...props });
}

test("a device code is GitHub's to enter: copied, opened at GitHub only, and stopped on Cancel", async () => {
  answers.connect_device = () => ({
    kind: "device",
    user_code: "WDJB-MJHT",
    verification_uri: "https://github.com/login/device",
    flow: "01J9ZQ3V6Q4M8Y2K7T5R1N0B3Q",
    expires_in: 900,
  });
  const screen = await mount();
  await screen.getByRole("button", { name: "Sign in with GitHub" }).click();
  await expect.element(screen.getByText("WDJB-MJHT")).toBeVisible();
  await expect.element(screen.getByText(/15 more minutes/u)).toBeVisible();
  await screen.getByRole("button", { name: "Open GitHub" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("https://github.com/login/device", true);
  await screen.getByRole("button", { name: "Cancel" }).click();
  await expect.element(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeVisible();
  expect(screen.container.textContent).not.toContain("expired");
  expect(calls.some((call) => call.kind === "poll_device")).toBe(false);
});

test("a code pointing anywhere but GitHub's device page is never shown", async () => {
  answers.connect_device = () => ({
    kind: "device",
    user_code: "EVIL-CODE",
    verification_uri: "https://github.com.evil.example/login/device",
    flow: "01J9ZQ3V6Q4M8Y2K7T5R1N0B3Q",
    expires_in: 900,
  });
  const screen = await mount();
  await screen.getByRole("button", { name: "Sign in with GitHub" }).click();
  await expect.element(screen.getByText("Couldn’t reach GitHub. Try again.")).toBeVisible();
  expect(screen.container.textContent).not.toContain("EVIL-CODE");
  expect(native.open).not.toHaveBeenCalled();
});

test("the CLI's own trouble says what to run", async () => {
  answers.import_gh = () => ({ kind: "error", error: { kind: "github", error: "auth" } });
  const screen = await mount({ cli: "signed_out" });
  await expect.element(screen.getByText(/gh auth login first/u)).toBeVisible();
  await screen.getByRole("button", { name: "Use my GitHub CLI sign-in" }).click();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("The GitHub CLI isn’t signed in. Run gh auth login, then try again.");
});

test("a connection is disconnected only after asking", async () => {
  state = { kind: "status", state: "connected", login: "octocat", paused_reason: null };
  answers.disconnect = () => {
    state = disconnected;
    return disconnected;
  };
  const screen = await mount();
  await expect.element(screen.getByText("Connected as octocat")).toBeVisible();
  await screen.getByRole("button", { name: "Disconnect…" }).click();
  await expect
    .element(screen.getByText("Linked tasks stop syncing. Nothing changes on GitHub."))
    .toBeVisible();
  expect(calls.some((call) => call.kind === "disconnect")).toBe(false);
  await screen.getByRole("button", { name: "Disconnect", exact: true }).click();
  await expect.element(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeVisible();
});

test("a paused connection says why and offers to connect again", async () => {
  state = { kind: "status", state: "paused", login: "octocat", paused_reason: "signed_out" };
  const screen = await mount();
  await expect.element(screen.getByText("Syncing is paused")).toBeVisible();
  await expect.element(screen.getByText("GitHub signed this connection out.")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Use my GitHub CLI sign-in" }))
    .toBeVisible();
});

test("a status that cannot be read says so and can be asked again", async () => {
  answers.status = () => ({ kind: "error", error: { kind: "unavailable" } });
  const screen = await mount();
  await expect.element(screen.getByText("Couldn’t check GitHub.")).toBeVisible();
  delete answers.status;
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeVisible();
});

// Last: what it learns lasts for the life of the module, as it does for the app.
test("without a built-in sign-in, the CLI sign-in becomes the way in", async () => {
  answers.connect_device = () => ({ kind: "error", error: { kind: "not_configured" } });
  answers.import_gh = () => {
    state = { kind: "status", state: "connected", login: "octocat", paused_reason: null };
    return { kind: "connected", login: "octocat" };
  };
  const screen = await mount({ cli: "signed_in" });
  await screen.getByRole("button", { name: "Sign in with GitHub" }).click();
  await expect.element(screen.getByText(/isn’t available in this version yet/u)).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Sign in with GitHub" }))
    .not.toBeInTheDocument();
  expect(screen.container.querySelector('[role="alert"]')).toBeNull();
  await screen.getByRole("button", { name: "Use my GitHub CLI sign-in" }).click();
  await expect.element(screen.getByText("Connected as octocat")).toBeVisible();
  expect(calls.filter((call) => call.kind === "import_gh")).toHaveLength(1);
  screen.unmount();

  // Remembered for the app's life: no surface offers the button again.
  const again = await mount({ cli: "missing" });
  state = disconnected;
  await session!.refresh();
  await expect.element(again.getByRole("button", { name: "Get the GitHub CLI" })).toBeVisible();
  expect(again.container.textContent).not.toContain("Sign in with GitHub");
  await again.getByRole("button", { name: "Get the GitHub CLI" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("https://cli.github.com/", true);
});
