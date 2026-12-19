use crate::{
    capture::{Kind, Target},
    *,
};
use std::{collections::HashMap, time::Duration};
use zephium_core::work::runtime::{
    WorkConfirmCategoryV1 as Category, WorkConfirmDecisionV1 as Consent, WorkExecutionFact,
    WorkExecutionStatus, WorkStepKindV1, WorkStepStatus,
};
use zephium_engine::workflow::{Document, Event, Reply, Request};

#[derive(Clone)]
pub struct Draft {
    pub(crate) workflow: Workflow,
    pub(crate) captures: HashMap<ResourceId, Grab>,
    pub(crate) profile: ProfileId,
}

impl Draft {
    pub fn empty(profile: ProfileId) -> Self {
        Self::new(profile, String::new(), String::new())
    }
    fn new(profile: ProfileId, name: String, command: String) -> Self {
        Self {
            profile,
            captures: HashMap::new(),
            workflow: Workflow {
                id: ResourceId::generate(),
                name,
                command,
                steps: vec![],
                collects: vec![],
                schedule: None,
            },
        }
    }
    pub fn edit(profile: ProfileId, workflow: Workflow) -> Self {
        Self {
            profile,
            workflow,
            captures: HashMap::new(),
        }
    }
    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }
    pub fn name(&mut self, name: String, command: String) -> Result<(), Error> {
        if !bounded(&name, 1024) || command.len() > 64 {
            return Err(Reason::InvalidName.into());
        }
        self.workflow.name = name;
        self.workflow.command = command;
        if !self.workflow.valid() {
            return Err(Error::InvalidWorkflow);
        }
        Ok(())
    }

    pub fn schedule(&mut self, schedule: Option<Schedule>) {
        self.workflow.schedule = schedule;
    }

    /// Only successful page visits and explicit picks survive. No prompts,
    /// generated instructions, form text, or former grants cross this boundary.
    pub fn from_agent(
        profile: ProfileId,
        run: &WorkExecutionFact,
        name: String,
        command: String,
    ) -> Result<Self, Error> {
        if run.status != WorkExecutionStatus::Completed {
            return Err(Error::IncompleteReceipt);
        }
        let mut draft = Self::new(profile, name, command);
        for (index, fact) in run.steps.iter().enumerate() {
            if fact.status != WorkStepStatus::Succeeded {
                continue;
            }
            match &fact.kind {
                WorkStepKindV1::Read { url, .. } => {
                    draft.push(Step::Visit(address(url).map_err(|e| e.at(index))?))?;
                }
                WorkStepKindV1::Confirm { confirm }
                    if matches!(
                        confirm.decision,
                        Some(Consent::Approved | Consent::AllowedForRun)
                    ) =>
                {
                    // No replayable element identity or transferable consent in a receipt.
                    let name = match confirm.category {
                        Category::Communication => "Review the message before sending",
                        Category::Purchase => "Review the order before placing it",
                        Category::Destructive => "Review the removal or cancellation",
                        Category::Save => "Review the changes before saving",
                        Category::Edit | Category::Type => "Enter the information on this page",
                    };
                    let at = confirm
                        .page
                        .and_then(|id| run.steps.iter().find(|f| f.id == id))
                        .filter(|f| f.status == WorkStepStatus::Succeeded)
                        .and_then(|f| match &f.kind {
                            WorkStepKindV1::Read { url, .. } => address(url).ok(),
                            _ => None,
                        });
                    draft.push(match at {
                        Some(url) => Step::Ask {
                            url,
                            name: name.into(),
                        },
                        None => Step::Instruction(name.into()),
                    })?;
                }
                _ => {}
            }
        }
        draft
            .workflow
            .valid()
            .then_some(draft)
            .ok_or(Error::InvalidWorkflow)
    }

    fn push(&mut self, step: Step) -> Result<(), Error> {
        if self.workflow.steps.last() == Some(&step) && !matches!(step, Step::Action { .. }) {
            return Ok(());
        }
        if self.workflow.steps.len() >= 128 {
            return Err(Error::Capacity);
        }
        self.workflow.steps.push(step);
        Ok(())
    }

    fn events(&mut self, url: &str, events: Vec<Event>) -> Result<(), Error> {
        if events.len() > 32 {
            return Err(Error::Capacity);
        }
        for e in events {
            self.push(match e {
                Event::Input => Step::Ask {
                    url: address(url)?,
                    name: "Enter the information on this page".into(),
                },
                Event::Button { anchor, label } => {
                    let at = Target {
                        anchor,
                        kind: Kind::Button,
                    }
                    .place(url, label)?;
                    Step::Action {
                        description: format!("Press “{}”", at.quote),
                        at,
                    }
                }
            })?;
        }
        Ok(())
    }

    pub fn sentences(&self) -> Vec<String> {
        self.workflow
            .steps
            .iter()
            .map(|step| match step {
                Step::Visit(url) => {
                    let url = url::Url::parse(url).ok();
                    let host = url.as_ref().and_then(|u| u.host_str());
                    let host = host.map(|h| h.strip_prefix("www.").unwrap_or(h));
                    match host {
                        Some(site) => format!("Open {}", zephium_product::sites::site_name(site)),
                        None => "Open a page".into(),
                    }
                }
                Step::Open { name, .. } | Step::Ask { name, .. } => name.clone(),
                Step::Action { description, .. } => description.clone(),
                Step::Instruction(s) => s.clone(),
                Step::Read(at) => format!(
                    "Read {}",
                    self.workflow
                        .collects
                        .iter()
                        .find(|c| c.at == *at)
                        .map_or(at.quote.as_str(), |c| &c.name)
                ),
            })
            .collect()
    }
    pub fn rename(&mut self, index: usize, name: String) -> Result<(), Error> {
        if !bounded(&name, 256) {
            return Err(Reason::InvalidName.into());
        }
        let step = self
            .workflow
            .steps
            .get_mut(index)
            .ok_or(Error::StepNotFound)?;
        match step {
            Step::Visit(url) => {
                *step = Step::Open {
                    url: url.clone(),
                    name,
                }
            }
            Step::Read(at) => {
                self.workflow
                    .collects
                    .iter_mut()
                    .find(|c| c.at == *at)
                    .ok_or(Error::CollectionNotFound)?
                    .name = name
            }
            Step::Action { description, .. }
            | Step::Instruction(description)
            | Step::Ask {
                name: description, ..
            }
            | Step::Open {
                name: description, ..
            } => *description = name,
        }
        Ok(())
    }
    pub fn reorder(&mut self, from: usize, to: usize) -> Result<(), Error> {
        let steps = &mut self.workflow.steps;
        if from.max(to) >= steps.len() {
            return Err(Error::StepNotFound);
        }
        let step = steps.remove(from);
        steps.insert(to, step);
        Ok(())
    }
    pub fn remove(&mut self, index: usize) -> Result<(), Error> {
        if index >= self.workflow.steps.len() {
            return Err(Error::StepNotFound);
        }
        if let Step::Read(at) = self.workflow.steps.remove(index)
            && !self.workflow.steps.contains(&Step::Read(at.clone()))
        {
            self.workflow.collects.retain(|c| c.at != at);
            self.captures.retain(|_, g| g.at != at);
        }
        Ok(())
    }
    pub fn repoint(&mut self, id: ResourceId, grab: Grab) -> Result<(), Error> {
        if grab.profile != self.profile {
            return Err(Reason::ProfileMismatch.into());
        }
        if self
            .workflow
            .collects
            .iter()
            .any(|c| c.id != id && c.at == grab.at)
        {
            return Err(Reason::DuplicatePiece.into());
        }
        let c = self
            .workflow
            .collects
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::CollectionNotFound)?;
        for step in &mut self.workflow.steps {
            if let Step::Read(at) = step
                && at == &c.at
            {
                *at = grab.at.clone();
            }
        }
        c.at = grab.at.clone();
        self.captures.insert(id, grab);
        Ok(())
    }

    pub fn collect(&mut self, name: String, grab: Grab) -> Result<ResourceId, Error> {
        if grab.profile != self.profile {
            return Err(Reason::ProfileMismatch.into());
        }
        if !bounded(&name, 256) {
            return Err(Reason::InvalidName.into());
        }
        if self.workflow.collects.len() >= 64 {
            return Err(Reason::PieceLimit.into());
        }
        let id = ResourceId::generate();
        let at = grab.at.clone();
        if self.workflow.collects.iter().any(|c| c.at == at) {
            return Err(Reason::DuplicatePiece.into());
        }
        self.push(Step::Read(at.clone()))?;
        self.workflow.collects.push(Collection { id, name, at });
        self.captures.insert(id, grab);
        Ok(id)
    }
}

