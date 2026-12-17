//! Native window boundary. A Client is issued for the current browser scope.
//! Drop stale clients after a change of window, space or profile.
pub mod about;
pub mod account;
pub mod agents;
mod blocker_service;
pub mod browser;
pub mod browser_import;
pub mod cards;
pub mod control;
pub mod control_install;
pub mod credentials;
pub mod data_export;
pub mod default_browser;
pub mod desk_agent;
mod desk_agent_projection;
pub mod diagnostic_report;
pub mod diagnostics;
pub mod home;
pub mod keymap;
mod ledger;
pub mod login_item;
pub mod media;
pub mod menu_text;
pub mod notes;
pub mod page_assist;
pub mod page_source;
pub mod profiles;
pub mod raster;
pub mod search;
mod search_providers;
pub mod spaces;
mod startup;
pub mod system;
pub mod system_time;
pub mod tab_previews;
pub mod webext;
#[cfg(windows)]
mod windows_log;
pub mod work;
mod work_activity;
mod work_operations;
mod work_provider;
use browser::*;
use ledger::*;
use serde::{Deserialize, Serialize};
pub use startup::{Config, Host, ProfileDirectory};
use std::collections::{HashMap, VecDeque};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};
pub use zephium_app::{ChromePresentation, ShutdownOutcome};
use zephium_app::{Command, Handle};
use zephium_core::ports::chrome::ChromeFrame;
use zephium_core::{
    ids::{ItemId, ProfileId},
    ports::store::Store,
};
pub use zephium_ipc::Projection;
use zephium_store::SqliteStore;
pub use zephium_updater as updater;

static NEXT_OPERATION_ID: AtomicU64 = AtomicU64::new(1);
const MAX_OPERATION_LEDGER_ENTRIES: usize = 1024;
fn write_diagnostic(args: std::fmt::Arguments<'_>) {
    eprintln!("{args}");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

pub enum Event {
    Ready,
    OnboardingDue,
    ExtensionMenu {
        profile: ProfileId,
        command: String,
    },
    PageAssist(Box<zephium_ipc::page_assist::PageAssistChangedV1>),
    ControlNeeds(ProfileId),
    ControlSettings(ProfileId),
    AccountChanged,
    Connection(work::connections::Connection),
    Credentials(credentials::BrowserCredentialCapabilityView),
    HomeMap(Box<home::HomeMapChangedV1>),
    HomeReading(Box<home::HomeReadingV1>),
    Reminder(ProfileId, zephium_core::ids::ResourceId, String),
    ReminderPermission,
    MonitorNotice(ProfileId, String),
    System(ProfileId, Vec<zephium_ipc::system::SystemTopicV1>),
    SystemResync,
    Resource(system::ResourceChanged),
    Import(browser_import::ImportJobView),
    AgentTiles(zephium_ipc::agent_session::AgentTilesChanged),
    AgentSessions(zephium_ipc::agent_session::AgentSessionsChanged),
    AgentLinks(zephium_ipc::agent_session::AgentLinksChanged),
    AgentNeeds(zephium_ipc::agent_session::AgentNeedsChanged),
    StartupFailed,
    Terminal(zephium_app::ShellTerminalFailure),
    Projection(Box<Projection>),
    Position(ChromeFrame),
    Present(Box<ChromePresentation>, Presentation),
    Restore {
        revision: u64,
        items: Box<zephium_ipc::ItemsState>,
        receipt: Presentation,
    },
    DownloadsChanged(ProfileId),
    Notes(zephium_core::notes::NoteChanges),
    Reveal(std::path::PathBuf),
    KeymapChanged,
    WorkModelsChanged,
    WorkHumanChanged(zephium_ipc::work::WorkHumanChangedV1),
    Shortcut {
        item: ItemId,
        command: String,
    },
    Capture {
        id: ItemId,
        profile: ProfileId,
        page: zephium_core::tasks::TaskContext,
        selection: String,
    },
}

/// Complete only after painting the requested revision and rechecking the
/// visible address, title and active item. A discarded request fails closed.
pub struct Presentation(Option<zephium_app::ChromePresentationCallback>);
impl Presentation {
    pub fn complete(mut self, presented: bool) {
        if let Some(done) = self.0.take() {
            done(presented);
        }
    }
}
impl Drop for Presentation {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(false);
        }
    }
}
#[derive(Clone)]
struct Events(async_channel::Sender<Event>);
impl Events {
    fn send(&self, event: Event) -> bool {
        if self.0.try_send(event).is_err() {
            self.0.close();
            return false;
        }
        true
    }
}
impl zephium_core::ports::chrome::Chrome for Events {
    fn position(&self, frame: ChromeFrame) -> bool {
        self.send(Event::Position(frame))
    }
}
impl zephium_app::PresentationChrome for Events {
    fn apply_tab_for_presentation(
        &self,
        request: ChromePresentation,
        done: zephium_app::ChromePresentationCallback,
    ) -> zephium_app::ChromePresentationDispatch {
        self.send(Event::Present(Box::new(request), Presentation(Some(done))));
        zephium_app::ChromePresentationDispatch::Scheduled
    }
    fn restore_browser_chrome(
        &self,
        revision: u64,
        items: zephium_ipc::ItemsState,
        done: zephium_app::ChromePresentationCallback,
    ) -> zephium_app::ChromePresentationDispatch {
        self.send(Event::Restore {
            revision,
            items: Box::new(items),
            receipt: Presentation(Some(done)),
        });
        zephium_app::ChromePresentationDispatch::Scheduled
    }
}
struct Services {
    reader: zephium_public_fetch::PublicReader,
    routes: zephium_public_fetch::RouteSource,
    temporary: bool,
    assistant: OnceLock<Arc<zephium_work_composition::page_assist::PageAssist>>,
    engine: Arc<zephium_engine::WebviewEngine>,
    #[cfg(target_os = "macos")]
    dispatch: zephium_engine::MainThreadDispatch,
    home: home::HomeHost,
    shell: Handle,
    agents: agents::Sessions,
    control: Arc<control::ControlState>,
    workers: system::Workers,
    spaces: Mutex<Option<(ProfileId, Vec<zephium_ipc::SpaceView>)>>,
    media: zephium_store::MediaStore,
    frames: zephium_store::WorkFrameStore,
    imports: browser_import::ImportJobs,
    store: Arc<SqliteStore>,
    events: Events,
    ledger: OperationLedger,
    keymap: keymap::Keymap,
    size: Mutex<Option<zephium_core::geometry::Size>>,
    scope: Mutex<Option<Arc<zephium_ipc::PanelOwner>>>,
    closing: Arc<AtomicBool>,
    operations: work_operations::WorkOperations,
    providers: Arc<work_provider::WorkProviders>,
    extensions: Arc<webext::WebExtensions>,
    runtime: tokio::runtime::Handle,
}
impl Services {
    fn client(self: &Arc<Self>) -> Option<Client> {
        let owner = self.scope.lock().ok()?.clone()?;
        let client = Client {
            services: self.clone(),
            owner,
        };
        client.current().then_some(client)
    }

