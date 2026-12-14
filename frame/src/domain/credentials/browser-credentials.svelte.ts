import type { BrowserCredentialCapabilityView } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

let capability = $state.raw<BrowserCredentialCapabilityView | null>(null);
let requestBusy = $state(false);
let activation = 0;
let reads = 0;
let stop: (() => void) | null = null;

export function current(): BrowserCredentialCapabilityView | null {
  return capability;
}

export function busy(): boolean {
  return requestBusy;
}

export async function activate(): Promise<void> {
  const token = ++activation;
  stop?.();
  stop = null;
  capability = null;
  requestBusy = false;

  const unsubscribe = await events.browserCredentialCapabilityChanged.listen((event) => {
    if (token !== activation) return;
    reads += 1;
    capability = event.payload;
    requestBusy = false;
  });
  if (token !== activation) {
    unsubscribe();
    return;
  }
  stop = unsubscribe;
  const read = ++reads;
  try {
    const next = await commands.browserCredentialCapability();
    if (token === activation && read === reads) capability = next;
  } catch {
    if (token === activation && read === reads) capability = null;
  }
}

export function deactivate(): void {
  activation += 1;
  stop?.();
  stop = null;
  capability = null;
  requestBusy = false;
}

export async function requestPasskeyAuthorization(): Promise<void> {
  if (requestBusy || capability?.can_request_passkey_authorization !== true) return;
  const token = activation;
  const read = ++reads;
  requestBusy = true;
  try {
    if (!(await commands.browserPasskeyAuthorizationRequest())) {
      if (token !== activation || read !== reads) return;
      requestBusy = false;
      const next = await commands.browserCredentialCapability();
      if (token === activation && read === reads) capability = next;
    }
  } catch {
    if (token === activation && read === reads) requestBusy = false;
  }
}
