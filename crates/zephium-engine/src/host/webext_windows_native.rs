//! Windows native messaging hosts: registry discovery, stdio framing and
//! process custody, mirroring `zephium-webext-macos/src/native.rs`.
//!
//! The hidden extension host page owns the browser channel. The extension id
//! used for permission checks and `allowed_origins` comes from the verified
//! install bound to that page, never from a JS payload.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};

use serde_json::{json, Value};
use zephium_core::extensions::ExtensionRuntimeInstance;
use zephium_core::ids::{ExtensionInstallId, ProfileId};

use crate::MainThreadDispatch;

/// Chrome's limit for a message from a host.
const MAX_FROM_HOST: usize = 1024 * 1024;
/// Matches the macOS adapter's outbound ceiling.
const MAX_TO_HOST: usize = 64 * 1024 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_HOSTS_PER_EXTENSION: usize = 8;
const MAX_PHYSICAL_HOSTS: usize = 64;
const MAX_OUTBOUND_FRAMES: usize = 32;
const MAX_QUEUED_BYTES: usize = 128 * 1024 * 1024;
const MAX_INBOUND_EVENTS: usize = 8;
const MAX_INBOUND_BYTES: usize = 2 * MAX_FROM_HOST;

/// Upper bound for a native bridge frame from the hidden host page. The
/// largest valid extension message is `MAX_TO_HOST` JSON bytes plus the
/// broker envelope (`kind`, `op`, `channel`, `host`).
pub(super) const MAX_BRIDGE_MESSAGE: usize = MAX_TO_HOST + 64 * 1024;

const PERMISSION: &str = "Access to native messaging requires nativeMessaging permission.";
const NOT_FOUND: &str = "Specified native messaging host not found.";
const FORBIDDEN: &str = "Access to the specified native messaging host is forbidden.";
const INVALID_NAME: &str = "Invalid native messaging host name specified.";
const EXITED: &str = "Native host has exited.";
const TOO_LARGE: &str = "Message exceeded maximum allowed size.";
const TOO_MANY: &str = "Too many native messaging hosts are running.";
const FROM_HOST_TOO_LARGE: &str =
    "Native host sent a message that exceeded the maximum allowed size.";
const INVALID_JSON: &str = "Native host sent a message that is not valid JSON.";

static PHYSICAL_HOSTS: AtomicUsize = AtomicUsize::new(0);
static QUEUED_BYTES: AtomicUsize = AtomicUsize::new(0);
/// Per extension id across profiles; bounded by `MAX_PHYSICAL_HOSTS`.
static EXTENSION_HOSTS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum ChannelKey {
    Port(u64),
    Request(u64),
}

pub(super) enum HostEvent {
    Message(Value, usize),
    Closed(Option<String>),
}

#[derive(Default)]
pub(super) struct NativeMessaging {
    installs: HashMap<(ProfileId, ExtensionInstallId), InstallHosts>,
}

#[derive(Default)]
struct InstallHosts {
    ports: HashMap<u64, Host>,
    requests: HashMap<u64, Host>,
}

struct Host {
    runtime: ExtensionRuntimeInstance,
    outbound: Outbound,
}

impl NativeMessaging {
    fn count(&self, profile: ProfileId, install: ExtensionInstallId) -> usize {
        self.installs
            .get(&(profile, install))
            .map_or(0, |hosts| hosts.ports.len() + hosts.requests.len())
    }

    fn hosts_mut(&mut self, profile: ProfileId, install: ExtensionInstallId) -> &mut InstallHosts {
        self.installs.entry((profile, install)).or_default()
    }

    fn remove_port(
        &mut self,
        profile: ProfileId,
        install: ExtensionInstallId,
        channel: u64,
        runtime: ExtensionRuntimeInstance,
    ) -> bool {
        let key = (profile, install);
        let mut removed = false;
        let mut empty = false;
        if let Some(hosts) = self.installs.get_mut(&key) {
            if hosts
                .ports
                .get(&channel)
                .is_some_and(|host| host.runtime == runtime)
            {
                hosts.ports.remove(&channel);
                removed = true;
            }
            empty = hosts.ports.is_empty() && hosts.requests.is_empty();
        }
        if empty {
            self.installs.remove(&key);
        }
        removed
    }

    fn remove_request(
        &mut self,
        profile: ProfileId,
        install: ExtensionInstallId,
        request: u64,
        runtime: ExtensionRuntimeInstance,
    ) -> bool {
        let key = (profile, install);
        let mut removed = false;
        let mut empty = false;
        if let Some(hosts) = self.installs.get_mut(&key) {
            if hosts
                .requests
                .get(&request)
                .is_some_and(|host| host.runtime == runtime)
            {
                hosts.requests.remove(&request);
                removed = true;
            }
            empty = hosts.ports.is_empty() && hosts.requests.is_empty();
        }
        if empty {
            self.installs.remove(&key);
        }
        removed
    }

    pub(super) fn close_runtime(&mut self, runtime: ExtensionRuntimeInstance) {
        let key = (runtime.profile(), runtime.install_id());
        let mut empty = false;
        if let Some(hosts) = self.installs.get_mut(&key) {
            hosts.ports.retain(|_, host| host.runtime != runtime);
            hosts.requests.retain(|_, host| host.runtime != runtime);
            empty = hosts.ports.is_empty() && hosts.requests.is_empty();
        }
        if empty {
            self.installs.remove(&key);
        }
    }

    pub(super) fn close_install(&mut self, profile: ProfileId, install: ExtensionInstallId) {
        self.installs.remove(&(profile, install));
    }