    fn project(self: &Arc<Self>, projection: Projection) {
        let _guard = self.runtime.enter();
        match &projection {
            Projection::WebExtensionAccessRemoved(removal) => {
                webext::access_removed(&self.extensions, removal.clone())
            }
            Projection::DeskErased { profile, erasure } => {
                self.providers.activity.forget_desks(*profile, erasure)
            }
            Projection::Profiles(view, areas) => {
                control::profiles(&self.control, view);
                self.workers.follow(self, view, areas)
            }
            Projection::Tab(tab) => {
                page_assist::observe_tab(tab);
                control::observe_tab(&self.control, tab)
            }
            Projection::Items(items) => {
                page_assist::observe_items(items);
                if let Ok(mut spaces) = self.spaces.lock() {
                    *spaces = items
                        .profile
                        .as_ref()
                        .and_then(|p| ProfileId::parse(&p.id))
                        .map(|p| (p, items.spaces.clone()));
                }
            }
            Projection::PanelOwner(owner) => {
                let mut scope = self.scope.lock().unwrap_or_else(|e| e.into_inner());
                if scope.as_deref() != Some(owner) {
                    search_providers::cancel_all();
                    *scope = Some(Arc::new(owner.clone()));
                }
            }
            Projection::OperationProcessed(op) => {
                record_and_deliver_operation(&self.ledger, op.clone(), |op| {
                    self.operations.preference_processed(op);
                    self.events
                        .send(Event::Projection(Box::new(Projection::OperationProcessed(
                            op.clone(),
                        ))))
                });
                return;
            }
            Projection::MapPage(shown) => self.keymap.set_map_page_shown(*shown),
            Projection::Layout(layout) => self
                .keymap
                .set_work_pane_shown(layout.work_pane.as_ref().is_some_and(|p| p.presented)),
            Projection::UiCommand(id) => {
                if let Some((key, value)) = id
                    .strip_prefix("preference.")
                    .and_then(|s| s.split_once('='))
                {
                    page_assist::preference_changed(key, value);
                    if key.starts_with("search.") {
                        search_providers::cancel_all();
                    }
                    let locale = key == "ui.language" && menu_text::set_language(Some(value));
                    if self.keymap.follow_preference(key, value) || locale {
                        self.events.send(Event::KeymapChanged);
                    }
                }
            }
            _ => {}
        }
        self.events.send(Event::Projection(Box::new(projection)));
    }
}

