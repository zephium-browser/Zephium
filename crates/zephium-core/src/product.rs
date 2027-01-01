//! Profile-owned product state. References describe content and never grant access to it.
pub use crate::{
    home::SearchId,
    ids::{CardId, GroupId, ItemId, ProfileId, ResourceId, SpaceId, WorkId},
    spaces::SpaceLook,
    tasks::{Date, Repeat, TaskState},
    work::WorkEnvironmentId as WorkspaceId,
};
use crate::{navigation, work::environment::valid_work_coordinates};
use serde::{Deserialize, Serialize};

mod planner;
pub use planner::*;

pub type Revision = i64;
pub const MAX_FIELD_DRAFTS: usize = 64;
pub const MAX_FIELD_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FieldPlace {
    pub workspace: WorkspaceId,
    pub page: Option<CardId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagePosition {
    pub scroll: i32,
    pub zoom_percent: u16,
}

/// One of the first pictures a search showed, small, as a JPEG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPicture {
    pub name: String,
    /// The page it is from, where that is known.
    pub page: Option<String>,
    pub body: Vec<u8>,
}

/// A page that was closed and can be opened again where it stood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedPage {
    pub card: CardId,
    pub revision: Revision,
    pub title: String,
    pub url: String,
    /// Unix seconds; not known for those closed before it was written down.
    pub at: Option<i64>,
}

/// Which closed pages go together with the visits that are forgotten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Forgotten {
    All,
    /// Closed between two moments, Unix seconds, end exclusive.
    Between(i64, i64),
    Site(String),
    Page {
        url: String,
        start: i64,
    },
}

/// A step of the canvas as it was before closed pages were taken from it.
#[derive(Clone, Debug)]
pub struct ClosedStep {
    pub workspace: WorkspaceId,
    pub revision: Revision,
    pub step: String,
    pub at: i64,
}

pub const MAX_SELECTION: usize = 4096;

/// Who changed something on a canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Author {
    #[default]
    Person,
    /// The chat, at their word. They take it back like something of their own.
    Chat,
    Run(ResourceId),
    /// Nobody asked for it.
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub workspace: Option<WorkspaceId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    pub look: SpaceLook,
    pub order: i32,
    pub context: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Camera {
    pub x: i32,
    pub y: i32,
    pub zoom_milli: u16,
    /// What was seen there. Rows stand elsewhere until all of them has been
    /// read again, and the view is found by this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Landmark>,
}

/// A card, and where it stood when the view was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landmark {
    pub card: CardId,
    pub x: i32,
    pub y: i32,
}