    pub(super) fn close_profile(&mut self, profile: ProfileId) {
        self.installs.retain(|(owner, _), _| *owner != profile);
    }

    pub(super) fn close_all(&mut self) {
        self.installs.clear();
    }
}

/// Rust-side identity check: the install that owns the hidden page must equal
/// the sender identity captured for that page, and the reviewed permission
/// gate must be open.
fn native_identity(
    installed: &str,
    sender_extension: &str,
    external_allowed: bool,
) -> Result<(), String> {
    if installed != sender_extension || !external_allowed {
        return Err(PERMISSION.into());
    }
    Ok(())
}

fn json_id(value: &Value) -> Option<u64> {
    value.as_u64().filter(|id| *id > 0 && *id <= (1u64 << 53))
}

impl crate::host::EngineHost {
    pub(super) fn handle_native_bridge(
        &mut self,
        runtime: ExtensionRuntimeInstance,
        sender_extension: &str,
        value: Value,
    ) {
        let profile = runtime.profile();
        let install_id = runtime.install_id();
        let Some((extension, external_allowed)) = self
            .windows_extensions
            .installs
            .get(&(profile, install_id))
            .filter(|install| install.runtime == runtime)
            .map(|install| (install.id.clone(), install.external_native_messaging))
        else {
            return;
        };
        let op = value["op"].as_str().unwrap_or("");
        if let Err(error) = native_identity(&extension, sender_extension, external_allowed) {
            if op == "connect" {
                if let Some(channel) = json_id(&value["channel"]) {
                    self.post_native_to_install(
                        runtime,
                        &json!({"kind":"native","op":"disconnect","channel":channel,"error":error}),
                    );
                }
            } else if op == "send" {
                if let Some(request) = json_id(&value["requestId"]) {
                    self.post_native_to_install(
                        runtime,
                        &json!({"kind":"native","op":"reply","requestId":request,"error":error}),
                    );
                }
            }
            return;
        }
        match op {
            "connect" => {
                let Some(channel) = json_id(&value["channel"]) else {
                    return;
                };
                let host = value["host"].as_str().unwrap_or("");
                if self
                    .windows_extensions
                    .native_messaging
                    .installs
                    .get(&(profile, install_id))
                    .is_some_and(|hosts| hosts.ports.contains_key(&channel))
                {
                    self.windows_extensions
                        .native_messaging
                        .remove_port(profile, install_id, channel, runtime);
                }
                match self.spawn_native_host(runtime, &extension, host, ChannelKey::Port(channel)) {
                    Ok(outbound) => {
                        self.windows_extensions
                            .native_messaging
                            .hosts_mut(profile, install_id)
                            .ports
                            .insert(channel, Host { runtime, outbound });
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"connected","channel":channel}),
                        );
                    }
                    Err(error) => {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"disconnect","channel":channel,"error":error}),
                        );
                    }
                }
            }
            "send" => {
                let Some(request) = json_id(&value["requestId"]) else {
                    return;
                };
                let host = value["host"].as_str().unwrap_or("");
                let message = value.get("message").cloned().unwrap_or(Value::Null);
                let frame = match serde_json::to_vec(&message) {
                    Ok(frame) if frame.len() <= MAX_TO_HOST => frame,
                    _ => {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"reply","requestId":request,"error":TOO_LARGE}),
                        );
                        return;
                    }
                };
                if self
                    .windows_extensions
                    .native_messaging
                    .installs
                    .get(&(profile, install_id))
                    .is_some_and(|hosts| hosts.requests.contains_key(&request))
                {
                    self.windows_extensions
                        .native_messaging
                        .remove_request(profile, install_id, request, runtime);
                }
                let outbound = match self.spawn_native_host(
                    runtime,
                    &extension,
                    host,
                    ChannelKey::Request(request),
                ) {
                    Ok(outbound) => outbound,
                    Err(error) => {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"reply","requestId":request,"error":error}),
                        );
                        return;
                    }
                };
                self.windows_extensions
                    .native_messaging
                    .hosts_mut(profile, install_id)
                    .requests
                    .insert(request, Host { runtime, outbound });
                let sent = self
                    .windows_extensions
                    .native_messaging
                    .installs
                    .get_mut(&(profile, install_id))
                    .and_then(|hosts| hosts.requests.get(&request))
                    .is_some_and(|host| host.outbound.send(frame).is_ok());
                if !sent {
                    self.windows_extensions
                        .native_messaging
                        .remove_request(profile, install_id, request, runtime);
                    self.post_native_to_install(
                        runtime,
                        &json!({"kind":"native","op":"reply","requestId":request,"error":EXITED}),
                    );
                }
            }
            "message" => {
                let Some(channel) = json_id(&value["channel"]) else {
                    return;
                };
                let data = value.get("data").cloned().unwrap_or(Value::Null);
                let body = match serde_json::to_vec(&data) {
                    Ok(body) => body,
                    Err(_) => {
                        if self
                            .windows_extensions
                            .native_messaging
                            .remove_port(profile, install_id, channel, runtime)
                        {
                            self.post_native_to_install(
                                runtime,
                                &json!({"kind":"native","op":"disconnect","channel":channel,"error":EXITED}),
                            );
                        }
                        return;
                    }
                };
                if body.len() > MAX_TO_HOST {
                    if self
                        .windows_extensions
                        .native_messaging
                        .remove_port(profile, install_id, channel, runtime)
                    {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"disconnect","channel":channel,"error":TOO_LARGE}),
                        );
                    }
                    return;
                }
                let sent = self
                    .windows_extensions
                    .native_messaging
                    .installs
                    .get_mut(&(profile, install_id))
                    .and_then(|hosts| hosts.ports.get_mut(&channel))
                    .filter(|host| host.runtime == runtime)
                    .is_some_and(|host| host.outbound.send(body).is_ok());
                if !sent
                    && self
                        .windows_extensions
                        .native_messaging
                        .remove_port(profile, install_id, channel, runtime)
                {
                    self.post_native_to_install(
                        runtime,
                        &json!({"kind":"native","op":"disconnect","channel":channel,"error":EXITED}),
                    );
                }
            }
            "disconnect" => {
                if let Some(channel) = json_id(&value["channel"]) {
                    self.windows_extensions
                        .native_messaging
                        .remove_port(profile, install_id, channel, runtime);
                }
            }
            "cancel" => {
                if let Some(request) = json_id(&value["requestId"]) {
                    self.windows_extensions
                        .native_messaging
                        .remove_request(profile, install_id, request, runtime);
                }
            }
            _ => {}
        }
    }

    fn spawn_native_host(
        &mut self,
        runtime: ExtensionRuntimeInstance,
        extension: &str,
        host: &str,
        key: ChannelKey,
    ) -> Result<Outbound, String> {
        let profile = runtime.profile();
        let install = runtime.install_id();
        if self
            .windows_extensions
            .native_messaging
            .count(profile, install)
            >= MAX_HOSTS_PER_EXTENSION
        {
            return Err(TOO_MANY.into());
        }
        let path = find_host(host, extension)?;
        let dispatch = self.main_dispatch.clone();
        let deliver: Arc<dyn Fn(Vec<HostEvent>) + Send + Sync> = Arc::new(move |events| {
            super::dispatch::best_effort_with(move |host| {
                host.deliver_native_events(runtime, key, events)
            });
        });
        spawn(&path, extension, key, dispatch, deliver).map_err(|error| {
            eprintln!("extensions: native messaging host {host} failed to start: {error}");
            EXITED.to_string()
        })
    }

    pub(super) fn deliver_native_events(
        &mut self,
        runtime: ExtensionRuntimeInstance,
        key: ChannelKey,
        events: Vec<HostEvent>,
    ) {
        let profile = runtime.profile();
        let install = runtime.install_id();
        for event in events {
            match (event, key) {
                (HostEvent::Message(value, _), ChannelKey::Port(channel)) => {
                    let live = self
                        .windows_extensions
                        .native_messaging
                        .installs
                        .get(&(profile, install))
                        .and_then(|hosts| hosts.ports.get(&channel))
                        .is_some_and(|host| host.runtime == runtime);
                    if live {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"message","channel":channel,"data":value}),
                        );
                    }
                }
                (HostEvent::Message(value, _), ChannelKey::Request(request)) => {
                    if self
                        .windows_extensions
                        .native_messaging
                        .remove_request(profile, install, request, runtime)
                    {
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"reply","requestId":request,"data":value}),
                        );
                    }
                }
                (HostEvent::Closed(error), ChannelKey::Port(channel)) => {
                    if self
                        .windows_extensions
                        .native_messaging
                        .remove_port(profile, install, channel, runtime)
                    {
                        let error = error.unwrap_or_else(|| EXITED.into());
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"disconnect","channel":channel,"error":error}),
                        );
                    }
                }
                (HostEvent::Closed(error), ChannelKey::Request(request)) => {
                    if self
                        .windows_extensions
                        .native_messaging
                        .remove_request(profile, install, request, runtime)
                    {
                        let error = error.unwrap_or_else(|| EXITED.into());
                        self.post_native_to_install(
                            runtime,
                            &json!({"kind":"native","op":"reply","requestId":request,"error":error}),
                        );
                    }
                }
            }
        }
    }

    fn post_native_to_install(&self, runtime: ExtensionRuntimeInstance, payload: &Value) {
        let Some(install) = self
            .windows_extensions
            .installs
            .get(&(runtime.profile(), runtime.install_id()))
            .filter(|install| install.runtime == runtime)
        else {
            return;
        };
        install.post_json(payload);
    }

    pub(super) fn close_native_for_runtime(&mut self, runtime: ExtensionRuntimeInstance) {
        self.windows_extensions
            .native_messaging
            .close_runtime(runtime);
    }

    pub(super) fn close_native_for_profile(&mut self, profile: ProfileId) {
        self.windows_extensions
            .native_messaging
            .close_profile(profile);
    }
}

