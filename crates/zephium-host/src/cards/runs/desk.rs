//! Where an agent asks a window of theirs for what only a window can do. The
//! window does it as if they had, and says what came of it.

use super::*;
use w::hands::Thing;
use zephium_core::ids::WindowId;
use zephium_core::product::{Bounds, WorkspaceId};

/// Why a window did not, in words they may read.
pub type Said<T> = std::result::Result<T, String>;
/// A page in front, by its card, with its address and title.
pub type Front = Option<(CardId, WorkspaceId, String, String)>;

/// What only a window knows, shows or can let go of.
pub enum Order {
    Front(oneshot::Sender<Front>),
    /// The last one on top. It answers with the cards it had to open.
    Show(
        Vec<Thing>,
        oneshot::Sender<Said<Vec<(WorkspaceId, CardId)>>>,
    ),
    /// Where a card so large has room beside this one, or where they are.
    Room {
        size: (u16, u16),
        by: Option<CardId>,
        reply: oneshot::Sender<Bounds>,
    },
    /// A card that came to stand there. It is seen where they are at the
    /// canvas, and takes nothing from the page that is open.
    Stands(WorkspaceId, CardId),
    /// Cards of the workspace it shows.
    Close(Vec<CardId>, oneshot::Sender<Said<()>>),
    /// Every setting with how it stands and what it can be.
    Settings(oneshot::Sender<Vec<Thing>>),
    /// One of them to this value. It answers with how it stands, and stood.
    Set(
        String,
        String,
        oneshot::Sender<Said<(Thing, Option<String>)>>,
    ),
    /// A round of so many minutes, or what to do with the one that runs.
    Focus(Option<u32>, String, oneshot::Sender<Said<String>>),
}

struct At {
    window: WindowId,
    scope: Scope,
    hears: mpsc::UnboundedSender<Order>,
}

/// The windows that take orders, the one they were in last at the end.
#[derive(Clone, Default)]
pub(crate) struct Desk(Arc<Mutex<Vec<At>>>);

impl Desk {
    pub fn sits(&self, window: WindowId, scope: Scope) -> mpsc::UnboundedReceiver<Order> {
        let (hears, orders) = mpsc::unbounded_channel();
        if let Ok(mut all) = self.0.lock() {
            all.retain(|at| at.window != window && !at.hears.is_closed());
            all.push(At {
                window,
                scope,
                hears,
            });
        }
        orders
    }

    /// Where this window is now, and whether they are in it.
    pub fn at(&self, window: WindowId, scope: Scope, front: bool) {
        let Ok(mut all) = self.0.lock() else { return };
        let Some(i) = all.iter().position(|at| at.window == window) else {
            return;
        };
        all[i].scope = scope;
        if front && i + 1 < all.len() {
            let at = all.remove(i);
            all.push(at);
        }
    }

    /// To the window that shows this workspace, else to the one they were in.
    pub fn give(&self, key: Key, order: Order) -> Result<()> {
        let all = self.0.lock().map_err(|_| Error::Unavailable)?;
        let mine = |at: &&At| at.scope.profile == key.profile && !at.hears.is_closed();
        let all = || all.iter().rev().filter(mine);
        let at = all()
            .find(|at| at.scope.workspace == Some(key.workspace))
            .or_else(|| all().next())
            .ok_or(Error::Unavailable)?;
        at.hears.send(order).map_err(|_| Error::Unavailable)
    }

    /// To a window that shows this very workspace. False without one.
    pub fn in_room(&self, there: Scope, order: Order) -> bool {
        let Ok(all) = self.0.lock() else { return false };
        let at = (all.iter().rev()).find(|at| at.scope == there && !at.hears.is_closed());
        at.is_some_and(|at| at.hears.send(order).is_ok())
    }
}
