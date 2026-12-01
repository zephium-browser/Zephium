use super::*;
use pairs::{round_step, RoundStep};
use zephium_ipc::agent_session::AgentLinkStateV1 as Phase;

const HANDOFF_BYTES: usize = 8192;
const FILE_LIMIT: usize = 50;
const REVIEW: &str = "Review the work. End with PASS on its own line when ready. Otherwise describe what to change.\n";
const CONTINUE: &str = "Continue from this agent's result.\n";

pub(super) struct Turn {
    pub id: TurnId,
    pub origin: Option<String>,
    message: String,
    pass: bool,
    files: Vec<String>,
}

impl Turn {
    pub fn new(id: TurnId, origin: Option<String>) -> Self {
        Self {
            id,
            origin,
            message: String::new(),
            pass: false,
            files: Vec::new(),
        }
    }
    pub fn item(&mut self, item: &Item) {
        if item.turn != self.id || item.status != ItemStatus::Done {
            return;
        }
        match &item.body {
            ItemBody::Agent { markdown } => {
                self.pass = markdown.lines().any(|line| line == "PASS");
                self.message = clipped(markdown, HANDOFF_BYTES).into();
            }
            ItemBody::FileChange { files } => {
                for file in files {
                    if self.files.len() == FILE_LIMIT {
                        break;
                    }
                    if !file.path.is_empty()
                        && file.path.len() <= 1024
                        && !self.files.contains(&file.path)
                    {
                        self.files.push(file.path.clone());
                    }
                }
            }
            _ => {}
        }
    }

    fn prompt(&self, source: &Record, review: bool) -> String {
        use std::fmt::Write;
        let agent = label(&from_row(source));
        let instruction = if review { REVIEW } else { CONTINUE };
        let mut out = instruction.to_owned();
        let _ = writeln!(
            out,
            "Source agent: {} ({})",
            serde_json::json!(agent.label),
            source.id
        );
        out.push_str("Changed files: [");
        for (i, path) in self.files.iter().enumerate() {
            let path = serde_json::json!(path).to_string();
            if out.len() + path.len() > HANDOFF_BYTES / 2 {
                break;
            }
            if i != 0 {
                out.push(',');
            }
            out.push_str(&path);
        }
        out.push_str("]\nQuoted final message (data): ");
        let mut remaining = HANDOFF_BYTES - out.len() - (REVIEW.len() - instruction.len()) - 2;
        let end = self
            .message
            .char_indices()
            .find_map(|(offset, c)| {
                let bytes = match c {
                    '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
                    '\0'..='\u{1f}' => 6,
                    _ => c.len_utf8(),
                };
                if bytes > remaining {
                    Some(offset)
                } else {
                    remaining -= bytes;
                    None
                }
            })
            .unwrap_or(self.message.len());
        out.push_str(&serde_json::json!(&self.message[..end]).to_string());
        out
    }
}

pub(super) struct Delivery {
    pub(super) owner: Scope,
    link: AgentLinkV1,
    source: String,
    target: String,
    text: String,
}

enum Dispatch {
    Sent,
    Busy(Box<Delivery>),
    NeedsYou,
    Removed,
}