struct PhysicalPermit {
    extension: String,
}

impl PhysicalPermit {
    fn acquire(extension: &str) -> io::Result<Self> {
        let mut hosts = EXTENSION_HOSTS
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let count = hosts
            .iter()
            .find(|(id, _)| id == extension)
            .map_or(0, |(_, count)| *count);
        if count >= MAX_HOSTS_PER_EXTENSION {
            return Err(io::Error::other(
                "too many physical native hosts for this extension",
            ));
        }
        PHYSICAL_HOSTS
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |count| {
                (count < MAX_PHYSICAL_HOSTS).then_some(count + 1)
            })
            .map_err(|_| io::Error::other("too many physical native hosts"))?;
        if let Some(entry) = hosts.iter_mut().find(|(id, _)| id == extension) {
            entry.1 += 1;
        } else {
            hosts.push((extension.to_owned(), 1));
        }
        Ok(Self {
            extension: extension.to_owned(),
        })
    }
}

impl Drop for PhysicalPermit {
    fn drop(&mut self) {
        let mut hosts = EXTENSION_HOSTS
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = hosts.iter_mut().find(|(id, _)| id == &self.extension) {
            entry.1 = entry.1.saturating_sub(1);
            if entry.1 == 0 {
                hosts.retain(|(id, _)| id != &self.extension);
            }
        }
        drop(hosts);
        PHYSICAL_HOSTS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ChildCustody {
    child: Child,
    permit: Option<PhysicalPermit>,
}

impl Drop for ChildCustody {
    fn drop(&mut self) {
        let _ = self.child.kill();
        if self.child.wait().is_err() {
            // Unknown reap status keeps capacity reserved instead of allowing
            // a replacement child to escape the physical process ceiling.
            if let Some(permit) = self.permit.take() {
                std::mem::forget(permit);
            }
        }
    }
}

struct QueuedFrame {
    body: Vec<u8>,
    bytes: Arc<AtomicUsize>,
}

impl Drop for QueuedFrame {
    fn drop(&mut self) {
        self.bytes.fetch_sub(self.body.len(), Ordering::AcqRel);
        QUEUED_BYTES.fetch_sub(self.body.len(), Ordering::AcqRel);
    }
}

struct Outbound {
    sender: mpsc::SyncSender<QueuedFrame>,
    stop: mpsc::SyncSender<()>,
    closed: Arc<AtomicBool>,
    bytes: Arc<AtomicUsize>,
    inbox: Arc<Inbox>,
}

impl Outbound {
    fn send(&self, body: Vec<u8>) -> Result<(), ()> {
        if self.closed.load(Ordering::Acquire) || body.len() > MAX_TO_HOST {
            return Err(());
        }
        let length = body.len();
        if self
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |bytes| {
                bytes
                    .checked_add(length)
                    .filter(|bytes| *bytes <= MAX_TO_HOST)
            })
            .is_err()
        {
            self.close();
            return Err(());
        }
        if QUEUED_BYTES
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |bytes| {
                bytes
                    .checked_add(length)
                    .filter(|bytes| *bytes <= MAX_QUEUED_BYTES)
            })
            .is_err()
        {
            self.bytes.fetch_sub(length, Ordering::AcqRel);
            self.close();
            return Err(());
        }
        if self
            .sender
            .try_send(QueuedFrame {
                body,
                bytes: self.bytes.clone(),
            })
            .is_err()
        {
            self.close();
            return Err(());
        }
        Ok(())
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.inbox.finish(None);
        let _ = self.stop.try_send(());
    }
}