/// A recording observes only explicitly added documents. The host polls after
/// commits and while recording. A different document needs fresh admission.
pub struct Recording {
    browser: Browser,
    chosen: HashMap<ItemId, Document>,
    history: HashMap<ItemId, Vec<String>>,
    origins: Vec<(ItemId, usize)>,
    session: String,
    draft: Draft,
}
impl Recording {
    pub fn new(browser: Browser, name: String, command: String) -> Self {
        let draft = Draft::new(browser.profile(), name, command);
        Self {
            session: draft.workflow.id.to_string(),
            draft,
            browser,
            chosen: HashMap::new(),
            history: HashMap::new(),
            origins: Vec::new(),
        }
    }
    fn mark_steps(&mut self, tab: ItemId) {
        self.origins.resize(
            self.draft.workflow.steps.len(),
            (tab, self.history[&tab].len()),
        );
    }
    async fn start(&self, d: &Document) -> Result<(), Error> {
        let session = self.session.clone();
        if matches!(
            self.browser.request(d, Request::Record { session }).await?,
            Reply::Ready
        ) {
            Ok(())
        } else {
            Err(Reason::InvalidReply.into())
        }
    }
    pub async fn choose(&mut self, tab: ItemId) -> Result<(), Error> {
        if !self.chosen.contains_key(&tab) && self.chosen.len() >= 16 {
            return Err(Error::Capacity);
        }
        let d = self
            .browser
            .chosen(tab)
            .await
            .map_err(|e| e.at(self.draft.workflow.steps.len()))?;
        if self.chosen.get(&tab) == Some(&d) {
            return self.poll(tab).await;
        }
        if self.draft.workflow.steps.len() >= 128
            || self.history.get(&tab).is_some_and(|h| h.len() >= 128)
        {
            return Err(Error::Capacity);
        }
        self.start(&d).await?;
        self.draft.push(Step::Visit(address(&d.url)?))?;
        self.history.entry(tab).or_default().push(d.url.clone());
        self.mark_steps(tab);
        self.chosen.insert(tab, d);
        Ok(())
    }
    pub fn sentences(&self) -> Vec<String> {
        self.draft.sentences()
    }
    pub async fn pause(&mut self, tab: ItemId) -> Result<(), Error> {
        self.poll(tab).await?;
        let d = self.chosen.get(&tab).ok_or(Reason::DocumentUnavailable)?;
        if !matches!(
            self.browser
                .request(
                    d,
                    Request::Stop {
                        session: self.session.clone()
                    }
                )
                .await?,
            Reply::Ready
        ) {
            return Err(Reason::RecordingEnded.into());
        }
        self.chosen.remove(&tab);
        Ok(())
    }
    pub async fn pick_review(
        &mut self,
        tab: ItemId,
        name: String,
        picker: Picker,
    ) -> Result<ResourceId, Error> {
        self.poll(tab).await?;
        let d = self.chosen.get(&tab).ok_or(Reason::DocumentUnavailable)?;
        let grab = self.browser.pick_review(d, picker).await?;
        let id = self.draft.collect(name, grab)?;
        self.mark_steps(tab);
        Ok(id)
    }
    pub async fn poll(&mut self, tab: ItemId) -> Result<(), Error> {
        let d = self.chosen.get(&tab).ok_or(Reason::DocumentUnavailable)?;
        let session = self.session.clone();
        let Reply::Events { events } = self.browser.request(d, Request::Drain { session }).await?
        else {
            return Err(Reason::InvalidReply.into());
        };
        let result = self.draft.events(&d.url, events);
        self.mark_steps(tab);
        result
    }
    /// Only discard the detour in this tab, including any pieces picked there.
    pub async fn back(&mut self, tab: ItemId) -> Result<(), Error> {
        let d = self
            .browser
            .chosen(tab)
            .await
            .map_err(|e| e.at(self.draft.workflow.steps.len()))?;
        let history = self.history.get(&tab).ok_or(Error::HistoryUnavailable)?;
        let (_, prior) = history.split_last().ok_or(Error::HistoryUnavailable)?;
        let depth = prior
            .iter()
            .rposition(|url| url == &d.url)
            .ok_or(Error::HistoryUnavailable)?
            + 1;
        self.start(&d).await?;
        for i in (0..self.origins.len()).rev() {
            let (owner, level) = self.origins[i];
            if owner == tab && level > depth {
                self.draft.remove(i)?;
                self.origins.remove(i);
            }
        }
        self.history
            .get_mut(&tab)
            .ok_or(Error::HistoryUnavailable)?
            .truncate(depth);
        self.chosen.insert(tab, d);
        Ok(())
    }
    pub async fn point(
        &mut self,
        tab: ItemId,
        x: u16,
        y: u16,
        name: String,
    ) -> Result<ResourceId, Error> {
        self.point_with(tab, x, y, name, Follow::Auto).await
    }
    pub async fn point_with(
        &mut self,
        tab: ItemId,
        x: u16,
        y: u16,
        name: String,
        follow: Follow,
    ) -> Result<ResourceId, Error> {
        self.poll(tab).await?;
        let d = self.chosen.get(&tab).ok_or(Reason::DocumentUnavailable)?;
        let reply = self
            .browser
            .request(d, Request::Point { x, y, follow })
            .await?;
        let grab = self.browser.grab(d, reply, None).await?;
        let id = self.draft.collect(name, grab)?;
        self.mark_steps(tab);
        Ok(id)
    }
    pub async fn pick(&mut self, tab: ItemId, name: String) -> Result<ResourceId, Error> {
        self.pick_with(tab, name, Follow::Auto).await
    }
    pub async fn pick_with(
        &mut self,
        tab: ItemId,
        name: String,
        follow: Follow,
    ) -> Result<ResourceId, Error> {
        self.poll(tab).await?;
        let d = self.chosen.get(&tab).ok_or(Reason::DocumentUnavailable)?;
        let grab = self.browser.pick_with(d, follow).await?;
        let id = self.draft.collect(name, grab)?;
        self.mark_steps(tab);
        Ok(id)
    }
    pub fn captured(&self, id: ResourceId) -> Option<&Grab> {
        self.draft.captures.get(&id)
    }
    pub async fn finish(mut self) -> Result<Draft, Error> {
        for id in self.chosen.keys().copied().collect::<Vec<_>>() {
            self.poll(id).await?;
        }
        if !self.draft.workflow.valid() {
            return Err(Error::InvalidWorkflow);
        }
        Ok(std::mem::replace(
            &mut self.draft,
            Draft::new(self.browser.profile(), String::new(), String::new()),
        ))
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        for d in self.chosen.values() {
            self.browser.engine.workflow_request(
                d.clone(),
                Request::Stop {
                    session: self.session.clone(),
                },
                |_| {},
            );
        }
    }
}