impl Camera {
    pub fn is_valid(&self) -> bool {
        let is_there = crate::work::environment::valid_work_coordinates;
        self.zoom_milli > 0
            && is_there(self.x, self.y)
            && self.at.is_none_or(|at| is_there(at.x, at.y))
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            zoom_milli: 1000,
            at: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    /// Host of the first kept page, without path, credentials or query.
    pub site: Option<String>,
    /// The first kept page itself, for its picture.
    pub page: Option<String>,
    /// What was searched for last there and has pictures of its own.
    pub found: Option<CardId>,
    /// What its first kept pages are called.
    pub pages: Vec<std::sync::Arc<str>>,
    /// Display only, derived from content while the workspace is unnamed.
    pub hint: Option<std::sync::Arc<str>>,
    pub id: WorkspaceId,
    pub space: SpaceId,
    pub name: String,
    pub day: Option<Date>,
    pub camera: Camera,
    pub opened_ms: Option<i64>,
    pub seen: Revision,
    pub changed: Revision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
}

impl Bounds {
    pub fn valid(self) -> bool {
        valid_work_coordinates(self.x, self.y) && self.width > 0 && self.height > 0
    }
}

/// The longest note a canvas keeps, in bytes.
pub const MAX_CANVAS_NOTE: usize = 64 * 1024;

/// How wide a note lies there until somebody makes it wider.
pub const NOTE_WIDE: u16 = 280;

/// A note that nobody made wider is no wider than this. A table always is, and
/// a document is [`DOCUMENT`].
pub const NOTE_WIDEST: u16 = 360;

/// How large a file lies on a canvas that shows nothing of itself.
pub const FILE: (u16, u16) = (260, 76);

/// How large a picture lies on a canvas until somebody changes it.
pub fn picture_size(wide: u32, high: u32) -> (u16, u16) {
    const WIDE: u32 = 320;
    let high = u64::from(high) * u64::from(WIDE) / u64::from(wide.max(1));
    (WIDE as u16, high.clamp(120, 480) as u16)
}

/// How large a document lies on the canvas: a page to write on.
pub const DOCUMENT: (u16, u16) = (640, 820);

/// How large a note lies on the canvas: as high as its words are, so that they
/// can be read where they lie. A table is as large as what it holds.
pub fn note_size(words: &str) -> (u16, u16) {
    const ACROSS: usize = 31;
    const MOST: usize = 18;
    if let Some(table) = crate::notes::table::Table::whole(words) {
        return table_size(&table);
    }
    let rows = words.trim_end().lines().take(MOST).map(|line| {
        let long = line.chars().take(ACROSS * MOST).count();
        long.div_ceil(ACROSS).max(1)
    });
    let height = match rows.sum::<usize>().min(MOST) as u16 {
        0 | 1 => 56,
        rows => 40 + rows * 22,
    };
    (NOTE_WIDE, height)
}

/// The same from its letters alone. Whoever draws it measures it and says so.
fn table_size(table: &crate::notes::table::Table) -> (u16, u16) {
    /// A letter, the air beside a cell, and how narrow and wide a column is.
    const LETTER: usize = 7;
    const AIR: usize = 46;
    const COLUMN: (usize, usize) = (80, 320);
    /// What stands over the rows and what is free under them, and one row.
    const NAMED: usize = 54;
    const ROW: usize = 30;
    const FREE: usize = 36;
    const WIDEST: usize = 1120;
    const HIGHEST: usize = 760;
    let columns = table.columns.iter().enumerate().map(|(at, column)| {
        let cells = table.rows.iter().map(|row| row[at].as_str());
        let all = cells.chain([column.name.as_str()]);
        let long = all.map(|cell| cell.lines().next().unwrap_or_default().chars().count());
        match long.max().unwrap_or(0) {
            0 => COLUMN.0 * 2,
            long => (long * LETTER + AIR).clamp(COLUMN.0, COLUMN.1),
        }
    });
    let wide = (columns.sum::<usize>() + FREE).clamp(usize::from(NOTE_WIDEST) + 12, WIDEST);
    let high = (NAMED + (table.rows.len() + 2) * ROW).min(HIGHEST);
    (wide as u16, high as u16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacedBy {
    Person,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Field,
    External,
    App(ResourceId),
    Card(CardId),
    Search(CardId),
    /// The stable entry key survives page navigation and changes in map order.
    Result(CardId, u64),
    Agent(CardId),
}

impl Origin {
    pub fn parent(self) -> Option<CardId> {
        match self {
            Self::Card(id) | Self::Search(id) | Self::Result(id, _) | Self::Agent(id) => Some(id),
            _ => None,
        }
    }
    pub fn accepts(self, parent: &CardKind) -> bool {
        match self {
            Self::Search(_) | Self::Result(..) => matches!(parent, CardKind::Search(_)),
            Self::Agent(_) => matches!(parent, CardKind::AgentSession(_) | CardKind::Objective(_)),
            Self::Card(_) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardKind {
    Page(ItemId),
    Note(ResourceId),
    Task(ResourceId),
    Image(ResourceId),
    File(ResourceId),
    Search(SearchId),
    Answer(ResourceId),
    Calendar,
    Table(ResourceId),
    AgentSession(ResourceId),
    WorkflowBoard(ResourceId),
    Piece(ResourceId),
    Objective(WorkId),
    Artifact {
        work: WorkId,
        execution: crate::work::WorkExecutionId,
        artifact: crate::work::WorkArtifactId,
        part: Option<ArtifactPart>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactPart {
    Subject(u16),
    Finding(u16),
    Source(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: CardId,
    pub kind: CardKind,
    pub title: String,
    pub origin: Origin,
    pub group: GroupId,
    pub bounds: Bounds,
    pub placed_by: PlacedBy,
    pub open: bool,
    pub changed: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
}

/// Private to the local profile. Never serialize this into an address or history entry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPdf {
    pub path: std::path::PathBuf,
    pub bookmark: Option<String>,
}
impl std::fmt::Debug for LocalPdf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalPdf")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMetadata {
    pub document: Option<LocalPdf>,
    pub url: String,
    pub position: PagePosition,
    pub anonymous: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPage {
    pub app: ResourceId,
    /// Handle for the native page machinery. Never a placement or a card grant.
    pub view: CardId,
    pub page: ItemId,
    pub title: String,
    pub saved: PageMetadata,
    pub open: bool,
    pub muted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Home {
    pub workspace: Option<WorkspaceId>,
    pub app: Option<ResourceId>,
    pub sidebar_scroll: u32,
    pub pages: Vec<AppPage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppAction {
    Show(ResourceId),
    Home(ResourceId),
    Hide(ResourceId),
    Close(ResourceId),
    Mute(ResourceId, bool),
    Reorder(ResourceId, usize),
    Remove(ResourceId),
    Make(CardId),
    Keep(ResourceId, WorkspaceId, Option<Bounds>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub pages: std::collections::BTreeMap<CardId, PageMetadata>,
    pub outline: Vec<CardId>,
    pub workspace: Workspace,
    pub cards: Vec<Card>,
    pub groups: Vec<Group>,
    /// When somebody was last at a row, where that was later than its newest
    /// card came.
    pub used: std::collections::BTreeMap<GroupId, i64>,
    pub connections: Vec<(CardId, CardId)>,
    pub removed_since_open: Vec<CardId>,
    pub tasks_changed_since_open: Vec<ResourceId>,
}

/// A canvas as it was when they left it, and when else they left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub canvas: Canvas,
    pub at: i64,
    /// The end of every time they were at it, the earliest first. What is
    /// there now is not among them.
    pub left: Vec<i64>,
}

/// Neither is there for a run that is at work or came to nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunSays {
    pub came: Option<String>,
    pub asks: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub id: ResourceId,
    pub title: String,
    pub url: String,
    pub order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub profile: ProfileId,
    pub revision: Revision,
    pub spaces: Vec<Space>,
    pub active: Vec<Workspace>,
    /// Most recently removed ordinary workspace in the requested space.
    pub removed_space: Option<(SpaceId, Revision, String)>,
    pub removed_workspace: Option<WorkspaceId>,
    pub apps: Vec<App>,
    pub home: Box<Home>,
    pub canvas: Option<Canvas>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagePlace {
    pub url: String,
    pub selector: String,
    pub quote: String,
}

impl AppliesTo {
    pub fn includes(self, scope: Scope) -> bool {
        match self {
            Self::Profile => true,
            Self::Space(id) => scope.space == id,
            Self::Workspace(id) => scope.workspace == Some(id),
        }
    }
}

impl PagePlace {
    pub fn valid(&self) -> bool {
        valid_url(&self.url) && bounded(&self.selector, 2048) && text(&self.quote, 4096)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Condition {
    Appeared,
    TextEquals(String),
    Below(i64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub at: PagePlace,
    pub condition: Condition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Observation {
    Present,
    Text(String),
    Number(i64),
}

impl Watch {
    pub fn satisfied(&self, at: &PagePlace, value: &Observation) -> bool {
        self.at == *at
            && match (&self.condition, value) {
                (Condition::Appeared, Observation::Present) => true,
                (Condition::TextEquals(want), Observation::Text(got)) => want == got,
                (Condition::Below(limit), Observation::Number(got)) => got < limit,
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Owner {
    Person,
    Agent,
    OutsideAgent(ResourceId),
    Workflow(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskContext {
    pub owner: Owner,
    pub workspace: Option<WorkspaceId>,
    pub cards: Vec<CardId>,
    pub source: Option<PagePlace>,
    pub watch: Option<Watch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub plan: Box<TaskPlan>,
    pub id: ResourceId,
    pub title: String,
    pub notes: String,
    pub due: Option<Date>,
    pub due_time: Option<String>,
    pub deadline: Option<Date>,
    pub repeat: Option<Repeat>,
    pub project: Option<ResourceId>,
    pub context: TaskContext,
    pub state: TaskState,
    pub run: bool,
    pub review: bool,
}

impl Task {
    pub fn complete(&mut self, today: Date) {
        if let Some(next) = self
            .repeat
            .zip(self.due)
            .and_then(|(r, d)| r.next_after(d, today))
        {
            self.due = Some(next);
            self.state = TaskState::Ready;
        } else {
            self.state = TaskState::Done;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attention {
    Decision(ResourceId),
    Review(ResourceId),
    Due(ResourceId),
    Inbox(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Visit(String),
    Open {
        url: String,
        name: String,
    },
    /// A handoff to the person. The entered text is never part of a step.
    Ask {
        url: String,
        name: String,
    },
    Read(PagePlace),
    /// Descriptive only. Replay must stop for approval before any side effect.
    Action {
        at: PagePlace,
        description: String,
    },
    Instruction(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub id: ResourceId,
    pub name: String,
    pub at: PagePlace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub hour: u8,
    pub minute: u8,
    pub weekdays: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: ResourceId,
    pub name: String,
    pub command: String,
    pub steps: Vec<Step>,
    pub collects: Vec<Collection>,
    pub schedule: Option<Schedule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    pub id: ResourceId,
    pub picture: ResourceId,
    pub value: String,
    pub captured_ms: i64,
    pub stale: bool,
}

impl Piece {
    /// Only a small scalar is needed for the next run's comparison.
    pub fn baseline(&self) -> Option<String> {
        (self.value.len() <= 256 && !self.value.starts_with('[')).then(|| self.value.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultBoard {
    /// An image cited in an answer. Workflow pictures belong to their pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<ResourceId>,
    pub summary: String,
    pub pieces: Vec<Piece>,
    /// Where the one thing it came to can be seen, the best place first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<ShownAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came: Option<Came>,
}

/// Where a thing can be seen.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShownAt {
    pub url: String,
    /// A page that names a picture of it, and not the picture itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub page: bool,
}

/// The thing a run left, as much of it as is seen in a list of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Came {
    /// The files that were changed, those that changed most first.
    Files {
        first: Vec<Changed>,
        all: u32,
        added: u32,
        removed: u32,
    },
    /// The upper left of a comparison.
    Table {
        head: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

/// One file by its name, without where it lies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub name: String,
    pub added: u32,
    pub removed: u32,
}

impl Came {
    const FILES: usize = 4;
    const ROWS: usize = 4;
    const COLUMNS: usize = 3;
    const CELL: usize = 48;

    /// Every file once, with all that was changed in it.
    pub fn files(all: impl IntoIterator<Item = Changed>) -> Option<Self> {
        let mut files: Vec<Changed> = Vec::new();
        for file in all {
            match files.iter_mut().find(|old| old.name == file.name) {
                Some(old) => {
                    old.added = old.added.saturating_add(file.added);
                    old.removed = old.removed.saturating_add(file.removed);
                }
                None => files.push(file),
            }
        }
        let sum = |of: fn(&Changed) -> u32| files.iter().map(of).fold(0, u32::saturating_add);
        let (added, removed) = (sum(|f| f.added), sum(|f| f.removed));
        let all = files.len() as u32;
        files.sort_by_key(|f| std::cmp::Reverse(u64::from(f.added) + u64::from(f.removed)));
        files.truncate(Self::FILES);
        (all > 0).then_some(Self::Files {
            first: files,
            all,
            added,
            removed,
        })
    }

    /// None where it compares nothing.
    pub fn table(head: Vec<String>, rows: Vec<Vec<String>>) -> Option<Self> {
        let cut = |row: Vec<String>| -> Vec<String> {
            let cells = row.into_iter().take(Self::COLUMNS);
            let cells = cells.map(|cell| {
                let line = cell.lines().next().unwrap_or_default().trim();
                line.chars().take(Self::CELL).collect()
            });
            cells.collect()
        };
        let rows: Vec<_> = rows.into_iter().take(Self::ROWS).map(cut).collect();
        (head.len() > 1 && rows.len() > 1).then(|| Self::Table {
            head: cut(head),
            rows,
        })
    }

    /// Nothing larger or stranger is kept.
    pub fn valid(&self) -> bool {
        let fits =
            |s: &String, most: usize| s.chars().count() <= most && !s.chars().any(char::is_control);
        match self {
            Self::Files { first, all, .. } => {
                (1..=Self::FILES).contains(&first.len())
                    && first.len() as u64 <= u64::from(*all)
                    && first.iter().all(|f| fits(&f.name, 255))
            }
            Self::Table { head, rows } => {
                rows.len() <= Self::ROWS
                    && std::iter::once(head).chain(rows).all(|row| {
                        row.len() <= Self::COLUMNS && row.iter().all(|c| fits(c, Self::CELL))
                    })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowDetail {
    pub workflow: Workflow,
    pub runs: Vec<ResourceId>,
    pub last_good: Option<ResultBoard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppliesTo {
    Profile,
    Space(SpaceId),
    Workspace(WorkspaceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Knowledge {
    pub id: ResourceId,
    pub text: String,
    pub source: String,
    pub learned_by: Owner,
    pub applies: AppliesTo,
    pub learned_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// A single level of siblings. Omitted bounds continue the group's row.
    Batch(Vec<(Open, Option<Bounds>)>),
    Picture {
        title: String,
        url: String,
        bytes: std::sync::Arc<[u8]>,
    },
    Page {
        url: String,
        title: String,
    },
    /// An extension's own page. Only the extension or the person's Options
    /// leads to one; no address that was typed, dropped or found does.
    Extension {
        url: String,
        title: String,
    },
    Search(String),
    Reference {
        kind: CardKind,
        title: String,
    },
    /// A Markdown file resolved by the profile's note index.
    Note {
        profile: ProfileId,
        id: ResourceId,
        title: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Existing(WorkspaceId),
    New { space: SpaceId, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    SaveSpace(Space),
    RemoveSpace,
    UndoRemoveSpace,
    RemoveWorkspace,
    UndoRemoveWorkspace,
    Today,
    CreateWorkspace(String),
    Enter,
    RenameWorkspace(String),
    Camera(Camera),
    Open {
        content: Open,
        origin: Origin,
    },
    /// Revision returned by the opening operation, scoped to this workspace.
    Place {
        card: CardId,
        bounds: Bounds,
        by: PlacedBy,
    },
    SetOpen(CardId, bool),
    PageChanged {
        card: CardId,
        url: String,
        title: String,
    },
    SearchFinished {
        card: CardId,
        results: String,
    },
    Connect {
        from: CardId,
        to: CardId,
        connected: bool,
    },
    Move {
        cards: Vec<CardId>,
        to: Destination,
    },
    /// What came back on several days becomes a workspace, with everything it
    /// was on those days.
    Gather {
        rows: Vec<(WorkspaceId, GroupId)>,
        name: String,
    },
    RenameGroup(GroupId, String),
    Merge {
        from: GroupId,
        into: GroupId,
    },
    Split {
        cards: Vec<CardId>,
        name: String,
    },
    Remove(CardId),
    UndoRemove(CardId),
    SaveApp(App),
    RemoveApp(ResourceId),
    /// Ingest bytes through the profile media store before referring to the asset.
    ImportMedia {
        name: String,
        bytes: Vec<u8>,
    },
    CreateObject(Box<crate::resources::ResourceDraft>),
    SaveTask(Box<Task>),
    Complete(ResourceId),
    Observe {
        task: ResourceId,
        at: PagePlace,
        value: Observation,
    },
    SaveWorkflow(Workflow),
    StartRun {
        owner: Owner,
        title: String,
        cards: Vec<CardId>,
    },
    /// A question of the chat, answered there. No list of work holds it.
    StartTalk {
        title: String,
        cards: Vec<CardId>,
    },
    /// What was answered in the chat stands on the canvas from now on.
    PlaceTalk(ResourceId),
    SetRun {
        run: ResourceId,
        state: TaskState,
        result: Option<ResultBoard>,
    },
    Reviewed(ResourceId),
    Learn {
        text: String,
        source: String,
        learned_by: Owner,
        applies: AppliesTo,
    },
    Correct(ResourceId, String),
    Forget(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldTarget {
    App(ResourceId),
    Card(SpaceId, WorkspaceId, CardId),
    Workspace(SpaceId, WorkspaceId),
    History,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldEntry {
    pub title: String,
    pub address: String,
    pub target: FieldTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutcome {
    /// What it came to: "Galaxy A16, 599 zł".
    pub line: String,
    pub came: Option<Came>,
    pub picture: Option<ResourceId>,
    /// Where the thing it came to can be seen, where no picture was kept.
    pub shows: Vec<ShownAt>,
    pub finished_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTask {
    pub task: Task,
    pub workspace: Option<(WorkspaceId, String)>,
    pub space: Option<(SpaceId, String)>,
    /// What came of it, and nobody has looked at yet.
    pub outcome: Option<RunOutcome>,
    /// What came of it, and was looked at. Only of the latest.
    pub past: Option<RunOutcome>,
    /// Why a run stopped by itself. One that was paused has none.
    pub failed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    TaskList(TaskList, u32, String),
    SuggestTask(Option<u32>),
    TaskDetail(ResourceId),
    TaskPin(ResourceId),
    Calendar(Date),
    TaskProjects,
    TaskCounts,
    ClosedPages,
    Outline,
    /// The runs of a workspace that are answered in the chat.
    Talks,
    /// The days before today, the newest first.
    Days,
    WindowTasks,
    Visits,
    Snapshot,
    Field,
    FindWorkspaces(String),
    Workspace(WorkspaceId),
    Card(CardId),
    Resource(ResourceId),
    RunResult(ResourceId),
    /// What a run came to, or what it waits to hear.
    RunSays(ResourceId),
    Piece(ResourceId),
    Page(ItemId),
    Search(SearchId),
    Tasks {
        after: Option<ResourceId>,
    },
    Task(ResourceId),
    NeedsMe,
    Workflows,
    Workflow(ResourceId),
    Knowledge,
}

/// A day before today, and what it was about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastDay {
    pub workspace: WorkspaceId,
    pub day: Date,
    /// What took most of it: the workspaces one was in longest, then what
    /// most was opened for.
    pub about: Vec<Took>,
    /// The tasks that got finished.
    pub done: Vec<String>,
}

/// A row on the canvas of a day in which something was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedRow {
    pub workspace: WorkspaceId,
    pub day: Date,
    pub row: GroupId,
    pub name: String,
    pub things: u32,
}

/// Something that took a good part of a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Took {
    pub name: String,
    pub of: TookPlace,
    /// The page of it that was read last, where one was opened.
    pub page: Option<String>,
    /// What came of it last: the answer of a run, or else what that page is
    /// called.
    pub said: Option<String>,
    /// The search or the run it began with.
    pub began: Option<CardId>,
    pub things: u32,
}

/// Where one goes on with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TookPlace {
    Workspace(WorkspaceId),
    /// A row on the canvas of that day.
    Row(GroupId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    TaskList(TaskPage),
    SuggestedTask(Option<TaskSuggestion>),
    TaskPin(Option<TaskPin>),
    Calendar(Agenda),
    TaskProjects(Vec<TaskProject>),
    TaskCounts(TaskCounts),
    ClosedPages(Vec<ClosedPage>),
    Outline(Vec<CardId>),
    Talks(Vec<ResourceId>),
    Days(Vec<PastDay>),
    WindowTasks(Vec<WindowTask>),
    Visits(Vec<(WorkspaceId, i64)>),
    Snapshot(Box<Snapshot>),
    Field(Vec<FieldEntry>),
    Workspaces(Vec<Workspace>),
    Workspace(Workspace),
    Card(Option<Card>),
    Resource(Box<crate::resources::ResourceRecord>),
    RunResult(ResultBoard),
    RunSays(RunSays),
    Piece(Piece),
    Page {
        url: String,
        title: String,
        zoom: f64,
        document: Option<LocalPdf>,
        scroll: i64,
    },
    Search {
        query: String,
        results: Option<String>,
    },
    Tasks(Vec<Task>),
    Task(Box<Task>),
    NeedsMe(Vec<Attention>),
    Workflows(Vec<Workflow>),
    Workflow(WorkflowDetail),
    Knowledge(Vec<Knowledge>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The pages closed lately, in any workspace.
    Closed,
    Visit(WorkspaceId, i64),
    Space(SpaceId),
    Workspace(WorkspaceId),
    Card(WorkspaceId, CardId),
    Groups(WorkspaceId),
    Resource(ResourceId),
    App(ResourceId),
    Task(ResourceId),
    Workflow(ResourceId),
    Learned(ResourceId),
    Knowledge(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub profile: ProfileId,
    pub revision: Revision,
    /// The resolved Today, created workspace or move destination.
    pub workspace: Option<WorkspaceId>,
    pub changes: Vec<Change>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Conflict,
    Capacity,
    Unavailable,
}

pub fn bounded(s: &str, max: usize) -> bool {
    text(s, max) && !s.trim().is_empty()
}
pub fn text(s: &str, max: usize) -> bool {
    s.len() <= max && !s.contains('\0')
}
pub fn valid_url(s: &str) -> bool {
    bounded(s, 8192) && navigation::is_allowed_str(s)
}
/// What a page that is already here may show: a site, or an extension's own.
pub fn valid_page(s: &str) -> bool {
    bounded(s, 8192) && navigation::is_browser_target_str(s)
}

impl Workflow {
    pub fn valid(&self) -> bool {
        bounded(&self.name, 1024)
            && self.command.starts_with('/')
            && (2..=64).contains(&self.command.len())
            && self.command[1..]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            && (1..=128).contains(&self.steps.len())
            && self.steps.iter().all(|s| match s {
                Step::Visit(url) => valid_url(url),
                Step::Open { url, name } | Step::Ask { url, name } => {
                    valid_url(url) && bounded(name, 256)
                }
                Step::Read(at) => at.valid(),
                Step::Action { at, description } => at.valid() && bounded(description, 2048),
                Step::Instruction(s) => bounded(s, 8192),
            })
            && self.collects.len() <= 64
            && self
                .collects
                .iter()
                .all(|p| bounded(&p.name, 256) && p.at.valid())
            && self.schedule.as_ref().is_none_or(|s| {
                s.hour < 24
                    && s.minute < 60
                    && s.weekdays.len() <= 7
                    && s.weekdays
                        .iter()
                        .enumerate()
                        .all(|(i, d)| (1..=7).contains(d) && !s.weekdays[..i].contains(d))
            })
    }
}

#[cfg(test)]
mod came {
    use super::*;

    #[test]
    fn only_the_upper_left_of_a_comparison_is_kept_and_nothing_larger_is_taken() {
        let row = |n: usize| (0..9).map(|c| format!("{n}.{c}\nmore")).collect::<Vec<_>>();
        let came = Came::table(row(0), (1..9).map(row).collect()).unwrap();
        assert!(came.valid());
        let Came::Table { head, rows } = &came else {
            panic!()
        };
        assert_eq!(head, &["0.0", "0.1", "0.2"]);
        assert_eq!((rows.len(), rows[3][2].as_str()), (4, "4.2"));
        // One thing, or one column, compares nothing.
        assert_eq!(Came::table(row(0), vec![row(1)]), None);
        assert_eq!(Came::table(vec!["a".into()], vec![row(1), row(2)]), None);

        assert_eq!(Came::files([]), None);
        let table = |cell: &str| Came::Table {
            head: vec![cell.into()],
            rows: vec![],
        };
        assert!(!table(&"x".repeat(49)).valid() && !table("a\u{7}").valid());
        let files = |n| Came::Files {
            first: vec![
                Changed {
                    name: "a".into(),
                    added: 1,
                    removed: 0
                };
                n
            ],
            all: 9,
            added: 1,
            removed: 0,
        };
        assert!(files(4).valid() && !files(5).valid() && !files(0).valid());
    }
}