impl Drop for Outbound {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Default)]
struct InboxState {
    events: VecDeque<HostEvent>,
    bytes: usize,
    scheduled: bool,
    terminal: bool,
}

struct Inbox {
    state: Mutex<InboxState>,
    drained: Condvar,
    dispatch: MainThreadDispatch,
    deliver: Arc<dyn Fn(Vec<HostEvent>) + Send + Sync>,
}

impl Inbox {
    fn push(self: &Arc<Self>, event: HostEvent) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let bytes = match &event {
            HostEvent::Message(_, bytes) => *bytes,
            HostEvent::Closed(_) => 0,
        };
        // Blocking only this pipe reader lets the OS pipe backpressure the
        // host without an unbounded queue.
        while !state.terminal
            && (state.events.len() >= MAX_INBOUND_EVENTS || state.bytes + bytes > MAX_INBOUND_BYTES)
        {
            let Ok(next) = self.drained.wait(state) else {
                return false;
            };
            state = next;
        }
        if state.terminal {
            return false;
        }
        state.bytes += bytes;
        state.events.push_back(event);
        let scheduled = self.mark_scheduled(&mut state);
        drop(state);
        if scheduled {
            self.schedule_task();
        }
        true
    }

    fn finish(self: &Arc<Self>, error: Option<String>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.terminal {
            return;
        }
        state.terminal = true;
        self.drained.notify_all();
        state.events.push_back(HostEvent::Closed(error));
        let scheduled = self.mark_scheduled(&mut state);
        drop(state);
        if scheduled {
            self.schedule_task();
        }
    }

    fn mark_scheduled(&self, state: &mut InboxState) -> bool {
        if state.scheduled {
            return false;
        }
        state.scheduled = true;
        true
    }

    fn schedule_task(self: &Arc<Self>) {
        let task = self.clone();
        let accepted = (self.dispatch)(Box::new(move || task.drain()));
        if !accepted {
            if let Ok(mut state) = self.state.lock() {
                state.scheduled = false;
                state.events.clear();
                state.bytes = 0;
                self.drained.notify_all();
            }
        }
    }

    fn drain(self: &Arc<Self>) {
        let events: Vec<HostEvent> = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            state.bytes = 0;
            state.scheduled = false;
            let events = std::mem::take(&mut state.events);
            self.drained.notify_all();
            events.into_iter().collect()
        };
        if !events.is_empty() {
            (self.deliver)(events);
        }
    }
}