impl Browser {
    pub async fn pick(&self, d: &Document) -> Result<Grab, Error> {
        self.pick_with(d, Follow::Auto).await
    }
    pub async fn pick_with(&self, d: &Document, follow: Follow) -> Result<Grab, Error> {
        address(&d.url)?;
        struct Cancel<'a>(&'a Browser, &'a Document);
        impl Drop for Cancel<'_> {
            fn drop(&mut self) {
                self.0
                    .engine
                    .workflow_request(self.1.clone(), Request::Cancel, |_| {});
            }
        }
        let _cancel = Cancel(self, d);
        if !matches!(self.request(d, Request::Pick).await?, Reply::Ready) {
            return Err(Reason::InvalidReply.into());
        }
        for _ in 0..1200 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let reply = self.request(d, Request::Poll { follow }).await?;
            if !matches!(reply, Reply::Pending) {
                return self.grab(d, reply, None).await;
            }
        }
        Err(Reason::Timeout.into())
    }
}

pub enum PickChange {
    Larger,
    Smaller,
    Follow(Follow),
    Keep,
}
pub struct Preview {
    pub at: [f32; 4],
    pub text: String,
    pub list: Option<u8>,
    pub follow: Follow,
}
pub struct Picker {
    pub ready: tokio::sync::oneshot::Sender<()>,
    pub previews: tokio::sync::mpsc::Sender<Preview>,
    pub changes: tokio::sync::mpsc::Receiver<PickChange>,
}