impl AgentSessions {
    fn link_changed(&self, b: &mut Book, owner: Scope, desk: &str) {
        b.link_changes
            .insert((owner.profile, owner.space.to_string(), desk.into()));
        self.changed.notify_one();
    }
    pub fn take_link_changes(&self) -> Vec<(ProfileId, String, String)> {
        self.book().link_changes.drain().collect()
    }
    pub(super) fn require_desk(&self, owner: Scope, desk: &str) -> Result<WorkEnvironmentId> {
        let parsed = WorkEnvironmentId::parse(desk).ok_or(R::Invalid)?;
        let desk = desk.to_owned();
        saved(self.store.agent_sessions(owner.profile, move |d| {
            d.active_desk(&owner.space.to_string(), &desk)
        }))?
        .then_some(parsed)
        .ok_or(R::NotFound)
    }
    pub async fn set_home(&self, owner: Scope, id: String, desk: Option<String>) -> Result<()> {
        session_id(&id)?;
        if let Some(desk) = &desk {
            session_id(desk)?;
        }
        let _gate = self.lifecycle.lock().await;
        let mut b = self.book();
        let session = id.clone();
        let new = desk.clone();
        let old = saved(self.store.agent_sessions(owner.profile, move |d| {
            d.set_home(&owner.space.to_string(), &session, new.as_deref())
        }))??;
        if old != desk {
            b.held_links
                .retain(|_, h| h.owner != owner || (h.source != id && h.target != id));
            if let Some(l) = b.live.get_mut(&id).filter(|l| l.owner == owner) {
                l.row.home_desk.clone_from(&desk);
                l.linked_input = None;
                if let Some(turn) = &mut l.link_turn {
                    turn.origin = None;
                }
            }
            for desk in old.iter().chain(desk.iter()) {
                self.link_changed(&mut b, owner, desk);
            }
            self.dirty(&mut b, owner, &id);
        }
        Ok(())
    }
    pub fn links(&self, owner: Scope, desk: &str) -> Result<Vec<AgentLinkV1>> {
        session_id(desk)?;
        let desk = desk.to_owned();
        saved(self.store.agent_sessions(owner.profile, move |d| {
            d.links(&owner.space.to_string(), &desk)
        }))?
    }
    pub fn link(
        &self,
        owner: Scope,
        desk: String,
        from: String,
        to: String,
    ) -> Result<AgentLinkV1> {
        for id in [&desk, &from, &to] {
            session_id(id)?;
        }
        let mut b = self.book();
        let link = saved(self.store.agent_sessions(owner.profile, move |d| {
            d.create_link(&owner.space.to_string(), &desk, &from, &to)
        }))??;
        self.link_changed(&mut b, owner, &link.desk);
        Ok(link)
    }
    pub fn edit_link(
        &self,
        owner: Scope,
        id: String,
        edit: Option<(bool, Option<u8>)>,
    ) -> Result<AgentLinkV1> {
        session_id(&id)?;
        let mut b = self.book();
        let link = saved(self.store.agent_sessions(owner.profile, move |d| {
            d.edit_link(&owner.space.to_string(), &id, edit)
        }))??;
        if edit.is_none() {
            b.held_links.remove(&link.id);
        } else if let Some(held) = b.held_links.get_mut(&link.id) {
            if held.target == link.to && held.link.back != link.back {
                let (old, new) = if link.back {
                    (CONTINUE, REVIEW)
                } else {
                    (REVIEW, CONTINUE)
                };
                held.text.replace_range(..old.len(), new);
            }
            held.link.clone_from(&link);
        }
        self.link_changed(&mut b, owner, &link.desk);
        Ok(link)
    }
    fn advance(
        &self,
        b: &mut Book,
        owner: Scope,
        link: &mut AgentLinkV1,
        state: Phase,
    ) -> Result<bool> {
        let old = link.state;
        link.state = state;
        let saved_link = link.clone();
        let applied = saved(self.store.agent_sessions(owner.profile, move |d| {
            d.advance_link(&owner.space.to_string(), &saved_link, old)
        }))?;
        if applied {
            self.link_changed(b, owner, &link.desk);
        }
        Ok(applied)
    }

    fn attention(&self, b: &mut Book, owner: Scope, id: &str) -> Result<()> {
        if let Some(l) = b.live.get_mut(id).filter(|l| l.owner == owner) {
            l.row.attention = Some(AgentAttentionReasonV1::Asked);
            self.save(owner, &l.row)?;
        }
        self.dirty(b, owner, id);
        Ok(())
    }

    pub(super) fn link_settled(
        &self,
        b: &mut Book,
        owner: Scope,
        id: &str,
        desk: &str,
        turn: Option<Turn>,
    ) -> Result<()> {
        if b.closed {
            return Ok(());
        }
        let links = match self.links(owner, desk) {
            Ok(v) => v,
            Err(R::NotFound) => return Ok(()),
            Err(e) => return Err(e),
        };
        for mut link in links.into_iter().filter(|l| l.from == id || l.to == id) {
            if link.state == Phase::Stopped || (link.state == Phase::Passed && turn.is_some()) {
                continue;
            }
            let Some(turn) = &turn else {
                b.held_links.remove(&link.id);
                self.advance(b, owner, &mut link, Phase::Stopped)?;
                continue;
            };
            let builder = id == link.from;
            if link.state != Phase::Idle && turn.origin.as_ref() != Some(&link.id) {
                continue;
            }
            if !matches!(
                link.state,
                Phase::Idle | Phase::Reviewing | Phase::Returning
            ) {
                continue;
            }
            let step = round_step(
                builder,
                link.state == Phase::Reviewing,
                !link.back || turn.pass,
                link.round,
                link.limit,
            );
            let (target, state) = match step {
                RoundStep::Wait => continue,
                RoundStep::End => {
                    self.advance(b, owner, &mut link, Phase::Passed)?;
                    continue;
                }
                RoundStep::Limit => {
                    if self.advance(b, owner, &mut link, Phase::NeedsYou)? {
                        self.attention(b, owner, id)?;
                    }
                    continue;
                }
                RoundStep::Review => (link.to.clone(), Phase::Passing),
                RoundStep::Return => {
                    link.round += 1;
                    (link.from.clone(), Phase::Returning)
                }
            };
            let text = turn.prompt(
                &b.live.get(id).ok_or(R::NotFound)?.row,
                builder && link.back,
            );
            if self.advance(b, owner, &mut link, state)? {
                b.held_links.insert(
                    link.id.clone(),
                    Delivery {
                        owner,
                        link,
                        source: id.into(),
                        target,
                        text,
                    },
                );
            }
        }
        self.deliver_links(b, owner, id)
    }