/// The independent supervisor owns the child, not the blocking writer. Stop
/// kills that exact host and reaps it without a main-loop timer or polling.
fn spawn(
    path: &Path,
    extension: &str,
    key: ChannelKey,
    dispatch: MainThreadDispatch,
    deliver: Arc<dyn Fn(Vec<HostEvent>) + Send + Sync>,
) -> io::Result<Outbound> {
    let _ = key;
    let permit = PhysicalPermit::acquire(extension)?;
    let mut command = Command::new(path);
    command
        .arg(format!("chrome-extension://{extension}/"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(directory) = path.parent() {
        command.current_dir(directory);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a host console must never flash or steal focus.
        command.creation_flags(0x0800_0000);
    }
    let mut custody = ChildCustody {
        child: command.spawn()?,
        permit: Some(permit),
    };
    let (Some(mut input), Some(mut output), Some(mut error_pipe)) = (
        custody.child.stdin.take(),
        custody.child.stdout.take(),
        custody.child.stderr.take(),
    ) else {
        return Err(io::Error::other(
            "the host's standard streams are unavailable",
        ));
    };
    let (stop, stopped) = mpsc::sync_channel(1);
    let (sender, receiver) = mpsc::sync_channel::<QueuedFrame>(MAX_OUTBOUND_FRAMES);
    let closed = Arc::new(AtomicBool::new(false));
    let inbox = Arc::new(Inbox {
        state: Mutex::new(InboxState::default()),
        drained: Condvar::new(),
        dispatch,
        deliver,
    });
    let outbound = Outbound {
        sender,
        stop: stop.clone(),
        closed: closed.clone(),
        bytes: Arc::new(AtomicUsize::new(0)),
        inbox: inbox.clone(),
    };
    let supervised_inbox = inbox.clone();
    std::thread::Builder::new()
        .name("zephium-native-host-custody".into())
        .spawn(move || {
            let _ = stopped.recv();
            drop(custody);
            closed.store(true, Ordering::Release);
            supervised_inbox.finish(None);
        })?;
    let writer_stop = stop.clone();
    std::thread::Builder::new()
        .name("zephium-native-host-writer".into())
        .spawn(move || {
            for frame in receiver {
                let written = input
                    .write_all(&(frame.body.len() as u32).to_le_bytes())
                    .and_then(|()| input.write_all(&frame.body))
                    .and_then(|()| input.flush());
                if written.is_err() {
                    break;
                }
            }
            drop(input);
            let _ = writer_stop.try_send(());
        })?;
    std::thread::Builder::new()
        .name("zephium-native-host-stderr".into())
        .spawn(move || {
            // Always drain stderr so a chatty host can never block on its pipe.
            let _ = io::copy(&mut error_pipe, &mut io::sink());
        })?;
    std::thread::Builder::new()
        .name("zephium-native-host-reader".into())
        .spawn(move || {
            let error = loop {
                match read_frame(&mut output) {
                    Ok(Some((message, bytes))) => {
                        if !inbox.push(HostEvent::Message(message, bytes)) {
                            break None;
                        }
                    }
                    Ok(None) => break None,
                    Err(error) => break Some(error),
                }
            };
            // Report the precise failure before stop wakes custody, which
            // would otherwise finish the inbox with a generic close.
            inbox.finish(error);
            let _ = stop.try_send(());
        })?;
    Ok(outbound)
}

/// Reads one length-prefixed JSON message; `None` at the end of the stream.
fn read_frame(stream: &mut impl Read) -> Result<Option<(Value, usize)>, String> {
    let mut length = [0u8; 4];
    match stream.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Error when communicating with the native messaging host: {error}"
            ))
        }
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FROM_HOST {
        return Err(FROM_HOST_TOO_LARGE.into());
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).map_err(|error| {
        format!("Error when communicating with the native messaging host: {error}")
    })?;
    serde_json::from_slice(&body)
        .map(|message| Some((message, length)))
        .map_err(|_| INVALID_JSON.into())
}

fn read_manifest(path: &Path) -> Option<Value> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// Chrome's rule: lowercase letters, digits, underscores and single dots
/// between them. It also keeps the name from leaving the manifest directory.
fn valid_host_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RegistryRoot {
    CurrentUser,
    LocalMachine,
}

/// User registrations win over machine ones; both registry views are checked.
fn registry_locations(host: &str) -> [(RegistryRoot, bool, String); 4] {
    let key = format!("Software\\Google\\Chrome\\NativeMessagingHosts\\{host}");
    [
        (RegistryRoot::CurrentUser, true, key.clone()),
        (RegistryRoot::CurrentUser, false, key.clone()),
        (RegistryRoot::LocalMachine, true, key.clone()),
        (RegistryRoot::LocalMachine, false, key),
    ]
}

/// Finds the first registration that admits `extension` among manifest paths.
fn find_host_in_manifests(
    manifests: &[PathBuf],
    host: &str,
    extension: &str,
) -> Result<PathBuf, String> {
    if !valid_host_name(host) {
        return Err(INVALID_NAME.into());
    }
    let origin = format!("chrome-extension://{extension}/");
    let mut forbidden = false;
    for manifest_path in manifests {
        let Some(manifest) = read_manifest(manifest_path) else {
            continue;
        };
        if manifest.get("name").and_then(Value::as_str) != Some(host)
            || manifest.get("type").and_then(Value::as_str) != Some("stdio")
        {
            continue;
        }
        let Some(raw) = manifest
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
        else {
            continue;
        };
        let raw = Path::new(raw);
        let path = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            match manifest_path.parent() {
                Some(directory) => directory.join(raw),
                None => raw.to_path_buf(),
            }
        };
        if !path.is_file() {
            continue;
        }
        let allowed = manifest
            .get("allowed_origins")
            .and_then(Value::as_array)
            .is_some_and(|origins| origins.iter().any(|entry| entry.as_str() == Some(&origin)));
        if allowed {
            return Ok(path);
        }
        forbidden = true;
    }
    Err(if forbidden {
        FORBIDDEN.into()
    } else {
        NOT_FOUND.into()
    })
}

