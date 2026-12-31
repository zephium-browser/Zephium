//! What is done, one thing after the other. Each says what came of it, and
//! leaves behind what takes it back.

use super::*;
use std::pin::Pin;

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
use crate::looks::LookAsk;
use w::hands::{Do, Every, Receipt, Step};
use zephium_core::product::{CardKind, Destination, Intent, Open, Origin, PlannerEdit, TaskChange};
use zephium_core::tasks::{Repeat, RepeatFrom, RepeatUnit};
use zephium_product::CanvasEdit;

/// So much of it can be taken back at once.
const KEPT: usize = 24;

/// Takes one change back.
pub(super) enum Back {
    Edit(Scope, CanvasEdit),
    Tasks(Scope, PlannerEdit),
    Note(NoteCall),
    /// What a note said before, for as long as nobody wrote in it since.
    Text(ResourceId, String, String),
    Bookmark(BookmarkAsk),
    History,
    Set(String, String),
    Stop(Key),
    /// A look put on a site.
    Look(String, String),
}

impl Back {
    /// What brings only this back, taken out of what brings back all of it.
    fn part(&mut self, one: &Is) -> Option<Self> {
        fn took<T: PartialEq + Copy>(all: &mut Vec<T>, one: &T) -> Option<Vec<T>> {
            let at = all.iter().position(|is| is == one)?;
            Some(vec![all.remove(at)])
        }
        match (self, one) {
            (Self::Edit(there, CanvasEdit::BringBack(cards)), Is::Card(room, card))
                if there.workspace == Some(*room) =>
            {
                let cards = took(cards, card)?;
                Some(Self::Edit(*there, CanvasEdit::BringBack(cards)))
            }
            (Self::Tasks(there, PlannerEdit::Change(ids, TaskChange::Restore)), Is::Task(id)) => {
                let change = PlannerEdit::Change(took(ids, id)?, TaskChange::Restore);
                Some(Self::Tasks(*there, change))
            }
            (Self::Note(call), Is::Note(note)) => match call {
                NoteCall::Restore { id } if *id == note.to_string() => {
                    let id = std::mem::take(id);
                    Some(Self::Note(NoteCall::Restore { id }))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// All of it came back by itself.
    fn is_empty(&self) -> bool {
        match self {
            Self::Edit(_, CanvasEdit::BringBack(cards)) => cards.is_empty(),
            Self::Tasks(_, PlannerEdit::Change(ids, _)) => ids.is_empty(),
            Self::Note(NoteCall::Restore { id }) => id.is_empty(),
            _ => false,
        }
    }
}

/// Why it was not done, in words they may read.
type Said<T> = std::result::Result<T, String>;

fn sorry(error: Error) -> String {
    match error {
        Error::Missing => "It is not there any more".into(),
        Error::Capacity => "There is no room for more".into(),
        Error::Stale => "It changed meanwhile".into(),
        Error::Invalid => "That can’t be done with it".into(),
        _ => "It didn’t work just now".into(),
    }
}

fn refused(error: p::Error) -> String {
    match error {
        p::Error::Missing => "It is not there any more".into(),
        p::Error::Capacity => "There is no room for more".into(),
        p::Error::Conflict => "It changed meanwhile".into(),
        p::Error::Invalid => "That can’t be done with it".into(),
        _ => "It didn’t work just now".into(),
    }
}

fn many(n: usize, one: &str, more: &str) -> String {
    match n {
        1 => one.to_owned(),
        n => format!("{n} {more}"),
    }
}

/// The things of a step with what they are called.
fn things(step: &Step) -> Vec<Thing> {
    let names = step
        .names
        .iter()
        .map(String::as_str)
        .chain(std::iter::repeat(""));
    let row = |(is, name): (&Is, &str)| {
        let url = match is {
            Is::Page(url) | Is::Bookmark(_, url) => Some(url.clone()),
            _ => None,
        };
        let site = || url.as_deref().and_then(site).unwrap_or_default();
        let title = if name.is_empty() {
            site()
        } else {
            name.to_owned()
        };
        Thing {
            url,
            ..thing(is.clone(), title, String::new())
        }
    };
    step.with.iter().zip(names).map(row).collect()
}

fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

impl Hands {
    /// Boxed: one of the things it can do is to begin a run, which can do
    /// all of this itself.
    pub fn act(
        self: Arc<Self>,
        key: Key,
        steps: Vec<Step>,
    ) -> Boxed<'static, Result<Vec<Receipt>>> {
        Box::pin(async move { self.all(key, steps).await })
    }

    async fn all(&self, key: Key, steps: Vec<Step>) -> Result<Vec<Receipt>> {
        let front = match steps.iter().any(|s| s.with.contains(&Is::Front)) {
            true => self.front(key).await,
            false => None,
        };
        let mut back = vec![];
        let mut receipts = vec![];
        for mut step in steps {
            let does = step.does;
            for (i, is) in step.with.iter_mut().enumerate() {
                if *is == Is::Front
                    && let Some((card, room, _, title)) = &front
                {
                    *is = Is::Card(*room, *card);
                    step.names[i].clone_from(title);
                }
            }
            let before = back.len();
            // As the step before left it.
            let field = self.field(key).await?;
            // What stands in front now may have been opened just before.
            if step.stands && step.to == Some(Is::Front) {
                let front = self.front(key).await;
                step.to = front.map(|(card, room, ..)| Is::Card(room, card));
            }
            let done = if step.with.contains(&Is::Front) {
                Err("No page is open in front of them".into())
            } else {
                self.one(key, &field, step, &mut back).await
            };
            let mut receipt = done.unwrap_or_else(Receipt::not);
            receipt.does = Some(does);
            receipt.back = receipt.done && back.len() > before;
            receipts.push(receipt);
        }
        if !back.is_empty()
            && let Ok(mut done) = self.done.lock()
        {
            let many = receipts.iter().filter(|r| r.back).count();
            done.push((key, back, many));
            let over = done.len().saturating_sub(KEPT);
            done.drain(..over);
        }
        Ok(receipts)
    }

    /// Puts a written look on the site of `url`, to be tried. Its receipt
    /// takes it back with the rest.
    pub async fn wear(&self, key: Key, url: String, name: String, css: String) -> Receipt {
        let id = ResourceId::generate().to_string();
        let put = LookAsk::Put {
            url: url.clone(),
            id: id.clone(),
            name: name.clone(),
            css,
        };
        let done = match self.looks.ask(put) {
            Ok(done) => done.await.unwrap_or(Err("The app is closing")),
            Err(why) => Err(why),
        };
        let Some(site) = crate::looks::site(&url).filter(|_| done.is_ok()) else {
            return Receipt::not(done.err().unwrap_or("Looks can be changed on web pages."));
        };
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut receipt = Receipt::done(format!("{name}, on {site}"), vec![]);
        (receipt.does, receipt.back) = (Some(Do::Set), true);
        if let Ok(mut all) = self.done.lock() {
            all.push((key, vec![Back::Look(site, id)], 1));
            let over = all.len().saturating_sub(KEPT);
            all.drain(..over);
        }
        receipt
    }

    /// Whether something it did can still be taken back.
    pub fn holds(&self, run: ResourceId) -> bool {
        let done = self.done.lock();
        done.is_ok_and(|done| done.iter().any(|(of, ..)| of.run == run))
    }

    /// Takes back what was done last in this workspace, or all one run did.
    pub fn take_back(
        &self,
        key: Key,
        run: Option<ResourceId>,
    ) -> Boxed<'_, std::result::Result<(), &'static str>> {
        Box::pin(self.back(key, run))
    }

    async fn back(
        &self,
        key: Key,
        run: Option<ResourceId>,
    ) -> std::result::Result<(), &'static str> {
        let mut all = vec![];
        if let Ok(mut done) = self.done.lock() {
            match run {
                Some(run) => all.extend(done.extract_if(.., |(of, ..)| of.run == run)),
                None => {
                    let last = done.iter().rposition(|(of, ..)| of.scope() == key.scope());
                    all.extend(last.map(|at| done.remove(at)));
                }
            }
        }
        if all.is_empty() {
            return Err("There is nothing left to take back");
        }
        let mut failed = 0;
        for (of, back, many) in all.into_iter().rev() {
            // The last thing first: what was made for another goes before it.
            for back in back.into_iter().rev() {
                failed += usize::from(self.undo(of, back).await.is_err());
            }
            if let Some(book) = self.runs.upgrade() {
                book.undone(of, many).await;
            }
        }
        match failed {
            0 => Ok(()),
            _ => Err("Part of it couldn’t be taken back"),
        }
    }

    /// One thing of many that went comes back. The others stay gone.
    async fn back_again(&self, key: Key, is: &Is) -> Said<()> {
        let took = {
            let mut done = self.done.lock().map_err(|_| sorry(Error::Unavailable))?;
            let here = done.iter_mut().rev();
            let mut here = here.filter(|(of, ..)| of.scope() == key.scope());
            here.find_map(|(of, backs, _)| {
                let took = backs.iter_mut().rev().find_map(|back| back.part(is))?;
                backs.retain(|back| !back.is_empty());
                Some((*of, took))
            })
        };
        let (of, back) = took.ok_or("Only what was closed or deleted comes back by itself")?;
        self.undo(of, back).await
    }

    async fn undo(&self, key: Key, back: Back) -> Said<()> {
        match back {
            Back::Edit(scope, edit) => drop(self.edit(scope, edit).await?),
            Back::Tasks(scope, edit) => drop(self.edit(scope, CanvasEdit::Planner(edit)).await?),
            Back::Note(call) => {
                let book = self.product.book(key.scope(), Notes::Call(call)).await;
                drop(book.map_err(refused)?);
            }
            Back::Text(id, text, revision) => {
                let write = NoteCall::Write {
                    request_id: ResourceId::generate().to_string(),
                    id: id.to_string(),
                    base_revision: revision,
                    markdown: text,
                    settle: false,
                };
                let book = self.product.book(key.scope(), Notes::Call(write)).await;
                let NoteResponse::Applied { .. } = book.map_err(refused)? else {
                    return Err("It was written in since".into());
                };
            }
            Back::Bookmark(ask) => self.bookmark(ask).await?,
            Back::History => self.past(crate::history::HistoryAsk::Restore).await?,
            Back::Look(site, id) => {
                let remove = LookAsk::Remove { site, id };
                let done = self.looks.ask(remove)?.await;
                // Gone already, with the page's site, is as good.
                match done.map_err(|_| sorry(Error::Unavailable))? {
                    Err(why) if why != crate::looks::GONE => return Err(why.into()),
                    _ => {}
                }
            }
            Back::Set(id, value) => {
                let (reply, set) = oneshot::channel();
                let order = Order::Set(id, value, reply);
                self.desk.give(key, order).map_err(sorry)?;
                set.await.map_err(|_| sorry(Error::Unavailable))??;
            }
            Back::Stop(run) => {
                let book = self.runs.upgrade().ok_or("The app is closing")?;
                let stop = book.apply(run.scope(), None, RunAsk::Stop(run)).await;
                stop.map_err(|_| "It is done already")?;
            }
        }
        Ok(())
    }

    /// On top of whatever stands there now.
    async fn edit(&self, scope: Scope, edit: CanvasEdit) -> Said<p::Operation> {
        let now = self.product.snapshot(scope).await.map_err(refused)?;
        let edit = self.product.edit(scope, now.revision, edit).await;
        edit.map_err(refused)
    }

    async fn bookmark(&self, ask: BookmarkAsk) -> Said<()> {
        let done = self.bookmarks.0.ask(ask)?;
        done.await.map_err(|_| sorry(Error::Unavailable))??;
        Ok(())
    }

    async fn past(&self, ask: crate::history::HistoryAsk) -> Said<()> {
        let done = self.history.ask(ask)?;
        done.await.map_err(|_| sorry(Error::Unavailable))??;
        Ok(())
    }

    /// Where a card is, by its workspace.
    fn there(&self, key: Key, field: &[FieldEntry], room: WorkspaceId) -> Said<Scope> {
        let space = field.iter().find_map(|row| match row.target {
            FieldTarget::Workspace(space, id) if id == room => Some(space),
            _ => None,
        });
        Ok(Scope {
            space: space.ok_or_else(|| sorry(Error::Missing))?,
            workspace: Some(room),
            ..key.scope()
        })
    }

    async fn one(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        match step.does {
            Do::Open => self.open(key, field, &step, back).await,
            Do::Close => self.close(key, field, &step, back).await,
            Do::Move => self.shift(key, field, &step, back).await,
            Do::Order => self.order(key, field, &step, back).await,
            Do::Workspace => {
                let name = step.text.trim().to_owned();
                let scope = Scope {
                    workspace: None,
                    ..key.scope()
                };
                let made = CanvasEdit::Intent(Intent::CreateWorkspace(name.clone()));
                let made = self.edit(scope, made).await?.workspace;
                let made = made.ok_or_else(|| sorry(Error::Unavailable))?;
                let there = Scope {
                    workspace: Some(made),
                    ..scope
                };
                back.push(Back::Edit(there, Intent::RemoveWorkspace.into_edit()));
                let made = thing(Is::Workspace(made), name, String::new());
                Ok(Receipt::done("New workspace", vec![made]))
            }
            Do::Rename => self.rename(key, field, &step, back).await,
            Do::Task => self.plan(key, &step, back).await,
            Do::Note => self.write(key, field, &step, back).await,
            Do::Bookmark => self.keep(key, field, &step, back).await,
            Do::Finish | Do::Reopen => {
                let ids = tasks(&step)?;
                let (now, then, says) = match step.does {
                    Do::Finish => (TaskChange::Complete, TaskChange::Reopen, "Done"),
                    _ => (TaskChange::Reopen, TaskChange::Complete, "Open again"),
                };
                let edit = PlannerEdit::Change(ids.clone(), now);
                self.edit(key.scope(), CanvasEdit::Planner(edit)).await?;
                back.push(Back::Tasks(key.scope(), PlannerEdit::Change(ids, then)));
                Ok(Receipt::done(says, things(&step)))
            }
            Do::Delete => self.delete(key, field, &step, back).await,
            Do::Set => {
                let [Is::Setting(id)] = step.with.as_slice() else {
                    return Err("That is not a setting".into());
                };
                let look = Look::default();
                let (rows, _) = self
                    .shelf(key, Shelf::Settings, &look)
                    .await
                    .map_err(sorry)?;
                let is = |row: &&Thing| matches!(&row.is, Some(Is::Setting(of)) if of == id);
                // One that isn't listed is refused where it would be set.
                let text = match rows.iter().find(is) {
                    Some(row) => row.turned(&step.text)?,
                    None => step.text.clone(),
                };
                let (reply, set) = oneshot::channel();
                let order = Order::Set(id.clone(), text, reply);
                self.desk.give(key, order).map_err(sorry)?;
                let (set, was) = set.await.map_err(|_| sorry(Error::Unavailable))??;
                back.extend(was.map(|was| Back::Set(id.clone(), was)));
                Ok(Receipt::done("Changed", vec![set]))
            }
            Do::Focus => {
                let (reply, done) = oneshot::channel();
                let order = Order::Focus(step.minutes, step.text.clone(), reply);
                self.desk.give(key, order).map_err(sorry)?;
                let says = done.await.map_err(|_| sorry(Error::Unavailable))??;
                Ok(Receipt::done(says, vec![]))
            }
            Do::Ask => {
                let book = self.runs.upgrade().ok_or("The app is closing")?;
                let base = self.product.snapshot(key.scope()).await.map_err(refused)?;
                let start = RunAsk::Start(Request {
                    spoken: false,
                    does: false,
                    picked: None,
                    words: step.text.clone(),
                    typed: true,
                    selected: vec![],
                    beside: false,
                    workspace: false,
                    workflows: vec![],
                    before: vec![],
                    aside: false,
                    after: None,
                });
                let begun = book.apply(key.scope(), Some(base.revision), start).await;
                let run = begun.ok().flatten().ok_or("It couldn’t begin just now")?;
                back.push(Back::Stop(run));
                let run = thing(Is::Agent(run.run), step.text.clone(), String::new());
                Ok(Receipt::done("On it, on the canvas", vec![run]))
            }
            Do::Tell | Do::Stop => self.steer(key, &step).await,
            Do::ForgetHistory => self.forget(&step, back).await,
            Do::Undo if !step.with.is_empty() => {
                for is in &step.with {
                    self.back_again(key, is).await?;
                }
                Ok(Receipt::done("Back again", things(&step)))
            }
            Do::Undo => {
                self.take_back(key, None).await?;
                Ok(Receipt::done("Taken back", vec![]))
            }
        }
    }

    async fn open(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        if let (true, Some(name)) = (step.with.is_empty(), &step.named) {
            let rooms = rooms(field);
            let room = rooms
                .iter()
                .find(|(_, known)| known.eq_ignore_ascii_case(name));
            let (room, name) = room.ok_or("There is no workspace of that name")?;
            let step = Step {
                with: vec![Is::Workspace(*room)],
                names: vec![name.clone()],
                ..Step::new(Do::Open)
            };
            return Box::pin(self.open(key, field, &step, back)).await;
        }
        if step.to.is_some() || step.named.is_some() {
            let done = self.shift(key, field, step, back).await?;
            let (reply, shown) = oneshot::channel();
            // It is there all the same where no window shows it.
            let show = Order::Show(done.things[..1].to_vec(), reply);
            if self.desk.give(key, show).is_ok() {
                let _ = shown.await;
            }
            let says = match done.says.as_str() {
                "Moved" => "Opened there".into(),
                _ => done.says,
            };
            return Ok(Receipt { says, ..done });
        }
        let (reply, opened) = oneshot::channel();
        let mut rows = things(step);
        // One that is open already is only brought to the front.
        for row in &mut rows {
            if let Some(Is::Page(url) | Is::Bookmark(_, url)) = &row.is {
                let there = field.iter().filter(|r| same(&r.address, url));
                let mut there = there.filter_map(|row| match row.target {
                    FieldTarget::Card(_, room, card) => Some((room, card)),
                    _ => None,
                });
                let here = there.clone().find(|(room, _)| *room == key.workspace);
                if let Some((room, card)) = here.or_else(|| there.next()) {
                    row.is = Some(Is::Card(room, card));
                }
            }
        }
        let order = Order::Show(rows.clone(), reply);
        self.desk
            .give(key, order)
            .map_err(|_| "No window is open to show it in")?;
        let opened = opened.await.map_err(|_| sorry(Error::Unavailable))??;
        for (room, card) in opened {
            let there = self.there(key, field, room).unwrap_or(key.scope());
            back.push(Back::Edit(there, CanvasEdit::Remove(vec![card])));
        }
        let says = many(rows.len(), "Opened", "pages opened");
        Ok(Receipt::done(says, rows))
    }

    async fn close(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let mut closed = vec![];
        let mut failed = None;
        for (room, cards) in by_room(&step.with) {
            match self.take_away(key, field, room, cards, back).await {
                Ok(()) => closed.push(room),
                Err(why) => failed = Some(why),
            }
        }
        let mut rows = things(step);
        let mut rooms = 0;
        for (is, row) in step.with.iter().zip(&rows) {
            if let Is::Workspace(room) = is {
                match self.close_room(key, field, *room, back).await {
                    Ok(()) => rooms += 1,
                    Err(why) => failed = Some(format!("{}: {why}", row.title)),
                }
            }
        }
        rows.retain(|row| match row.is {
            Some(Is::Card(room, _)) => closed.contains(&room),
            Some(Is::Workspace(_)) => rooms > 0,
            _ => false,
        });
        if rows.is_empty() {
            return Err(failed.unwrap_or_else(|| "That is not open".into()));
        }
        let mut says = match rooms {
            0 => many(rows.len(), "Closed", "pages closed"),
            _ => "Closed".into(),
        };
        if let Some(why) = failed {
            says = format!("{says}, not all: {why}");
        }
        Ok(Receipt {
            gone: true,
            ..Receipt::done(says, rows)
        })
    }

    async fn close_room(
        &self,
        key: Key,
        field: &[FieldEntry],
        room: WorkspaceId,
        back: &mut Vec<Back>,
    ) -> Said<()> {
        let there = self.there(key, field, room)?;
        let edit = Intent::RemoveWorkspace.into_edit();
        self.edit(there, edit).await?;
        back.push(Back::Edit(there, Intent::UndoRemoveWorkspace.into_edit()));
        Ok(())
    }

    /// A window that shows them lets them go itself: it may have to ask, and
    /// it knows what comes to the front then.
    async fn take_away(
        &self,
        key: Key,
        field: &[FieldEntry],
        room: WorkspaceId,
        cards: Vec<CardId>,
        back: &mut Vec<Back>,
    ) -> Said<()> {
        let there = self.there(key, field, room)?;
        let (reply, done) = oneshot::channel();
        if self.desk.in_room(there, Order::Close(cards.clone(), reply)) {
            done.await.map_err(|_| sorry(Error::Unavailable))??;
        } else {
            self.edit(there, CanvasEdit::Remove(cards.clone())).await?;
        }
        back.push(Back::Edit(there, CanvasEdit::BringBack(cards)));
        Ok(())
    }

    async fn shift(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let rows = things(step);
        if step.with.iter().all(|is| matches!(is, Is::Task(_))) {
            return self.sort_tasks(key, step, back).await;
        }
        if step
            .with
            .iter()
            .all(|is| matches!(is, Is::Bookmark(..) | Is::Folder(_)))
        {
            let folder = self.folder(step, back).await?;
            for is in &step.with {
                let (Is::Bookmark(id, _) | Is::Folder(id)) = is else {
                    continue;
                };
                let was = self.nodes(BookmarkRequest::Path { id: *id });
                let parent = was.last().and_then(|node| node.parent);
                let index = u32::MAX;
                let to = |parent| BookmarkAsk::Move {
                    id: *id,
                    parent,
                    index,
                };
                self.bookmark(to(folder)).await?;
                back.push(Back::Bookmark(to(parent)));
            }
            return Ok(Receipt::done("Moved", rows));
        }
        let rooms = rooms(field);
        let mut target = match (&step.to, &step.named) {
            (Some(Is::Workspace(room)), _) => Some(*room),
            (Some(_), _) => return Err("Pages move into workspaces".into()),
            (None, Some(name)) => (rooms.iter())
                .find(|(_, known)| known.to_lowercase() == name.to_lowercase())
                .map(|(room, _)| *room),
            (None, None) => None,
        };
        let name = match (target, &step.named) {
            (Some(room), _) => called(&rooms, room).to_owned(),
            (None, Some(name)) => name.clone(),
            (None, None) => return Err("Say where it should go".into()),
        };
        let mut made = None;
        for (room, cards) in by_room(&step.with) {
            if Some(room) == target {
                continue;
            }
            let from = self.there(key, field, room)?;
            let to = match target {
                Some(room) => Destination::Existing(room),
                None => Destination::New {
                    space: from.space,
                    name: name.clone(),
                },
            };
            let edit = Intent::Move {
                cards: cards.clone(),
                to,
            };
            let done = self.edit(from, edit.into_edit()).await?;
            let there = done.workspace.ok_or_else(|| sorry(Error::Unavailable))?;
            let there = Scope {
                workspace: Some(there),
                ..from
            };
            if target.is_none() {
                made = Some(there);
                // It goes last: what is in it goes back before.
                back.push(Back::Edit(there, Intent::RemoveWorkspace.into_edit()));
            }
            target = there.workspace;
            let home = Intent::Move {
                cards,
                to: Destination::Existing(room),
            };
            back.push(Back::Edit(there, home.into_edit()));
        }
        // What is not open yet is opened there.
        for row in &rows {
            let open = match &row.is {
                Some(Is::Page(url) | Is::Bookmark(_, url)) => Open::Page {
                    url: url.clone(),
                    title: row.title.clone(),
                },
                Some(Is::Note(id)) => Open::Note {
                    profile: key.profile,
                    id: *id,
                    title: row.title.clone(),
                },
                _ => continue,
            };
            let there = match target {
                Some(room) if made.is_none() => self.there(key, field, room)?,
                Some(room) => Scope {
                    workspace: Some(room),
                    ..key.scope()
                },
                None => {
                    let scope = Scope {
                        workspace: None,
                        ..key.scope()
                    };
                    let create = Intent::CreateWorkspace(name.clone()).into_edit();
                    let room = self.edit(scope, create).await?.workspace;
                    let there = Scope {
                        workspace: room,
                        ..scope
                    };
                    made = Some(there);
                    target = room;
                    back.push(Back::Edit(there, Intent::RemoveWorkspace.into_edit()));
                    there
                }
            };
            let open = Intent::Open {
                content: open,
                origin: Origin::Field,
            };
            let before = self.cards(there).await;
            self.edit(there, open.into_edit()).await?;
            let new = self.cards(there).await;
            let new = new.into_iter().filter(|card| !before.contains(card));
            let new: Vec<_> = new.collect();
            if !new.is_empty() {
                back.push(Back::Edit(there, CanvasEdit::Remove(new)));
            }
        }
        let Some(room) = target else {
            return Err("That can’t be moved there".into());
        };
        let there = thing(
            Is::Workspace(room),
            name.clone(),
            many(rows.len(), "1 page", "pages"),
        );
        let says = match made {
            Some(_) => "New workspace",
            None => "Moved",
        };
        let mut all = vec![there];
        all.extend(rows);
        Ok(Receipt::done(says, all))
    }

    /// The cards of this in every workspace of the space.
    async fn stands_in(&self, key: Key, kind: CardKind) -> Vec<(WorkspaceId, Vec<CardId>)> {
        let now = self.product.snapshot(key.scope()).await.ok();
        let rooms = now.map_or(vec![], |now| now.active.iter().map(|w| w.id).collect());
        let mut all = vec![];
        for room in rooms {
            let there = Scope {
                workspace: Some(room),
                ..key.scope()
            };
            let now = self.product.snapshot(there).await.ok();
            let Some(canvas) = now.and_then(|now| now.canvas) else {
                continue;
            };
            let cards = canvas.cards.iter().filter(|card| card.kind == kind);
            let cards: Vec<_> = cards.map(|card| card.id).collect();
            if !cards.is_empty() {
                all.push((room, cards));
            }
        }
        all
    }

    async fn cards(&self, there: Scope) -> Vec<CardId> {
        let now = self.product.snapshot(there).await.ok();
        let canvas = now.and_then(|now| now.canvas);
        canvas.map_or(vec![], |canvas| canvas.cards.iter().map(|c| c.id).collect())
    }

    async fn sort_tasks(&self, key: Key, step: &Step, back: &mut Vec<Back>) -> Said<Receipt> {
        let ids = tasks(step)?;
        if let Some(Is::Workspace(room)) = step.to {
            for id in &ids {
                let was = self.task(key, *id).await.map_err(sorry)?.context.workspace;
                let was = was.map(|was| PlannerEdit::Change(vec![*id], TaskChange::Workspace(was)));
                back.extend(was.map(|was| Back::Tasks(key.scope(), was)));
            }
            let to = PlannerEdit::Change(ids, TaskChange::Workspace(room));
            self.edit(key.scope(), CanvasEdit::Planner(to)).await?;
            return Ok(Receipt::done("Moved", things(step)));
        }
        let project = self.project(key, step, back).await?;
        for id in &ids {
            let was = self.task(key, *id).await.map_err(sorry)?;
            let was = TaskChange::Project(was.project, was.plan.heading.clone());
            let was = PlannerEdit::Change(vec![*id], was);
            back.push(Back::Tasks(key.scope(), was));
        }
        let to = PlannerEdit::Change(ids, TaskChange::Project(project, None));
        self.edit(key.scope(), CanvasEdit::Planner(to)).await?;
        Ok(Receipt::done("Moved", things(step)))
    }

    /// The project that was meant, made where it is not there yet.
    async fn project(
        &self,
        key: Key,
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Option<ResourceId>> {
        let name = match (&step.to, &step.named) {
            (Some(Is::Project(id)), _) => return Ok(Some(*id)),
            (Some(_), _) => return Err("That is not a project".into()),
            (None, None) => return Ok(None),
            (None, Some(name)) => name.trim(),
        };
        let all = self.product.read(key.scope(), Query::TaskProjects).await;
        let View::TaskProjects(all) = all.map_err(refused)? else {
            return Err(sorry(Error::Unavailable));
        };
        let is = |p: &&p::TaskProject| p.title.to_lowercase() == name.to_lowercase();
        if let Some(known) = all.iter().find(is) {
            return Ok(Some(known.id));
        }
        let id = ResourceId::generate();
        let project = PlannerEdit::Project(p::TaskProject {
            id,
            title: name.to_owned(),
            notes: String::new(),
            headings: vec![],
            ink: p::TaskProject::next_ink(&all),
        });
        self.edit(key.scope(), CanvasEdit::Planner(project)).await?;
        back.push(Back::Tasks(key.scope(), PlannerEdit::RemoveProject(id)));
        Ok(Some(id))
    }

    async fn order(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let rooms = by_room(&step.with);
        if rooms.is_empty() {
            return Err("Only pages have an order".into());
        }
        for (room, cards) in rooms {
            let there = self.there(key, field, room)?;
            let was = self.product.read(there, Query::Outline).await;
            let View::Outline(was) = was.map_err(refused)? else {
                return Err(sorry(Error::Unavailable));
            };
            self.edit(there, CanvasEdit::ReorderRows(cards, None))
                .await?;
            back.push(Back::Edit(there, CanvasEdit::ReorderRows(was, None)));
        }
        Ok(Receipt::done("In order", things(step)))
    }

    async fn rename(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let name = step.text.trim().to_owned();
        let was = step.names.first().cloned().unwrap_or_default();
        let is = step.with.first().cloned().ok_or("Say what")?;
        match &is {
            Is::Workspace(room) => {
                let there = self.there(key, field, *room)?;
                let to = |name| Intent::RenameWorkspace(name).into_edit();
                let old = field.iter().find_map(|row| match row.target {
                    FieldTarget::Workspace(_, id) if id == *room => Some(row.title.clone()),
                    _ => None,
                });
                if old.as_ref().is_some_and(|day| day.parse::<Date>().is_ok()) {
                    return Err(
                        "This is the workspace of the day and keeps its name. Its pages can move into a new one"
                            .into(),
                    );
                }
                self.edit(there, to(name.clone())).await?;
                back.push(Back::Edit(there, to(old.unwrap_or(was))));
            }
            Is::Card(room, card) => {
                let there = self.there(key, field, *room)?;
                let to = |name| CanvasEdit::RenameRow(*card, name);
                self.edit(there, to(name.clone())).await?;
                back.push(Back::Edit(there, to(was)));
            }
            Is::Task(id) => {
                let old = self.task(key, *id).await.map_err(sorry)?;
                let mut new = old.clone();
                new.title.clone_from(&name);
                self.edit(
                    key.scope(),
                    CanvasEdit::Planner(PlannerEdit::Update(Box::new(new))),
                )
                .await?;
                back.push(Back::Tasks(key.scope(), PlannerEdit::Update(Box::new(old))));
            }
            Is::Note(id) => {
                let (old, _) = self.note(key, *id).await.map_err(sorry)?;
                // A note is called by its first line.
                let rest = old.split_once('\n').map_or("", |(_, rest)| rest);
                let mark = if old.starts_with('#') { "# " } else { "" };
                let new = format!("{mark}{name}\n{rest}");
                self.rewrite(key, *id, |_| new.clone(), back).await?;
            }
            Is::Bookmark(id, url) => {
                let to = |title: String| BookmarkAsk::Edit {
                    id: *id,
                    title,
                    url: Some(url.clone()),
                };
                self.bookmark(to(name.clone())).await?;
                back.push(Back::Bookmark(to(was)));
            }
            Is::Folder(id) => {
                let to = |title: String| BookmarkAsk::Edit {
                    id: *id,
                    title,
                    url: None,
                };
                self.bookmark(to(name.clone())).await?;
                back.push(Back::Bookmark(to(was)));
            }
            _ => return Err("That has no name to change".into()),
        }
        Ok(Receipt::done(
            "Renamed",
            vec![thing(is, name, String::new())],
        ))
    }

    async fn plan(&self, key: Key, step: &Step, back: &mut Vec<Back>) -> Said<Receipt> {
        let day = match step.day.as_deref().map(str::trim) {
            None => None,
            Some("none" | "someday" | "") => Some(None),
            Some(day) => Some(Some(
                day.parse::<Date>().map_err(|_| "day is not YYYY-MM-DD")?,
            )),
        };
        let time = match step.time.as_deref().map(str::trim) {
            None => None,
            Some("none" | "") => Some(None),
            Some(time) => {
                let time = format!("{time:0>5}").parse::<jiff::civil::Time>();
                let time = time.map_err(|_| "time is not HH:MM")?;
                Some(Some(time.strftime("%H:%M").to_string()))
            }
        };
        let mut from = vec![];
        let old = match step.with.as_slice() {
            [Is::Task(id)] => Some(self.task(key, *id).await.map_err(sorry)?),
            [] => None,
            // It is about that page.
            [Is::Card(room, card)] if *room == key.workspace => {
                from.push(*card);
                None
            }
            [Is::Page(_) | Is::Card(..)] => None,
            _ => return Err("One task at a time".into()),
        };
        let mut task = match &old {
            Some(old) => old.clone(),
            None => p::Task {
                plan: Box::default(),
                id: ResourceId::generate(),
                title: String::new(),
                notes: String::new(),
                due: None,
                due_time: None,
                deadline: None,
                repeat: None,
                project: None,
                context: p::TaskContext {
                    owner: p::Owner::Person,
                    workspace: Some(key.workspace),
                    cards: from,
                    source: None,
                    watch: None,
                },
                state: TaskState::Ready,
                run: false,
                review: false,
            },
        };
        if !step.text.trim().is_empty() {
            task.title = one_line(&step.text);
        }
        if task.title.is_empty() {
            return Err("Say what is to be done".into());
        }
        if !step.more.trim().is_empty() {
            task.notes.clone_from(&step.more);
        }
        if let Some(day) = day {
            task.due = day;
            task.plan.someday = step.day.as_deref() == Some("someday");
        }
        if let Some(time) = time {
            task.due_time = time;
            // An hour without a day is meant for today.
            task.due = task.due.or(task.due_time.is_some().then(today));
        }
        if let Some(minutes) = step.minutes {
            task.plan.duration = Some(minutes).filter(|m| *m > 0);
        }
        if let Some(every) = step.every {
            task.repeat = repeat(every);
            task.due = task.due.or(task.repeat.is_some().then(today));
        }
        if step.to.is_some() || step.named.is_some() {
            task.project = self.project(key, step, back).await?;
        }
        let id = task.id;
        let mut row = thing(Is::Task(id), task.title.clone(), when(&task));
        row.text = truncate(step.more.trim(), 200).0;
        let edit = match old {
            Some(old) => {
                back.push(Back::Tasks(key.scope(), PlannerEdit::Update(Box::new(old))));
                PlannerEdit::Update(Box::new(task))
            }
            None => {
                let gone = PlannerEdit::Change(vec![id], TaskChange::Remove);
                back.push(Back::Tasks(key.scope(), gone));
                PlannerEdit::Add(vec![task], None)
            }
        };
        let says = match edit {
            PlannerEdit::Add(..) => "Task",
            _ => "Task changed",
        };
        if let Err(why) = self.edit(key.scope(), CanvasEdit::Planner(edit)).await {
            back.pop();
            return Err(why);
        }
        Ok(Receipt::done(says, vec![row]))
    }

    async fn write(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let text = step.text.trim();
        if let ([Is::Note(id)], true, true) = (step.with.as_slice(), text.is_empty(), step.stands) {
            let (text, summary) = self.note(key, *id).await.map_err(sorry)?;
            let says = self.stand(key, field, step, (*id, &summary.title, &text), back);
            return Ok(Receipt::done(says.await?, things(step)));
        }
        if text.is_empty() {
            return Err("There is nothing to write".into());
        }
        if let [Is::Note(id)] = step.with.as_slice() {
            let add = |old: &str| {
                let old = old.trim_end();
                let last = old.lines().next_back().unwrap_or_default().trim_start();
                // Under a list it is one more of it.
                let list = |line: &str| line.starts_with("- ") || line.starts_with("* ");
                let gap = if list(last) && list(text) {
                    "\n"
                } else {
                    "\n\n"
                };
                format!("{old}{gap}{text}\n")
            };
            self.rewrite(key, *id, add, back).await?;
            let mut says = "Added".to_owned();
            if step.stands {
                let (text, summary) = self.note(key, *id).await.map_err(sorry)?;
                let note = (*id, summary.title.as_str(), text.as_str());
                let there = self.stand(key, field, step, note, back).await;
                says = there.unwrap_or(says);
            }
            return Ok(Receipt::done(says, things(step)));
        }
        let create = NoteCall::Create {
            request_id: ResourceId::generate().to_string(),
            markdown: format!("{text}\n"),
        };
        let made = self.product.book(key.scope(), Notes::Call(create)).await;
        let NoteResponse::Applied { summary, .. } = made.map_err(refused)? else {
            return Err(sorry(Error::Unavailable));
        };
        let id = ResourceId::parse(&summary.id).ok_or_else(|| sorry(Error::Unavailable))?;
        back.push(Back::Note(NoteCall::Trash { id: summary.id }));
        let says = match step.stands {
            true => {
                let note = (id, summary.title.as_str(), text);
                // It is written all the same.
                let there = self.stand(key, field, step, note, back).await;
                there.unwrap_or_else(|_| "Note, in Notes".into())
            }
            false => "Note".into(),
        };
        let mut row = thing(Is::Note(id), summary.title, String::new());
        row.text = truncate(&summary.preview, 200).0;
        Ok(Receipt::done(says, vec![row]))
    }

    /// Puts a note of theirs on the canvas, beside what they named, and says
    /// where that is.
    async fn stand(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        (id, title, text): (ResourceId, &str, &str),
        back: &mut Vec<Back>,
    ) -> Said<String> {
        let by = self.beside(key, field, step).await;
        let room = by.as_ref().map_or(key.workspace, |(room, ..)| *room);
        let there = match room == key.workspace {
            true => key.scope(),
            false => self.there(key, field, room)?,
        };
        let says = match by.as_ref().map(|(.., name)| name.trim()) {
            None | Some("") => "Note, on the canvas".to_owned(),
            Some(name) => format!("Note, beside {name}"),
        };
        let by = by.map(|(_, card, _)| card);
        let now = self.product.snapshot(there).await.map_err(refused)?;
        let stood = now.canvas.is_some_and(|canvas| {
            let mut cards = canvas.cards.iter();
            cards.any(|card| card.kind == CardKind::Note(id))
        });
        if stood {
            return Ok("Note, on the canvas".into());
        }
        let note = Open::Note {
            profile: key.profile,
            id,
            title: title.to_owned(),
        };
        // The window knows what is free. Without one it lies in its row.
        let (reply, at) = oneshot::channel();
        let size = p::note_size(text);
        let at = match self.desk.in_room(there, Order::Room { size, by, reply }) {
            true => at.await.ok(),
            false => None,
        };
        let open = Intent::Open {
            content: Open::Batch(vec![(note, at)]),
            origin: by.map_or(Origin::Field, Origin::Card),
        };
        let before = self.cards(there).await;
        self.edit(there, open.into_edit()).await?;
        let new = self.cards(there).await;
        if let Some(card) = new.into_iter().find(|card| !before.contains(card)) {
            back.push(Back::Edit(there, CanvasEdit::Remove(vec![card])));
            self.desk.in_room(there, Order::Stands(room, card));
        }
        Ok(says)
    }

    /// The card a note is to stand beside, and what it is called. One in this
    /// workspace goes first.
    async fn beside(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
    ) -> Option<(WorkspaceId, CardId, String)> {
        let cards = || {
            let cards = field.iter().filter_map(|row| match row.target {
                FieldTarget::Card(_, room, card) => Some((room, card, row)),
                _ => None,
            });
            let here = cards.clone().filter(|(room, ..)| *room == key.workspace);
            here.chain(cards.filter(|(room, ..)| *room != key.workspace))
        };
        let host = |url: &str| site(url).map(|site| site.to_lowercase());
        let found = match (&step.to, &step.named) {
            (Some(Is::Card(_, id)), _) => cards().find(|(_, card, _)| card == id),
            (Some(Is::Page(url) | Is::Bookmark(_, url)), _) => {
                // It may have led on to another page of the same site.
                let site = host(url);
                let mut near = cards().filter(|(room, ..)| *room == key.workspace);
                (cards().find(|(.., row)| same(&row.address, url)))
                    .or_else(|| near.find(|(.., row)| site.is_some() && host(&row.address) == site))
            }
            (Some(is), _) => {
                let kind = match is {
                    Is::Note(id) => CardKind::Note(*id),
                    Is::Task(id) => CardKind::Task(*id),
                    Is::Agent(id) => CardKind::AgentSession(*id),
                    _ => return None,
                };
                let canvas = self.product.snapshot(key.scope()).await.ok()?.canvas?;
                let card = canvas.cards.iter().find(|card| card.kind == kind)?;
                return Some((key.workspace, card.id, card.title.clone()));
            }
            (None, Some(name)) => {
                let name = name.trim().to_lowercase();
                let named = |row: &FieldEntry| {
                    let title = row.title.to_lowercase();
                    title.contains(&name) || host(&row.address).is_some_and(|h| h.contains(&name))
                };
                cards().find(|(room, _, row)| *room == key.workspace && named(row))
            }
            (None, None) => None,
        };
        let (room, card, row) = found?;
        let name = site(&row.address).unwrap_or_else(|| row.title.clone());
        Some((room, card, name))
    }

    /// Someone may be writing in it just now, so it is read again where it
    /// changed in between.
    async fn rewrite(
        &self,
        key: Key,
        id: ResourceId,
        new: impl Fn(&str) -> String,
        back: &mut Vec<Back>,
    ) -> Said<()> {
        for _ in 0..3 {
            let (old, summary) = self.note(key, id).await.map_err(sorry)?;
            if !summary.editable {
                return Err("That note can only be read".into());
            }
            let write = NoteCall::Write {
                request_id: ResourceId::generate().to_string(),
                id: id.to_string(),
                base_revision: summary.revision,
                markdown: new(&old),
                settle: false,
            };
            let written = self.product.book(key.scope(), Notes::Call(write)).await;
            if let NoteResponse::Applied { summary, .. } = written.map_err(refused)? {
                back.push(Back::Text(id, old, summary.revision));
                return Ok(());
            }
        }
        Err("It is being written in just now".into())
    }

    /// The folder that was meant, made where it is not there yet.
    async fn folder(&self, step: &Step, back: &mut Vec<Back>) -> Said<Option<i64>> {
        let name = match (&step.to, &step.named) {
            (Some(Is::Folder(id)), _) => return Ok(Some(*id)),
            (Some(_), _) => return Err("That is not a folder".into()),
            (None, None) => return Ok(None),
            (None, Some(name)) => name.trim().to_owned(),
        };
        let known = self.nodes(BookmarkRequest::Search {
            query: name.clone(),
        });
        let is = |n: &&BookmarkNode| n.is_folder() && n.title.to_lowercase() == name.to_lowercase();
        if let Some(folder) = known.iter().find(is) {
            return Ok(Some(folder.id));
        }
        let made = BookmarkAsk::NewFolder {
            parent: None,
            title: name,
        };
        self.bookmark(made).await?;
        let id = self.bookmarks.1.borrow().value.added;
        let id = id.ok_or_else(|| sorry(Error::Unavailable))?;
        back.push(Back::Bookmark(BookmarkAsk::Remove(id)));
        Ok(Some(id))
    }

    async fn keep(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let mut pages = things(step);
        if pages.is_empty() {
            let (card, room, _, title) = self.front(key).await.ok_or("No page is open")?;
            pages.push(thing(Is::Card(room, card), title, String::new()));
        }
        for page in &mut pages {
            if let Some(Is::Card(_, card)) = page.is {
                let row = field
                    .iter()
                    .find(|row| matches!(row.target, FieldTarget::Card(_, _, id) if id == card));
                if let Some(row) = row.filter(|_| page.title.is_empty()) {
                    page.title.clone_from(&row.title);
                }
                page.url = row.map(|row| row.address.clone());
            }
        }
        pages.retain(|page| page.url.as_ref().is_some_and(|url| !url.is_empty()));
        if pages.is_empty() {
            return Err("Only pages can be bookmarked".into());
        }
        let parent = self.folder(step, back).await?;
        for page in &pages {
            let url = page.url.clone().unwrap_or_default();
            let add = BookmarkAsk::Add {
                parent,
                title: page.title.clone(),
                url,
            };
            self.bookmark(add).await?;
            let added = self.bookmarks.1.borrow().value.added;
            back.extend(added.map(|id| Back::Bookmark(BookmarkAsk::Remove(id))));
        }
        Ok(Receipt::done("Bookmarked", pages))
    }

    async fn delete(
        &self,
        key: Key,
        field: &[FieldEntry],
        step: &Step,
        back: &mut Vec<Back>,
    ) -> Said<Receipt> {
        let rows = things(step);
        for (is, row) in step.with.iter().zip(&rows) {
            match is {
                Is::Task(id) => {
                    let of = |change| PlannerEdit::Change(vec![*id], change);
                    let gone = CanvasEdit::Planner(of(TaskChange::Remove));
                    self.edit(key.scope(), gone).await?;
                    back.push(Back::Tasks(key.scope(), of(TaskChange::Restore)));
                }
                Is::Project(id) => {
                    let all = self.product.read(key.scope(), Query::TaskProjects).await;
                    let was = match all.map_err(refused)? {
                        View::TaskProjects(all) => all.into_iter().find(|p| p.id == *id),
                        _ => None,
                    };
                    let gone = CanvasEdit::Planner(PlannerEdit::RemoveProject(*id));
                    self.edit(key.scope(), gone).await?;
                    let was = was.map(PlannerEdit::Project);
                    back.extend(was.map(|was| Back::Tasks(key.scope(), was)));
                }
                Is::Note(id) => {
                    // Nothing stays where it stood.
                    for (room, cards) in self.stands_in(key, CardKind::Note(*id)).await {
                        self.take_away(key, field, room, cards, back).await?;
                    }
                    let id = id.to_string();
                    let gone = Notes::Call(NoteCall::Trash { id: id.clone() });
                    let gone = self.product.book(key.scope(), gone).await;
                    drop(gone.map_err(refused)?);
                    back.push(Back::Note(NoteCall::Restore { id }));
                }
                Is::Bookmark(id, _) | Is::Folder(id) => {
                    let was = self.nodes(BookmarkRequest::Path { id: *id });
                    let was = was.last().cloned();
                    self.bookmark(BookmarkAsk::Remove(*id)).await?;
                    // Only the last removal is kept whole.
                    back.push(Back::Bookmark(match (is, step.with.len()) {
                        (Is::Bookmark(_, url), 2..) => BookmarkAsk::Add {
                            parent: was.and_then(|was| was.parent),
                            title: row.title.clone(),
                            url: url.clone(),
                        },
                        _ => BookmarkAsk::Restore,
                    }));
                }
                Is::Workspace(room) => self.close_room(key, field, *room, back).await?,
                Is::Card(room, card) => {
                    self.take_away(key, field, *room, vec![*card], back).await?;
                }
                Is::Page(_) => {
                    let one = Step {
                        with: vec![is.clone()],
                        ..Step::new(Do::ForgetHistory)
                    };
                    self.forget(&one, back).await?;
                }
                _ => return Err(format!("{} can’t be deleted from here", row.title)),
            }
        }
        Ok(Receipt {
            gone: true,
            ..Receipt::done("Deleted", rows)
        })
    }

    async fn steer(&self, key: Key, step: &Step) -> Said<Receipt> {
        let book = self.runs.upgrade().ok_or("The app is closing")?;
        let views = book.views.borrow().clone();
        let mut agents: Vec<Key> = vec![];
        for is in &step.with {
            let Is::Agent(run) = is else {
                return Err("That is not an agent".into());
            };
            agents.extend(views.entries.get(run).map(|run| run.key));
        }
        if step.with.is_empty() {
            let live = views
                .entries
                .values()
                .filter(|run| run.live && run.key.run != key.run);
            agents.extend(live.map(|run| run.key));
        }
        if agents.is_empty() {
            return Err("No agent is at work".into());
        }
        let mut rows = vec![];
        for agent in agents {
            let live = views.entries.get(&agent.run);
            let ask = match (step.does, live.is_some_and(|run| run.live)) {
                (Do::Stop, true) => RunAsk::Stop(agent),
                (Do::Stop, false) => return Err("It is done already".into()),
                (_, true) => RunAsk::Steer(agent, step.text.clone()),
                (_, false) => {
                    let reply = Reply {
                        words: step.text.clone(),
                        to: live.and_then(|run| run.waits_for().cloned()),
                    };
                    RunAsk::Reply(agent, reply)
                }
            };
            let told = book.clone().apply(agent.scope(), None, ask).await;
            told.map_err(|_| "It can’t hear that just now")?;
            let name = live.map(|run| run.words.clone()).unwrap_or_default();
            rows.push(thing(Is::Agent(agent.run), one_line(&name), String::new()));
        }
        Ok(Receipt::done(
            if step.does == Do::Stop {
                "Stopped"
            } else {
                "Told"
            },
            rows,
        ))
    }

    async fn forget(&self, step: &Step, back: &mut Vec<Back>) -> Said<Receipt> {
        use crate::history::HistoryAsk;
        let now = jiff::Timestamp::now().as_second();
        let end = now + 60;
        if step.with.is_empty() {
            let Some(minutes) = step.minutes else {
                self.past(HistoryAsk::Clear).await?;
                return Ok(Receipt::done("All history is cleared", vec![]));
            };
            let start = (now - i64::from(minutes) * 60).max(0);
            self.past(HistoryAsk::Range { start, end }).await?;
            if minutes <= 1440 {
                back.push(Back::History);
            }
            let says = match minutes {
                60 => "The last hour is out of your history".to_owned(),
                m if m < 60 => format!("The last {m} minutes are out of your history"),
                m if m <= 1440 => {
                    format!("The last {} hours are out of your history", m.div_ceil(60))
                }
                m => format!("The last {} days are out of your history", m.div_ceil(1440)),
            };
            return Ok(Receipt::done(says, vec![]));
        }
        let rows = things(step);
        for (i, row) in rows.iter().enumerate() {
            let url = row.url.clone().ok_or("Only pages stand in the history")?;
            let front = url::Url::parse(&url).is_ok_and(|u| u.path() == "/" && u.query().is_none());
            self.past(match site(&url).filter(|_| front) {
                Some(site) => HistoryAsk::ForgetSite(site),
                None => HistoryAsk::RemovePage { url, start: 0, end },
            })
            .await?;
            // Only the last one is kept to be brought back.
            if i + 1 == rows.len() && i == 0 {
                back.push(Back::History);
            }
        }
        Ok(Receipt {
            gone: true,
            ..Receipt::done("Out of your history", rows)
        })
    }
}

trait IntoEdit {
    fn into_edit(self) -> CanvasEdit;
}
impl IntoEdit for Intent {
    fn into_edit(self) -> CanvasEdit {
        CanvasEdit::Intent(self)
    }
}

fn tasks(step: &Step) -> Said<Vec<ResourceId>> {
    let ids = step.with.iter().map(|is| match is {
        Is::Task(id) => Ok(*id),
        _ => Err("That is not a task".to_owned()),
    });
    ids.collect()
}

/// Cards by the workspace they are in, in the order they were named.
fn by_room(with: &[Is]) -> Vec<(WorkspaceId, Vec<CardId>)> {
    let mut rooms: Vec<(WorkspaceId, Vec<CardId>)> = vec![];
    for is in with {
        let Is::Card(room, card) = is else { continue };
        match rooms.iter_mut().find(|(known, _)| known == room) {
            Some((_, cards)) if cards.contains(card) => {}
            Some((_, cards)) => cards.push(*card),
            None => rooms.push((*room, vec![*card])),
        }
    }
    rooms
}

/// The same page, however its address is written.
fn same(a: &str, b: &str) -> bool {
    let plain = |url: &str| zephium_find::pages::address(url);
    !a.is_empty() && plain(a).is_some_and(|a| Some(a) == plain(b))
}

fn one_line(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&words, 400).0
}

/// When a task is for, as one reads it.
fn when(task: &p::Task) -> String {
    let day = task.due.map(|day| match day {
        day if day == today() => "today".to_owned(),
        day if Some(day) == today().add_days(1) => "tomorrow".to_owned(),
        day => said_day(day),
    });
    let mut when: Vec<String> = day.into_iter().chain(task.due_time.clone()).collect();
    if task.repeat.is_some() {
        when.push("again and again".into());
    }
    when.join(", ")
}

fn repeat(every: Every) -> Option<Repeat> {
    let (unit, weekdays) = match every {
        Every::Never => return None,
        Every::Day => (RepeatUnit::Day, 0),
        Every::Weekday => (RepeatUnit::Week, 0b1_1111),
        Every::Week => (RepeatUnit::Week, 0),
        Every::Month => (RepeatUnit::Month, 0),
        Every::Year => (RepeatUnit::Year, 0),
    };
    Some(Repeat {
        every: 1,
        unit,
        weekdays,
        month_day: None,
        from: RepeatFrom::Due,
        until: None,
    })
}
