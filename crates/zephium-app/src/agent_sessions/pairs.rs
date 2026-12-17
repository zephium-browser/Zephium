use super::*;

const DEFAULT_PAIR: &str = "00000000000000000000000001";
const INSTRUCTION: &str = "End with one line: VERDICT: approve or VERDICT: changes";

pub(super) struct Pair {
    builder: String,
    reviewer: String,
    prompt: String,
    round: u8,
    limit: u8,
    paused: bool,
    reviewing: bool,
    reason: Option<String>,
    held: Option<(String, Signal)>,
}
pub(super) enum Signal {
    Pause,
    Completed { message: String, diff: String },
}
#[derive(Debug, PartialEq)]
enum Step {
    Send(String, String),
    End,
    Pause(&'static str),
    Wait,
}
#[derive(PartialEq)]
pub(super) enum RoundStep {
    Review,
    Return,
    End,
    Limit,
    Wait,
}

pub(super) fn round_step(
    builder: bool,
    reviewing: bool,
    approved: bool,
    round: u8,
    limit: u8,
) -> RoundStep {
    match (builder, reviewing) {
        (true, false) => RoundStep::Review,
        (false, true) if approved => RoundStep::End,
        (false, true) if round < limit => RoundStep::Return,
        (false, true) => RoundStep::Limit,
        _ => RoundStep::Wait,
    }
}

impl Pair {
    pub(super) fn progress(&self) -> AgentPairProgressV1 {
        AgentPairProgressV1 {
            round: self.round,
            limit: self.limit,
        }
    }
    fn step(&mut self, id: &str, message: &str, diff: &str) -> Step {
        if self.paused {
            return Step::Wait;
        }
        let verdict = message.trim_end().lines().next_back();
        if self.reviewing
            && id == self.reviewer
            && !matches!(verdict, Some("VERDICT: approve" | "VERDICT: changes"))
        {
            return Step::Pause("Reviewer gave no verdict");
        }
        match round_step(
            id == self.builder,
            self.reviewing,
            verdict == Some("VERDICT: approve"),
            self.round,
            self.limit,
        ) {
            RoundStep::Review if !diff.trim().is_empty() => {
                self.reviewing = true;
                Step::Send(
                    self.reviewer.clone(),
                    format!(
                        "{}\n{INSTRUCTION}\n\n{diff}\n\n{}",
                        self.prompt,
                        clipped(message, 160 * 1024)
                    ),
                )
            }
            RoundStep::End if id == self.reviewer => Step::End,
            RoundStep::Limit if id == self.reviewer => Step::Pause("Round limit reached"),
            RoundStep::Return if id == self.reviewer => {
                self.round += 1;
                self.reviewing = false;
                Step::Send(self.builder.clone(), message.into())
            }
            _ => Step::Wait,
        }
    }
}

impl AgentSessions {
    pub fn pairs(&self, owner: Scope) -> Result<Vec<AgentPairV1>> {
        let mut list = saved(self.store.agent_sessions(owner.profile, |d| d.pairs()))?;
        if !list.iter().any(|p| p.id == DEFAULT_PAIR) {
            let member = |provider| AgentPairMemberV1 {
                provider,
                model: None,
                effort: None,
            };
            list.insert(
                0,
                AgentPairV1 {
                    id: DEFAULT_PAIR.into(),
                    name: "Build + review".into(),
                    builder: member(ProviderSel::Codex),
                    reviewer: member(ProviderSel::Claude),
                    prompt: "Review the change for correctness and missing tests.".into(),
                    max_rounds: 3,
                },
            );
        }
        Ok(list)
    }
    pub fn save_pair(&self, owner: Scope, p: AgentPairV1) -> Result<()> {
        session_id(&p.id)?;
        if !(1..=6).contains(&p.max_rounds)
            || p.name.trim().is_empty()
            || p.name.len() > 256
            || p.prompt.len() > 16384
            || matches!(p.reviewer.provider, ProviderSel::Acp { .. })
        {
            return Err(R::Invalid);
        }
        saved(
            self.store
                .agent_sessions(owner.profile, move |d| d.save_pair(&p)),
        )
    }
    pub async fn start_pair(
        &self,
        owner: Scope,
        area: WorkAreaId,
        folder: PathBuf,
        template: &str,
        text: String,
    ) -> Result<Vec<String>> {
        let _gate = self.lifecycle.lock().await;
        if self.book().awake() > 3 {
            return Err(R::Full);
        }
        let p = self
            .pairs(owner)?
            .into_iter()
            .find(|p| p.id == template)
            .ok_or(R::NotFound)?;
        let title = short(text.lines().next().unwrap_or("Build + review"), 80);
        let start = |m: AgentPairMemberV1, mode: &str| Start {
            owner,
            area,
            folder: folder.clone(),
            provider: m.provider,
            launch: Launch::New { prompt: None },
            title: title.clone(),
            model: m.model,
            effort: m.effort,
            mode: mode.into(),
            confirm_full_access: false,
        };
        let reviewer_mode = match p.reviewer.provider {
            ProviderSel::Claude => "plan",
            ProviderSel::Codex => "read_only",
            _ => return Err(R::Invalid),
        };
        let pair = new_id();
        let reviewer = self
            .launch(
                start(p.reviewer, reviewer_mode),
                None,
                Some((pair.clone(), "reviewer")),
            )
            .await?;
        let builder = match self
            .launch(
                start(p.builder, "ask"),
                None,
                Some((pair.clone(), "builder")),
            )
            .await
        {
            Ok(id) => id,
            Err(e) => {
                self.host.stop(&session_id(&reviewer)?).await;
                return Err(e);
            }
        };
        self.book().pairs.insert(
            pair.clone(),
            Pair {
                builder: builder.clone(),
                reviewer: reviewer.clone(),
                prompt: p.prompt,
                round: 1,
                limit: p.max_rounds,
                paused: false,
                reviewing: false,
                reason: None,
                held: None,
            },
        );
        if let Err(e) = self.send_now(
            owner,
            &builder,
            TurnInput {
                text,
                ..Default::default()
            },
        ) {
            self.book().pairs.remove(&pair);
            self.host.stop(&session_id(&builder)?).await;
            self.host.stop(&session_id(&reviewer)?).await;
            return Err(e);
        }
        Ok(vec![builder, reviewer])
    }
    pub fn pause_pair(&self, owner: Scope, id: &str, pause: bool) -> Result<()> {
        let mut b = self.book();
        let key = b
            .live
            .get(id)
            .filter(|l| l.owner == owner)
            .and_then(|l| l.row.pair.clone())
            .unwrap_or_else(|| id.into());
        let pair = b.pairs.get(&key).ok_or(R::NotFound)?;
        let members = [pair.builder.clone(), pair.reviewer.clone()];
        for id in &members {
            let l = b
                .live
                .get(id)
                .filter(|l| l.owner == owner)
                .ok_or(R::NotFound)?;
            if !pause
                && (!l.needs.is_empty()
                    || b.confirms.values().any(|p| p.need.session == *id)
                    || !matches!(l.row.state, State::Ready { awake: true }))
            {
                return Err(R::Busy);
            }
        }
        let pair = b.pairs.get_mut(&key).ok_or(R::NotFound)?;
        if !pause
            && pair.round >= pair.limit
            && pair.reason.as_deref() == Some("Round limit reached")
        {
            return Err(R::Full);
        }
        pair.paused = pause;
        pair.reason = pause.then(|| "Pair paused".into());
        if !pause {
            if let Some((id, signal)) = pair.held.take() {
                self.pair_signal(&mut b, &key, &id, signal)?;
            }
        }
        for id in members {
            self.dirty(&mut b, owner, &id);
        }
        Ok(())
    }
    pub(super) fn pair_signal(
        &self,
        b: &mut Book,
        key: &str,
        id: &str,
        signal: Signal,
    ) -> Result<()> {
        let Some(pair) = b.pairs.get_mut(key) else {
            return Ok(());
        };
        if pair.paused && matches!(signal, Signal::Completed { .. }) {
            let expected = if pair.reviewing {
                &pair.reviewer
            } else {
                &pair.builder
            };
            if id == expected {
                pair.held = Some((id.into(), signal));
            }
            return Ok(());
        }
        let members = [pair.builder.clone(), pair.reviewer.clone()];
        let previous = (pair.round, pair.reviewing);
        let step = match &signal {
            Signal::Pause => Step::Pause("Pair paused"),
            Signal::Completed { message, diff } => pair.step(id, message, diff),
        };
        let reason = match step {
            Step::Send(to, text) => {
                if !b.live.get(&to).is_some_and(|l| {
                    matches!(l.row.state, State::Ready { awake: true }) && l.needs.is_empty()
                }) || session_id(&to)
                    .and_then(|sid| {
                        self.host
                            .send(
                                &sid,
                                TurnInput {
                                    text,
                                    ..Default::default()
                                },
                            )
                            .map_err(refusal)
                    })
                    .is_err()
                {
                    (pair.round, pair.reviewing) = previous;
                    pair.held = Some((id.into(), signal));
                    Some("Pair paused")
                } else {
                    None
                }
            }
            Step::End => {
                b.pairs.remove(key);
                for member in members {
                    if let Some(l) = b.live.get_mut(&member) {
                        l.row.pair = None;
                        l.row.pair_role = None;
                        l.row.attention = Some(AgentAttentionReasonV1::Finished);
                        l.line = "Ready for you".into();
                        self.save(l.owner, &l.row)?;
                        let owner = l.owner;
                        self.dirty(b, owner, &member);
                    }
                }
                return Ok(());
            }
            Step::Pause(reason) => Some(reason),
            Step::Wait => None,
        };
        if let Some(reason) = reason {
            pair.paused = true;
            pair.reason = Some(reason.into());
        }
        for member in members {
            if let Some(owner) = b.live.get(&member).map(|l| l.owner) {
                self.dirty(b, owner, &member);
            }
        }
        Ok(())
    }
    pub(super) fn pair_needs(&self, b: &Book, owner: Scope) -> Vec<AgentNeedV1> {
        b.pairs
            .iter()
            .filter_map(|(id, p)| {
                let reason = p.reason.as_ref()?;
                let l = b
                    .live
                    .get(&p.builder)
                    .or_else(|| b.live.get(&p.reviewer))
                    .filter(|l| l.owner == owner)?;
                Some(AgentNeedV1 {
                    session: l.row.id.clone(),
                    task: l.row.home_task.clone().unwrap_or_default(),
                    request: id.clone(),
                    kind: RequestKind::Permission {
                        summary: reason.clone(),
                    },
                    summary: reason.clone(),
                    options: vec![],
                    created_at: l.row.updated_at.clone(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> Pair {
        Pair {
            builder: "b".into(),
            reviewer: "r".into(),
            prompt: "Review".into(),
            round: 1,
            limit: 2,
            paused: false,
            reviewing: false,
            reason: None,
            held: None,
        }
    }
    #[test]
    fn sends_only_the_expected_members_completed_turn() {
        let mut p = pair();
        assert_eq!(p.step("b", "answer", ""), Step::Wait);
        assert!(
            matches!(p.step("b","answer","diff"),Step::Send(id,text) if id=="r" && text.contains("diff") && text.contains(INSTRUCTION))
        );
        assert_eq!(p.step("b", "VERDICT: approve", "x"), Step::Wait);
        assert_eq!(
            p.step("r", "VERDICT: changes", ""),
            Step::Send("b".into(), "VERDICT: changes".into())
        );
        p.step("b", "fixed", "new diff");
        assert_eq!(p.step("r", "review\nVERDICT: approve", ""), Step::End);
    }
    #[test]
    fn missing_verdict_round_limit_and_pause_stop_forwarding() {
        let mut p = pair();
        p.reviewing = true;
        assert_eq!(
            p.step("r", "VERDICT: approve\nmore", ""),
            Step::Pause("Reviewer gave no verdict")
        );
        p.round = 2;
        assert_eq!(
            p.step("r", "VERDICT: changes", ""),
            Step::Pause("Round limit reached")
        );
        p.paused = true;
        assert_eq!(p.step("r", "VERDICT: approve", ""), Step::Wait);
    }
}