fn find_host(host: &str, extension: &str) -> Result<PathBuf, String> {
    if !valid_host_name(host) {
        return Err(INVALID_NAME.into());
    }
    let manifests = registry_manifest_paths(host);
    find_host_in_manifests(&manifests, host, extension)
}

#[cfg(target_os = "windows")]
fn registry_manifest_paths(host: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (root, view64, key) in registry_locations(host) {
        let root = match root {
            RegistryRoot::CurrentUser => windows::Win32::System::Registry::HKEY_CURRENT_USER,
            RegistryRoot::LocalMachine => windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
        };
        let view = if view64 {
            windows::Win32::System::Registry::KEY_WOW64_64KEY
        } else {
            windows::Win32::System::Registry::KEY_WOW64_32KEY
        };
        if let Some(path) = read_registry_default(root, &key, view) {
            let path = PathBuf::from(path);
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

#[cfg(target_os = "windows")]
fn read_registry_default(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ,
        REG_VALUE_TYPE,
    };
    let wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(wide.as_ptr()),
            Some(0),
            KEY_READ | view,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let result = (|| {
        let mut kind = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR::null(),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS || size == 0 || size > 1024 * 1024 {
            return None;
        }
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return None;
        }
        let mut bytes = vec![0u8; size as usize];
        let mut actual = size;
        let status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR::null(),
                None,
                Some(&mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&mut actual),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        bytes.truncate(actual as usize);
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let end = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16(&units[..end]).ok()?;
        if text.is_empty() {
            return None;
        }
        if kind == REG_EXPAND_SZ {
            expand_environment(&text)
        } else {
            Some(text)
        }
    })();
    let _ = unsafe { RegCloseKey(key) };
    result
}

#[cfg(target_os = "windows")]
fn expand_environment(value: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let source: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), None) };
    if needed == 0 {
        return None;
    }
    let mut buffer = vec![0u16; needed as usize];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buffer)) };
    if written == 0 || written > needed {
        return None;
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16(&buffer[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::OnceLock;
    use std::time::Duration;

    const EXTENSION: &str = "aeblfdkhhhdcdjpifhhbdiojplfjncoa";

    fn register(root: &Path, name: &str, path: &str, origins: &[&str]) -> PathBuf {
        std::fs::create_dir_all(root).unwrap();
        let manifest = json!({
            "name": name,
            "description": "Test host",
            "path": path,
            "type": "stdio",
            "allowed_origins": origins,
        });
        let file = root.join(format!("{name}.json"));
        std::fs::write(&file, manifest.to_string()).unwrap();
        file
    }

    #[test]
    fn host_names_follow_chrome_rules() {
        assert!(valid_host_name("com.1password.1password"));
        assert!(valid_host_name("com.8bit.bitwarden"));
        for name in [
            "",
            ".com",
            "com.",
            "com..x",
            "Com.x",
            "../etc/passwd",
            "a/b",
            "a-b",
        ] {
            assert!(!valid_host_name(name), "{name}");
        }
    }

    #[test]
    fn registry_probes_cover_user_and_machine_in_both_views() {
        let probes = registry_locations("com.example.host");
        assert_eq!(probes.len(), 4);
        assert_eq!(
            probes.map(|(root, view64, key)| (root, view64, key)),
            [
                (
                    RegistryRoot::CurrentUser,
                    true,
                    "Software\\Google\\Chrome\\NativeMessagingHosts\\com.example.host".to_owned()
                ),
                (
                    RegistryRoot::CurrentUser,
                    false,
                    "Software\\Google\\Chrome\\NativeMessagingHosts\\com.example.host".to_owned()
                ),
                (
                    RegistryRoot::LocalMachine,
                    true,
                    "Software\\Google\\Chrome\\NativeMessagingHosts\\com.example.host".to_owned()
                ),
                (
                    RegistryRoot::LocalMachine,
                    false,
                    "Software\\Google\\Chrome\\NativeMessagingHosts\\com.example.host".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn finds_the_first_registration_that_admits_the_extension() {
        let dir = std::env::temp_dir().join(format!("zephium-native-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let host = dir.join("host.exe");
        std::fs::write(&host, b"fixture").unwrap();
        let host_str = host.to_string_lossy().into_owned();
        let origin = format!("chrome-extension://{EXTENSION}/");
        let first = register(
            &dir.join("user"),
            "com.example.host",
            &host_str,
            &["chrome-extension://otherotherotherotherotherotherot/"],
        );
        let second = register(
            &dir.join("machine"),
            "com.example.host",
            &host_str,
            &[&origin],
        );
        register(
            &dir.join("user"),
            "com.example.relative",
            "host.exe",
            &[&origin],
        );
        std::fs::write(dir.join("user").join("host.exe"), b"fixture").unwrap();
        register(
            &dir.join("user"),
            "com.example.badtype",
            &host_str,
            &[&origin],
        );
        let bad = dir.join("user").join("com.example.badtype.json");
        let mut manifest: Value = serde_json::from_slice(&std::fs::read(&bad).unwrap()).unwrap();
        manifest["type"] = json!("page");
        std::fs::write(&bad, manifest.to_string()).unwrap();

        let manifests = [first.clone(), second.clone()];
        assert_eq!(
            find_host_in_manifests(&manifests, "com.example.host", EXTENSION),
            Ok(host.clone())
        );
        assert!(
            find_host_in_manifests(&manifests[..1], "com.example.host", EXTENSION)
                .unwrap_err()
                .contains("forbidden")
        );
        // A relative path resolves against the manifest's own directory.
        let relative = dir.join("user").join("com.example.relative.json");
        let resolved =
            find_host_in_manifests(&[relative], "com.example.relative", EXTENSION).unwrap();
        assert!(resolved.ends_with("host.exe"));
        assert_eq!(
            find_host_in_manifests(&[bad], "com.example.badtype", EXTENSION).unwrap_err(),
            NOT_FOUND
        );
        assert!(
            find_host_in_manifests(&manifests, "com.example.missing", EXTENSION)
                .unwrap_err()
                .contains("not found")
        );
        assert!(find_host_in_manifests(&manifests, "../escape", EXTENSION)
            .unwrap_err()
            .contains("Invalid"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn frames_are_length_prefixed_json_within_chrome_limits() {
        let mut stream = Vec::new();
        for message in [json!({ "a": 1 }), json!("text")] {
            let body = serde_json::to_vec(&message).unwrap();
            stream.extend((body.len() as u32).to_le_bytes());
            stream.extend(body);
        }
        let mut reader = stream.as_slice();
        assert_eq!(
            read_frame(&mut reader).map(|frame| frame.map(|(value, _)| value)),
            Ok(Some(json!({ "a": 1 })))
        );
        assert_eq!(
            read_frame(&mut reader).map(|frame| frame.map(|(value, _)| value)),
            Ok(Some(json!("text")))
        );
        assert!(matches!(read_frame(&mut reader), Ok(None)));

        let oversized = ((MAX_FROM_HOST + 1) as u32).to_le_bytes();
        assert!(read_frame(&mut oversized.as_slice())
            .unwrap_err()
            .contains("maximum"));
        let invalid = [&3u32.to_le_bytes()[..], b"{x}"].concat();
        assert!(read_frame(&mut invalid.as_slice())
            .unwrap_err()
            .contains("JSON"));
    }

    #[test]
    fn rust_identity_never_trusts_payload_fields() {
        assert!(native_identity(EXTENSION, EXTENSION, true).is_ok());
        assert_eq!(
            native_identity(EXTENSION, "otherotherotherotherotherotherot", true).unwrap_err(),
            PERMISSION
        );
        assert_eq!(
            native_identity(EXTENSION, EXTENSION, false).unwrap_err(),
            PERMISSION
        );
    }

    fn mock_host() -> &'static PathBuf {
        static HOST: OnceLock<PathBuf> = OnceLock::new();
        HOST.get_or_init(|| {
            let dir =
                std::env::temp_dir().join(format!("zephium-mock-host-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let source = dir.join("mock.rs");
            let exe = dir.join("mock-host.exe");
            std::fs::write(
                &source,
                r#"
use std::io::{Read, Write};
fn read_frame() -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    let mut input = std::io::stdin();
    input.read_exact(&mut len).ok()?;
    let n = u32::from_le_bytes(len) as usize;
    let mut body = vec![0u8; n];
    input.read_exact(&mut body).ok()?;
    Some(body)
}
fn write_frame(body: &[u8]) {
    let mut out = std::io::stdout();
    let _ = out.write_all(&(body.len() as u32).to_le_bytes());
    let _ = out.write_all(body);
    let _ = out.flush();
}
fn main() {
    let origin = std::env::args().nth(1).unwrap_or_default();
    while let Some(body) = read_frame() {
        let text = String::from_utf8_lossy(&body).into_owned();
        if text.contains("\"op\":\"pid\"") {
            write_frame(format!("{{\"pid\":{}}}", std::process::id()).as_bytes());
        } else if text.contains("\"op\":\"origin\"") {
            write_frame(format!("{{\"origin\":\"{origin}\"}}").as_bytes());
        } else if text.contains("\"op\":\"echo\"") {
            write_frame(&body);
        } else if text.contains("\"op\":\"stderr\"") {
            let mut err = std::io::stderr();
            let chunk = vec![b'x'; 1024 * 1024];
            for _ in 0..2 { let _ = err.write_all(&chunk); }
            let _ = err.flush();
            write_frame(b"{\"drained\":true}");
        } else if text.contains("\"op\":\"invalid\"") {
            write_frame(b"not-json");
        } else if text.contains("\"op\":\"oversized\"") {
            let mut out = std::io::stdout();
            let _ = out.write_all(&(1024u32 * 1024 + 1).to_le_bytes());
            let _ = out.flush();
        } else if text.contains("\"op\":\"exit\"") {
            return;
        } else if text.contains("\"op\":\"multi\"") {
            write_frame(b"{\"seq\":1}");
            write_frame(b"{\"seq\":2}");
        }
    }
}
"#,
            )
            .unwrap();
            let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
            let status = Command::new(rustc)
                .args(["--edition=2021", "-O", "-o"])
                .arg(&exe)
                .arg(&source)
                .status()
                .expect("rustc is available to build the mock host");
            assert!(status.success(), "mock host compilation failed");
            exe
        })
    }

    struct Channels {
        dispatch: MainThreadDispatch,
        deliver: Arc<dyn Fn(Vec<HostEvent>) + Send + Sync>,
        events: mpsc::Receiver<Vec<HostEvent>>,
    }

    fn test_channels() -> Channels {
        let (sender, events) = mpsc::channel();
        Channels {
            dispatch: Arc::new(|task| {
                task();
                true
            }),
            deliver: Arc::new(move |events| {
                let _ = sender.send(events);
            }),
            events,
        }
    }

    fn next_event(events: &mpsc::Receiver<Vec<HostEvent>>) -> HostEvent {
        let batch = events
            .recv_timeout(Duration::from_secs(10))
            .expect("native host event");
        batch.into_iter().next().expect("event in batch")
    }

    #[test]
    fn mock_host_round_trips_messages_origin_and_drains_stderr() {
        let channels = test_channels();
        let outbound = spawn(
            mock_host(),
            EXTENSION,
            ChannelKey::Port(1),
            channels.dispatch,
            channels.deliver,
        )
        .unwrap();

        let echo = json!({"op":"echo","value":{"a":1}});
        outbound.send(serde_json::to_vec(&echo).unwrap()).unwrap();
        match next_event(&channels.events) {
            HostEvent::Message(value, _) => assert_eq!(value, echo),
            HostEvent::Closed(error) => panic!("host closed: {error:?}"),
        }

        outbound
            .send(serde_json::to_vec(&json!({"op":"origin"})).unwrap())
            .unwrap();
        match next_event(&channels.events) {
            HostEvent::Message(value, _) => {
                assert_eq!(value["origin"], format!("chrome-extension://{EXTENSION}/"));
            }
            HostEvent::Closed(error) => panic!("host closed: {error:?}"),
        }

        // 2 MiB on stderr would deadlock a host whose pipe is not drained.
        outbound
            .send(serde_json::to_vec(&json!({"op":"stderr"})).unwrap())
            .unwrap();
        match next_event(&channels.events) {
            HostEvent::Message(value, _) => assert_eq!(value["drained"], true),
            HostEvent::Closed(error) => panic!("host closed: {error:?}"),
        }
        drop(outbound);
    }

    #[test]
    fn mock_host_errors_and_eof_are_reported() {
        let channels = test_channels();
        let outbound = spawn(
            mock_host(),
            EXTENSION,
            ChannelKey::Port(2),
            channels.dispatch,
            channels.deliver,
        )
        .unwrap();
        outbound
            .send(serde_json::to_vec(&json!({"op":"invalid"})).unwrap())
            .unwrap();
        match next_event(&channels.events) {
            HostEvent::Closed(Some(error)) => assert!(error.contains("JSON"), "{error}"),
            other => panic!(
                "expected JSON error, got {}",
                match other {
                    HostEvent::Message(..) => "message",
                    HostEvent::Closed(None) => "clean close",
                    HostEvent::Closed(Some(_)) => "error",
                }
            ),
        }
        drop(outbound);

        let channels = test_channels();
        let outbound = spawn(
            mock_host(),
            EXTENSION,
            ChannelKey::Port(3),
            channels.dispatch,
            channels.deliver,
        )
        .unwrap();
        outbound
            .send(serde_json::to_vec(&json!({"op":"oversized"})).unwrap())
            .unwrap();
        match next_event(&channels.events) {
            HostEvent::Closed(Some(error)) => assert!(error.contains("maximum"), "{error}"),
            _ => panic!("expected oversized error"),
        }
        drop(outbound);

        let channels = test_channels();
        let outbound = spawn(
            mock_host(),
            EXTENSION,
            ChannelKey::Port(4),
            channels.dispatch,
            channels.deliver,
        )
        .unwrap();
        outbound
            .send(serde_json::to_vec(&json!({"op":"exit"})).unwrap())
            .unwrap();
        match next_event(&channels.events) {
            HostEvent::Closed(None) => {}
            _ => panic!("expected clean EOF close"),
        }
        drop(outbound);
    }

    #[test]
    fn dropping_a_port_kills_and_reaps_its_host_process() {
        let channels = test_channels();
        let outbound = spawn(
            mock_host(),
            EXTENSION,
            ChannelKey::Port(5),
            channels.dispatch,
            channels.deliver,
        )
        .unwrap();
        outbound
            .send(serde_json::to_vec(&json!({"op":"pid"})).unwrap())
            .unwrap();
        let pid = match next_event(&channels.events) {
            HostEvent::Message(value, _) => value["pid"].as_u64().expect("pid") as u32,
            HostEvent::Closed(error) => panic!("host closed: {error:?}"),
        };
        drop(outbound);
        let exited = (0..100).any(|_| {
            use windows::Win32::Foundation::WAIT_OBJECT_0;
            use windows::Win32::System::Threading::{
                OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
            };
            // SAFETY: test only queries the mock child process by its reported pid.
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
            match handle {
                Ok(handle) => {
                    // SAFETY: the handle is owned by this scope.
                    let result = unsafe { WaitForSingleObject(handle, 50) };
                    // SAFETY: closes the handle opened above.
                    let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
                    if result == WAIT_OBJECT_0 {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    false
                }
                Err(_) => true,
            }
        });
        assert!(exited, "closing the port left its child process running");
    }

    #[test]
    fn inbound_inbox_blocks_when_full_and_resumes_on_drain() {
        let inbox = Arc::new(Inbox {
            state: Mutex::new(InboxState {
                scheduled: true,
                ..Default::default()
            }),
            drained: Condvar::new(),
            dispatch: Arc::new(|task| {
                task();
                true
            }),
            deliver: Arc::new(|_| {}),
        });
        for _ in 0..MAX_INBOUND_EVENTS {
            assert!(inbox.push(HostEvent::Message(Value::Null, 1)));
        }
        let reader = inbox.clone();
        let (sent, received) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            sent.send(reader.push(HostEvent::Message(Value::Null, 1)))
                .unwrap();
        });
        assert!(received.recv_timeout(Duration::from_millis(100)).is_err());
        inbox.finish(None);
        worker.join().unwrap();
        let state = inbox.state.lock().unwrap();
        assert_eq!(state.events.len(), MAX_INBOUND_EVENTS + 1);
        assert!(matches!(state.events.back(), Some(HostEvent::Closed(None))));
    }
}