impl Browser {
    pub async fn pick_review(&self, d: &Document, mut picker: Picker) -> Result<Grab, Error> {
        address(&d.url)?;
        struct Cancel<'a>(&'a Browser, &'a Document);
        impl Drop for Cancel<'_> {
            fn drop(&mut self) {
                self.0
                    .engine
                    .workflow_request(self.1.clone(), Request::Cancel, |_| {});
            }
        }
        let _cancel = Cancel(self, d);
        if !matches!(self.request(d, Request::Pick).await?, Reply::Ready) {
            return Err(Reason::InvalidReply.into());
        }
        picker.ready.send(()).map_err(|_| Reason::Cancelled)?;
        let mut level = 0u8;
        let mut follow = Follow::Auto;
        let review = async {
            loop {
                let (at, text, list) =
                    match self.request(d, Request::Inspect { level, follow }).await? {
                        Reply::Pending => {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        }
                        Reply::Preview { at, text, list }
                            if at.iter().all(|v| (0.0..=1.0).contains(v))
                                && at[2] > 0.
                                && at[3] > 0.
                                && at[0] + at[2] <= 1.001
                                && at[1] + at[3] <= 1.001
                                && text.len() <= 1024
                                && list.is_none_or(|n| (1..=100).contains(&n)) =>
                        {
                            (at, text, list)
                        }
                        _ => return Err(Error::Refused(Reason::InvalidReply)),
                    };
                if list.is_none() {
                    follow = Follow::Auto
                }
                picker
                    .previews
                    .send(Preview {
                        at,
                        text,
                        list,
                        follow,
                    })
                    .await
                    .map_err(|_| Reason::Cancelled)?;
                match picker.changes.recv().await.ok_or(Reason::Cancelled)? {
                    PickChange::Larger => level = (level + 1).min(8),
                    PickChange::Smaller => level = level.saturating_sub(1),
                    PickChange::Follow(f) => follow = f,
                    PickChange::Keep => {
                        let reply = self.request(d, Request::Keep { level, follow }).await?;
                        return self.grab(d, reply, None).await;
                    }
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(120), review)
            .await
            .map_err(|_| Error::Refused(Reason::Timeout))?
    }
}