#[derive(Clone)]
pub struct Client {
    services: Arc<Services>,
    owner: Arc<zephium_ipc::PanelOwner>,
}
impl Client {
    pub async fn finish_onboarding(&self) -> bool {
        if !self.current() {
            return false;
        }
        let store = self.services.store.clone();
        tokio::task::spawn_blocking(move || zephium_app::finish_onboarding(store.as_ref()))
            .await
            .unwrap_or(false)
    }
    pub fn extension_counts(&self) -> Option<(usize, usize)> {
        self.current().then(|| self.services.extensions.counts())
    }
    pub fn scope(&self) -> &zephium_ipc::PanelOwner {
        &self.owner
    }
    pub fn current(&self) -> bool {
        !self.services.closing.load(Ordering::Acquire)
            && self.services.scope.lock().is_ok_and(|s| {
                s.as_ref()
                    .is_some_and(|scope| Arc::ptr_eq(scope, &self.owner))
            })
    }
    pub fn operation_status(&self, id: &str) -> zephium_ipc::OperationStatus {
        if !self.current() {
            return zephium_ipc::OperationStatus::Unknown;
        }
        self.services.ledger.status(id)
    }
    pub fn reconcile(&self) -> Vec<zephium_ipc::OperationDisposition> {
        if !self.current() {
            return Vec::new();
        }
        self.services.ledger.processed()
    }
    pub fn acknowledge(&self, id: &str) -> bool {
        self.current() && self.services.ledger.acknowledge(id)
    }
    pub fn command(
        &self,
        command: &'static zephium_core::commands::CommandSpec,
    ) -> zephium_ipc::OperationAdmission {
        let id = zephium_core::commands::runs_as(command.id);
        if !self.current()
            || zephium_core::commands::get(id).is_none()
            || !self.services.keymap.offers(id)
        {
            return rejected_operation();
        }
        dispatch_operation(self, &self.services.shell, Command::Run(id.into()))
    }
    pub fn external_links(&self, arguments: impl IntoIterator<Item = String>) -> bool {
        use zephium_core::navigation::{external_target, MAX_EXTERNAL_TARGETS};
        let urls: Vec<_> = arguments
            .into_iter()
            .filter_map(|s| external_target(&s))
            .take(MAX_EXTERNAL_TARGETS)
            .map(|u| u.to_string())
            .collect();
        !urls.is_empty()
            && self.current()
            && self.services.shell.dispatch(Command::OpenExternal(urls))
    }
    pub fn set_window_size(&self, size: zephium_core::geometry::Size) -> bool {
        self.current()
            && [size.width, size.height]
                .iter()
                .all(|n| n.is_finite() && *n > 0. && *n <= MAX_WINDOW_COORDINATE)
            && self.services.shell.dispatch(Command::SetWindowSize(size))
            && self.services.size.lock().is_ok_and(|mut s| {
                *s = Some(size);
                true
            })
    }
    pub fn set_visible(&self, visible: bool) -> bool {
        self.current()
            && self
                .services
                .shell
                .dispatch(Command::SetWindowVisible(visible))
    }
    pub fn set_focused(&self, focused: bool) -> bool {
        self.current()
            && self
                .services
                .shell
                .dispatch(Command::SetWindowFocused(focused))
    }
}
fn trusted_web_url(url: &str) -> bool {
    url.len() <= 8192
        && !url.chars().any(char::is_control)
        && url::Url::parse(url).is_ok_and(|parsed| {
            matches!(parsed.scheme(), "https" | "http")
                && parsed.host_str().is_some()
                && parsed.username().is_empty()
                && parsed.password().is_none()
        })
}

#[cfg(test)]
#[test]
fn discarded_presentation_cannot_release_a_hidden_page() {
    let (tx, rx) = std::sync::mpsc::channel();
    let receipt = || {
        let tx = tx.clone();
        Presentation(Some(Box::new(move |shown| tx.send(shown).unwrap())))
    };
    drop(receipt());
    receipt().complete(true);
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [false, true]);
}
