//! What stands in a row of the canvas and draws itself: something a search
//! found, a block an agent put up, a coding agent at work.
//!
//! The seam is narrow on purpose. A thing says how large it wants to be and
//! draws itself in the room it was given. It never learns where that is, and
//! never sets a place for itself or for anything else. The row knows where it
//! stands and never what is in it.

use super::{Canvas, Id};
use gpui::{
    AnyView, App, Context, Entity, EventEmitter, Render, RenderImage, SharedString, Subscription,
};
use std::{cell::Cell, rc::Rc, sync::Arc};
use zephium_canvas_model::rows::{Distance, Wants};

/// Something that stands in a row. Implement it for a view of its own.
pub trait Stands: Render {
    /// How large it wants to be at its natural size. It is asked again
    /// whenever it notifies. It gets just this room, and what is higher than
    /// its row makes the row higher, so more is only asked for when there is
    /// more to show. While something is still on its way, it asks for the
    /// room it will need.
    fn wants(&self, cx: &App) -> Wants;

    /// What it would put on the cover of its subject.
    fn front(&self, _cx: &App) -> Front {
        Front::default()
    }

    /// It is looked at from here now. It draws itself at this zoom, filling
    /// its element: `Whole` with all it says, `Smaller` with what is known
    /// again from afar, in the same room. For `Cover` it is not drawn; the
    /// cover of its subject is.
    ///
    /// It is told only when something changed, before it is drawn. One that is
    /// not near lets go of its pictures and of everything that moves.
    fn seen(&mut self, _seen: Seen, _cx: &mut Context<Self>) {}
}

/// How a thing is looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub from: Distance,
    /// The size it is drawn at: 1 is its natural size.
    pub zoom: f32,
    /// In the view, or right beside it.
    pub near: bool,
    /// Chosen by the person.
    pub chosen: bool,
}

/// How much something says about what became of a subject. The cover takes
/// its picture and its line from the strongest that has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weight {
    /// It was looked for.
    #[default]
    Found,
    /// It was opened and read.
    Read,
    /// It was made, by the person or for them.
    Made,
    /// It is what they decided.
    Settled,
}

/// What a thing gives to the cover of its subject. All of it is optional: a
/// cover is made of what all the things of a row give.
#[derive(Clone, Default)]
pub struct Front {
    pub weight: Weight,
    pub picture: Option<Arc<RenderImage>>,
    /// What the subject is called, where this knows it.
    pub name: Option<SharedString>,
    /// What came of it, in one short line: a price, a place, a number of
    /// pages. Never what it is doing.
    pub came: Option<SharedString>,
}

trait Door {
    fn wants(&self, cx: &App) -> Wants;
    fn front(&self, cx: &App) -> Front;
    fn seen(&self, seen: Seen, cx: &mut App);
    fn view(&self) -> AnyView;
    fn listen(&self, id: Id, cx: &mut Context<Canvas>) -> Subscription;
}

impl<T: Stands> Door for Entity<T> {
    fn wants(&self, cx: &App) -> Wants {
        self.read(cx).wants(cx)
    }
    fn front(&self, cx: &App) -> Front {
        self.read(cx).front(cx)
    }
    fn seen(&self, seen: Seen, cx: &mut App) {
        self.update(cx, |thing, cx| {
            thing.seen(seen, cx);
            cx.notify();
        });
    }
    fn view(&self) -> AnyView {
        self.clone().into()
    }
    fn listen(&self, id: Id, cx: &mut Context<Canvas>) -> Subscription {
        let last = Cell::new(self.read(cx).wants(cx));
        cx.observe(self, move |_, thing, cx| {
            let wants = thing.read(cx).wants(cx);
            if last.replace(wants) != wants {
                cx.emit(Wished(id));
            }
        })
    }
}

/// Any thing, as the row holds it.
#[derive(Clone)]
pub struct Standing(Rc<dyn Door>);

impl<T: Stands> From<Entity<T>> for Standing {
    fn from(thing: Entity<T>) -> Self {
        Self(Rc::new(thing))
    }
}

impl Standing {
    pub fn wants(&self, cx: &App) -> Wants {
        self.0.wants(cx)
    }
    pub fn front(&self, cx: &App) -> Front {
        self.0.front(cx)
    }
}

/// A thing wants another size than before.
pub struct Wished(pub Id);
impl EventEmitter<Wished> for Canvas {}

pub(super) struct Held {
    thing: Standing,
    seen: Option<Seen>,
    _listens: Subscription,
}

impl Held {
    /// The view to draw, told how it is looked at now.
    pub fn view(&mut self, seen: Seen, cx: &mut App) -> AnyView {
        self.tell(seen, cx);
        self.thing.0.view()
    }

    pub fn tell(&mut self, seen: Seen, cx: &mut App) {
        if self.seen.replace(seen) != Some(seen) {
            self.thing.0.seen(seen, cx);
        }
    }

    /// It has gone out of sight.
    pub fn away(&mut self, cx: &mut App) {
        if let Some(seen) = self.seen.filter(|seen| seen.near) {
            self.tell(
                Seen {
                    near: false,
                    ..seen
                },
                cx,
            );
        }
    }
}

impl Canvas {
    /// This stands here from now on, as `id`. The scene says where.
    pub fn stand(&mut self, id: Id, thing: impl Into<Standing>, cx: &mut Context<Self>) {
        let thing = thing.into();
        let listens = thing.0.listen(id, cx);
        self.things.insert(
            id,
            Held {
                thing,
                seen: None,
                _listens: listens,
            },
        );
        cx.notify();
    }

    /// It stands here no longer.
    pub fn take_down(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.things.remove(&id).is_some() {
            cx.notify();
        }
    }

    pub fn standing(&self, id: Id) -> Option<&Standing> {
        self.things.get(&id).map(|held| &held.thing)
    }
}