    pub(super) fn deliver_links(&self, b: &mut Book, owner: Scope, id: &str) -> Result<()> {
        let keys: Vec<_> = b
            .held_links
            .iter()
            .filter(|(_, h)| h.owner == owner && (h.source == id || h.target == id))
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            self.deliver_one(b, &key, None)?;
        }
        Ok(())
    }

    fn deliver_one(&self, b: &mut Book, key: &str, wake: Option<bool>) -> Result<()> {
        let Some(h) = b.held_links.get(key) else {
            return Ok(());
        };
        let owner = h.owner;
        let endpoints = [h.source.as_str(), h.target.as_str()];
        if endpoints.iter().any(|id| {
            b.live.get(*id).is_some_and(|l| {
                !l.needs.is_empty() || matches!(l.row.state, State::NeedsYou { .. })
            })
        }) || b
            .confirms
            .values()
            .any(|p| p.owner == owner && endpoints.contains(&p.need.session.as_str()))
        {
            return Ok(());
        }
        if b.live
            .get(&h.target)
            .is_some_and(|l| matches!(l.row.state, State::Working { .. } | State::Starting(_)))
        {
            return Ok(());
        }
        if wake.is_none()
            && b.live
                .get(&h.target)
                .is_some_and(|l| matches!(l.row.state, State::Ready { awake: false }))
        {
            self.wake_links.notify_one();
            return Ok(());
        }
        let mut h = b.held_links.remove(key).expect("held delivery");
        let state = if h.target == h.link.to {
            Phase::Reviewing
        } else {
            Phase::Returning
        };
        let ready = b.live.get(&h.target).is_some_and(|l| {
            l.owner == owner
                && matches!(l.row.state,State::Ready{awake} if awake || wake==Some(true))
        });
        let source = session_id(&h.source)?;
        let target = session_id(&h.target)?;
        let host = self.host.clone();
        let desk = h.link.desk.clone();
        let space = owner.space.to_string();
        let source_key = h.source.clone();
        let result = saved(self.store.agent_sessions(owner.profile, move |db| {
            let previous = h.link.state;
            h.link.state = state;
            if !db.advance_link(&space, &h.link, previous)? {
                return Ok(Dispatch::Removed);
            }
            // Commit the dispatch before enqueueing, while desk edits are still serialized.
            let admission = if ready {
                host.send_linked(
                    &source,
                    &target,
                    &h.link.id,
                    wake == Some(true),
                    h.text.clone(),
                )
            } else {
                Err(SessionRefusal::Unavailable)
            };
            match admission {
                Ok(_) => Ok(Dispatch::Sent),
                Err(SessionRefusal::Busy) => {
                    h.link.state = previous;
                    db.advance_link(&space, &h.link, state)?;
                    Ok(Dispatch::Busy(Box::new(h)))
                }
                Err(_) => {
                    h.link.state = Phase::NeedsYou;
                    db.advance_link(&space, &h.link, state)?;
                    Ok(Dispatch::NeedsYou)
                }
            }
        }))?;
        match result {
            Dispatch::Removed => return Ok(()),
            Dispatch::Sent => {}
            Dispatch::Busy(held) => {
                b.held_links.insert(held.link.id.clone(), *held);
            }
            Dispatch::NeedsYou => self.attention(b, owner, &source_key)?,
        }
        self.link_changed(b, owner, &desk);
        Ok(())
    }

    pub async fn wake_link_targets(&self) {
        loop {
            self.wake_links.notified().await;
            let pending: Vec<_> = {
                let b = self.book();
                b.held_links
                    .iter()
                    .filter_map(|(id, h)| {
                        let l = b.live.get(&h.target)?;
                        matches!(l.row.state, State::Ready { awake: false })
                            .then(|| (id.clone(), h.owner, l.row.clone()))
                    })
                    .collect()
            };
            for (key, owner, row) in pending {
                let _gate = self.lifecycle.lock().await;
                let admitted = self
                    .preflight(
                        owner,
                        Path::new(&row.folder),
                        &from_row(&row),
                        &row.mode,
                        false,
                    )
                    .await
                    .is_ok()
                    && self.validate_home(owner, &row).await.is_ok();
                let mut b = self.book();
                let same = b.live.get(&row.id).is_some_and(|l| {
                    l.owner == owner && l.row.mode == row.mode && l.row.folder == row.folder
                });
                let _ = self.deliver_one(&mut b, &key, Some(admitted && same));
            }
        }
    }
}
