use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use zephium_core::{
    ids::{ProfileId, ResourceId, SpaceId},
    inbox::*,
};
use zephium_ipc::control::{
    ControlConfirmV1, ControlPairAnswerV1, ControlPairKindV1, ControlPairV1, ControlPresetV1,
};

use crate::reply::{self, Replier, Reply};

use super::Refusal;

pub const CONTROL_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

const MAX_CONFIRMS: usize = 16;
const MAX_CLIENT_CONFIRMS: usize = 2;
const MAX_PAIRS: usize = 32;
const MAX_PAIR_DENIALS: usize = 3;
const MAX_PAIR_PEERS: usize = 128;
const PAIR_DENIAL_WINDOW: Duration = Duration::from_secs(600);

type Notice = Arc<dyn Fn(ProfileId) + Send + Sync>;
type Decision<T> = Result<T, Refusal>;

enum Prompt {
    Confirm {
        client: String,
        home: Option<(SpaceId, ResourceId)>,
        card: ControlConfirmV1,
        reply: Replier<Decision<()>>,
    },
    Pair {
        peer: String,
        card: ControlPairV1,
        reply: Replier<Decision<ControlPairAnswerV1>>,
    },
}

enum Answer {
    Confirm(bool),
    Pair(ControlPairAnswerV1),
}

struct Request {
    profile: ProfileId,
    generation: u64,
    deadline: Instant,
    created_ms: i64,
    prompt: Prompt,
}

impl Request {
    fn refuse(self, refusal: Refusal) {
        match self.prompt {
            Prompt::Confirm { reply, .. } => reply.send(Err(refusal)),
            Prompt::Pair { reply, .. } => reply.send(Err(refusal)),
        }
    }
}

#[derive(Default)]
struct Denials {
    recent: VecDeque<Instant>,
    blocked_until: Option<Instant>,
}

impl Denials {
    fn active(&mut self, now: Instant) -> bool {
        if let Some(until) = self.blocked_until {
            return now < until;
        }
        self.recent
            .retain(|at| now.duration_since(*at) < PAIR_DENIAL_WINDOW);
        !self.recent.is_empty()
    }

    fn record(&mut self, now: Instant) {
        self.recent.push_back(now);
        if self.recent.len() == MAX_PAIR_DENIALS {
            self.recent.clear();
            self.blocked_until = Some(now + PAIR_DENIAL_WINDOW);
        }
    }
}

struct State {
    requests: HashMap<String, Request>,
    denials: HashMap<String, Denials>,
    generation: u64,
    notify: Option<Notice>,
}

pub struct ControlNeeds {
    state: Mutex<State>,
}

struct Withdraw<'a> {
    owner: &'a ControlNeeds,
    id: String,
    generation: u64,
}

impl Drop for Withdraw<'_> {
    fn drop(&mut self) {
        let removed = {
            let mut state = self.owner.lock();
            if state
                .requests
                .get(&self.id)
                .is_none_or(|request| request.generation != self.generation)
            {
                return;
            }
            state.requests.remove(&self.id).zip(state.notify.clone())
        };
        if let Some((request, notify)) = removed {
            let profile = request.profile;
            request.refuse(Refusal::Unavailable);
            notify(profile);
        }
    }
}

impl ControlNeeds {
    pub fn new(notify: impl Fn(ProfileId) + Send + Sync + 'static) -> Self {
        Self {
            state: Mutex::new(State {
                requests: HashMap::new(),
                denials: HashMap::new(),
                generation: 0,
                notify: Some(Arc::new(move |profile| {
                    crate::system::coordinator::wake();
                    notify(profile);
                })),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn admit<T: Send + 'static>(
        &self,
        id: String,
        profile: ProfileId,
        now: Instant,
        with_reply: impl FnOnce(&mut State, Replier<Decision<T>>) -> Decision<Prompt>,
    ) -> Decision<impl Future<Output = Decision<T>> + '_> {
        self.expire(now);
        let (notify, wait, withdraw) = {
            let mut state = self.lock();
            let notify = state.notify.clone().ok_or(Refusal::Unavailable)?;
            if !valid_id(&id) || state.requests.contains_key(&id) {
                return Err(Refusal::Invalid);
            }
            let generation = state.generation.checked_add(1).ok_or(Refusal::Busy)?;
            let (reply, wait) = reply::channel();
            let prompt = with_reply(&mut state, reply)?;
            state.generation = generation;
            state.requests.insert(
                id.clone(),
                Request {
                    profile,
                    generation,
                    deadline: now + CONTROL_REQUEST_TIMEOUT,
                    created_ms: crate::system::now(),
                    prompt,
                },
            );
            (
                notify,
                wait,
                Withdraw {
                    owner: self,
                    id,
                    generation,
                },
            )
        };
        notify(profile);
        Ok(wait_for(wait, withdraw))
    }

    pub fn confirm(
        &self,
        profile: ProfileId,
        client: String,
        card: ControlConfirmV1,
    ) -> Decision<impl Future<Output = Decision<()>> + '_> {
        self.confirm_for_task(profile, client, card, None)
    }

    pub fn confirm_for_task(
        &self,
        profile: ProfileId,
        client: String,
        card: ControlConfirmV1,
        home: Option<(SpaceId, ResourceId)>,
    ) -> Decision<impl Future<Output = Decision<()>> + '_> {
        if !valid_id(&client)
            || !valid_text(&card.client_label, 82)
            || !valid_text(&card.action_label, 80)
            || !valid_text(&card.detail, 512)
            || !valid_text(&card.created_at, 40)
        {
            return Err(Refusal::Invalid);
        }
        self.admit(
            card.id.clone(),
            profile,
            Instant::now(),
            move |state, reply| {
                let mut all = 0;
                let mut own = 0;
                for request in state.requests.values() {
                    if let Prompt::Confirm {
                        client: existing, ..
                    } = &request.prompt
                    {
                        all += 1;
                        own += usize::from(*existing == client);
                    }
                }
                if all >= MAX_CONFIRMS || own >= MAX_CLIENT_CONFIRMS {
                    return Err(Refusal::Busy);
                }
                Ok(Prompt::Confirm {
                    home,
                    client,
                    card,
                    reply,
                })
            },
        )
    }

    pub fn pair(
        &self,
        profile: ProfileId,
        peer: String,
        card: ControlPairV1,
    ) -> Decision<impl Future<Output = Decision<ControlPairAnswerV1>> + '_> {
        self.pair_at(profile, peer, card, Instant::now())
    }

    fn pair_at(
        &self,
        profile: ProfileId,
        peer: String,
        mut card: ControlPairV1,
        now: Instant,
    ) -> Decision<impl Future<Output = Decision<ControlPairAnswerV1>> + '_> {
        if !valid_text(&peer, 160)
            || !valid_text(&card.name, 40)
            || card
                .parent_process
                .as_ref()
                .is_some_and(|name| !valid_text(name, 80))
        {
            return Err(Refusal::Invalid);
        }
        card.presets = match card.kind {
            ControlPairKindV1::Cli => vec![ControlPresetV1::CommandLine],
            ControlPairKindV1::Mcp => vec![ControlPresetV1::Read, ControlPresetV1::ReadAndChange],
        };
        self.admit(card.id.clone(), profile, now, move |state, reply| {
            state.denials.retain(|_, denial| denial.active(now));
            if state
                .denials
                .get(&peer)
                .is_some_and(|denial| denial.blocked_until.is_some())
            {
                return Err(Refusal::Unauthorized);
            }
            let mut pending = 0;
            let mut reserved = state.denials.len();
            for request in state.requests.values() {
                if let Prompt::Pair { peer: existing, .. } = &request.prompt {
                    if *existing == peer {
                        return Err(Refusal::Busy);
                    }
                    pending += 1;
                    reserved += usize::from(!state.denials.contains_key(existing));
                }
            }
            if pending >= MAX_PAIRS
                || (reserved >= MAX_PAIR_PEERS && !state.denials.contains_key(&peer))
            {
                return Err(Refusal::Busy);
            }
            Ok(Prompt::Pair { peer, card, reply })
        })
    }

    pub fn snapshot(&self, profile: ProfileId) -> (Vec<ControlConfirmV1>, Vec<ControlPairV1>) {
        self.expire(Instant::now());
        let state = self.lock();
        let mut confirms = Vec::new();
        let mut pairs = Vec::new();
        for request in state
            .requests
            .values()
            .filter(|request| request.profile == profile)
        {
            match &request.prompt {
                Prompt::Confirm { card, .. } => confirms.push(card.clone()),
                Prompt::Pair { card, .. } => pairs.push(card.clone()),
            }
        }
        confirms.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        pairs.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        (confirms, pairs)
    }

    pub fn inbox(&self, profile: ProfileId) -> Vec<InboxItem> {
        use crate::system::inbox::option;
        self.expire(Instant::now());
        self.lock()
            .requests
            .iter()
            .filter(|(_, r)| r.profile == profile)
            .map(|(id, r)| {
                let mut options = Vec::new();
                let (client, title, detail, home, danger) = match &r.prompt {
                    Prompt::Confirm {
                        client, card, home, ..
                    } => {
                        options.push(option(
                            "confirm",
                            OptionLabel::Confirm,
                            if card.danger {
                                Tone::Danger
                            } else {
                                Tone::Primary
                            },
                            AnswerClass::Affirm,
                            InboxEffect::ControlConfirm {
                                id: id.clone(),
                                allow: true,
                            },
                        ));
                        options.push(option(
                            "deny",
                            OptionLabel::Deny,
                            Tone::Neutral,
                            AnswerClass::Negate,
                            InboxEffect::ControlConfirm {
                                id: id.clone(),
                                allow: false,
                            },
                        ));
                        (
                            client.clone(),
                            card.action_label.clone(),
                            card.detail.clone(),
                            *home,
                            card.danger,
                        )
                    }
                    Prompt::Pair { card, .. } => {
                        for preset in &card.presets {
                            let (name, preset) = match preset {
                                ControlPresetV1::CommandLine => {
                                    ("Command line", PairPreset::CommandLine)
                                }
                                ControlPresetV1::Read => ("Read", PairPreset::Read),
                                ControlPresetV1::ReadAndChange => {
                                    ("Read and change", PairPreset::ReadAndChange)
                                }
                            };
                            options.push(option(
                                name,
                                OptionLabel::Text(name.into()),
                                Tone::Neutral,
                                AnswerClass::Neutral,
                                InboxEffect::ControlPair {
                                    id: id.clone(),
                                    answer: PairAnswer::Allow {
                                        preset,
                                        browser_access: false,
                                        ask_start_stop: preset != PairPreset::CommandLine,
                                    },
                                },
                            ));
                        }
                        options.push(option(
                            "deny",
                            OptionLabel::Deny,
                            Tone::Neutral,
                            AnswerClass::Negate,
                            InboxEffect::ControlPair {
                                id: id.clone(),
                                answer: PairAnswer::Deny,
                            },
                        ));
                        (
                            card.name.clone(),
                            card.name.clone(),
                            card.parent_process.clone().unwrap_or_default(),
                            None,
                            false,
                        )
                    }
                };
                let expiry = r.created_ms + CONTROL_REQUEST_TIMEOUT.as_millis() as i64;
                InboxItem {
                    id: InboxId::Live(format!("control:{id}")),
                    generation: r.generation.to_string(),
                    body: InboxDraft {
                        reason: None,
                        kind: InboxKind::NeedsYou,
                        source: InboxSource::Control {
                            client: client.clone(),
                        },
                        area: home.map(|h| h.0),
                        area_name: None,
                        task: home.map(|h| h.1),
                        task_title: None,
                        title,
                        detail,
                        untrusted: true,
                        danger,
                        recommendation: recommend(
                            RecommendationBasis::ControlConfirm { danger },
                            &options,
                            "",
                        ),
                        options,
                        group: Some(GroupKey::Client { client }),
                        created_at: r.created_ms,
                        expires_at: Some(expiry),
                    },
                }
            })
            .collect()
    }

    pub fn answer_inbox(
        &self,
        profile: ProfileId,
        generation: &str,
        effect: &InboxEffect,
    ) -> Decision<()> {
        let generation = generation.parse().map_err(|_| Refusal::Invalid)?;
        let (id, answer) = match effect {
            InboxEffect::ControlConfirm { id, allow } => (id, Answer::Confirm(*allow)),
            InboxEffect::ControlPair { id, answer } => (
                id,
                Answer::Pair(match answer {
                    PairAnswer::Deny => ControlPairAnswerV1::Deny,
                    PairAnswer::Allow {
                        preset,
                        browser_access,
                        ask_start_stop,
                    } => ControlPairAnswerV1::Allow {
                        preset: match preset {
                            PairPreset::CommandLine => ControlPresetV1::CommandLine,
                            PairPreset::Read => ControlPresetV1::Read,
                            PairPreset::ReadAndChange => ControlPresetV1::ReadAndChange,
                        },
                        browser_access: *browser_access,
                        ask_start_stop: *ask_start_stop,
                    },
                }),
            ),
            _ => return Err(Refusal::Invalid),
        };
        self.answer_generation(profile, id, answer, Instant::now(), Some(generation))
    }

    pub fn answer_confirm(&self, profile: ProfileId, id: &str, allow: bool) -> Decision<()> {
        self.answer(profile, id, Answer::Confirm(allow), Instant::now())
    }

    pub fn answer_pair(
        &self,
        profile: ProfileId,
        id: &str,
        answer: ControlPairAnswerV1,
    ) -> Decision<()> {
        self.answer(profile, id, Answer::Pair(answer), Instant::now())
    }

    fn answer(&self, profile: ProfileId, id: &str, answer: Answer, now: Instant) -> Decision<()> {
        self.answer_generation(profile, id, answer, now, None)
    }

    fn answer_generation(
        &self,
        profile: ProfileId,
        id: &str,
        answer: Answer,
        now: Instant,
        generation: Option<u64>,
    ) -> Decision<()> {
        if !valid_id(id) {
            return Err(Refusal::Invalid);
        }
        let (request, notify, now) = {
            let mut state = self.lock();
            let now = now.max(Instant::now());
            let notify = state.notify.clone().ok_or(Refusal::Unavailable)?;
            let request = state
                .requests
                .get(id)
                .filter(|request| request.profile == profile)
                .ok_or(Refusal::NotFound)?;
            if generation.is_some_and(|g| g != request.generation) {
                return Err(Refusal::Conflict);
            }
            match (&request.prompt, &answer) {
                (Prompt::Confirm { .. }, Answer::Confirm(_)) => {}
                (Prompt::Pair { card, .. }, Answer::Pair(answer)) => validate_answer(card, answer)?,
                _ => return Err(Refusal::NotFound),
            }

            let request = state.requests.remove(id).ok_or(Refusal::NotFound)?;
            match (&request.prompt, &answer) {
                (Prompt::Pair { peer, .. }, Answer::Pair(ControlPairAnswerV1::Deny))
                    if now < request.deadline =>
                {
                    let denial = state.denials.entry(peer.clone()).or_default();
                    denial.active(now);
                    denial.record(now);
                }
                _ => {}
            }
            (request, notify, now)
        };
        let result = if now >= request.deadline {
            request.refuse(Refusal::ConfirmTimeout);
            Err(Refusal::ConfirmTimeout)
        } else {
            match (request.prompt, answer) {
                (Prompt::Confirm { reply, .. }, Answer::Confirm(allow)) => {
                    reply.send(if allow {
                        Ok(())
                    } else {
                        Err(Refusal::ConfirmDeclined)
                    });
                }
                (Prompt::Pair { reply, .. }, Answer::Pair(answer)) => {
                    reply.send(if matches!(answer, ControlPairAnswerV1::Deny) {
                        Err(Refusal::ConfirmDeclined)
                    } else {
                        Ok(answer)
                    });
                }
                _ => return Err(Refusal::NotFound),
            }
            Ok(())
        };
        notify(profile);
        result
    }

    pub fn expire(&self, now: Instant) {
        let (expired, notify) = {
            let mut state = self.lock();
            let Some(notify) = state.notify.clone() else {
                return;
            };
            let expired = state
                .requests
                .extract_if(|_, request| now >= request.deadline)
                .map(|(_, request)| request)
                .collect::<Vec<_>>();
            (expired, notify)
        };
        for request in expired {
            let profile = request.profile;
            request.refuse(Refusal::ConfirmTimeout);
            notify(profile);
        }
    }

    pub fn shutdown(&self) {
        let (requests, notify) = {
            let mut state = self.lock();
            state.denials.clear();
            (std::mem::take(&mut state.requests), state.notify.take())
        };
        if let Some(notify) = notify {
            for request in requests.into_values() {
                let profile = request.profile;
                request.refuse(Refusal::Unavailable);
                notify(profile);
            }
        }
    }
}

async fn wait_for<T>(wait: Reply<Decision<T>>, _withdraw: Withdraw<'_>) -> Decision<T> {
    wait.await.unwrap_or(Err(Refusal::Unavailable))
}

fn validate_answer(card: &ControlPairV1, answer: &ControlPairAnswerV1) -> Decision<()> {
    if let ControlPairAnswerV1::Allow {
        preset,
        browser_access,
        ask_start_stop,
    } = answer
    {
        if !card.presets.contains(preset)
            || (*preset == ControlPresetV1::CommandLine && (*browser_access || *ask_start_stop))
        {
            return Err(Refusal::Invalid);
        }
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    id.len() == 26
        && id.as_bytes()[0] <= b'7'
        && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'A'..=b'H' | b'J'..=b'K' | b'M'..=b'N' | b'P'..=b'T' | b'V'..=b'Z'))
}

fn valid_text(value: &str, max: usize) -> bool {
    value.len() <= max * 4
        && !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reply::block_on;

    fn profile() -> ProfileId {
        ProfileId::from(1)
    }

    fn id(number: usize) -> String {
        format!("{number:026}")
    }

    fn confirm(number: usize) -> ControlConfirmV1 {
        ControlConfirmV1 {
            id: id(number),
            client_label: "Command line".into(),
            action_label: "Close tab".into(),
            detail: "Inbox on example.test".into(),
            danger: true,
            created_at: "2026-11-29T10:00:00Z".into(),
        }
    }

    fn pair(number: usize, kind: ControlPairKindV1) -> ControlPairV1 {
        ControlPairV1 {
            id: id(number),
            kind,
            name: "Example".into(),
            parent_process: None,
            presets: Vec::new(),
        }
    }

    #[test]
    fn confirm_is_profile_scoped_and_settles_only_once() {
        let notifications = Arc::new(Mutex::new(Vec::new()));
        let copied = notifications.clone();
        let needs = ControlNeeds::new(move |profile| copied.lock().unwrap().push(profile));
        let first = needs.confirm(profile(), id(10), confirm(1)).unwrap();
        let second = needs.confirm(profile(), id(10), confirm(2)).unwrap();

        let other = ProfileId::from(2);
        assert_eq!(needs.snapshot(other), (Vec::new(), Vec::new()));
        assert_eq!(
            needs.answer_confirm(other, &id(1), true),
            Err(Refusal::NotFound)
        );
        assert_eq!(
            needs.answer_pair(profile(), &id(1), ControlPairAnswerV1::Deny),
            Err(Refusal::NotFound)
        );
        assert_eq!(needs.answer_confirm(profile(), &id(1), true), Ok(()));
        assert_eq!(block_on(first), Ok(()));
        assert_eq!(
            needs.answer_confirm(profile(), &id(1), true),
            Err(Refusal::NotFound)
        );
        assert_eq!(needs.answer_confirm(profile(), &id(2), false), Ok(()));
        assert_eq!(block_on(second), Err(Refusal::ConfirmDeclined));
        assert_eq!(*notifications.lock().unwrap(), vec![profile(); 4]);
    }

    #[test]
    fn reused_confirmation_id_rejects_old_inbox_generation() {
        let needs = ControlNeeds::new(|_| {});
        let wait = needs.confirm(profile(), id(10), confirm(1)).unwrap();
        let old = needs.inbox(profile()).pop().unwrap();
        drop(wait);
        let home = (SpaceId::from(3), ResourceId::from(4));
        let wait = needs
            .confirm_for_task(profile(), id(10), confirm(1), Some(home))
            .unwrap();
        let replacement = needs.inbox(profile()).pop().unwrap();
        assert_ne!(old.generation, replacement.generation);
        assert_eq!(
            (replacement.area, replacement.task),
            (Some(home.0), Some(home.1))
        );
        assert_eq!(
            needs.answer_inbox(profile(), &old.generation, &old.options[0].effect),
            Err(Refusal::Conflict)
        );
        assert_eq!(
            needs.answer_inbox(profile(), "bad", &replacement.options[0].effect),
            Err(Refusal::Invalid)
        );
        assert_eq!(
            needs.answer_inbox(
                profile(),
                &replacement.generation,
                &replacement.options[0].effect
            ),
            Ok(())
        );
        assert_eq!(block_on(wait), Ok(()));
    }

    #[test]
    fn confirm_caps_disconnect_expiry_and_shutdown() {
        let needs = ControlNeeds::new(|_| {});
        let mut waiting = (0..MAX_CONFIRMS)
            .map(|n| needs.confirm(profile(), id(n / 2), confirm(n)).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(needs.snapshot(profile()).0.len(), MAX_CONFIRMS);
        assert!(matches!(
            needs.confirm(profile(), id(100), confirm(100)),
            Err(Refusal::Busy)
        ));

        drop(waiting.pop());
        assert_eq!(needs.snapshot(profile()).0.len(), MAX_CONFIRMS - 1);
        assert!(matches!(
            needs.confirm(profile(), id(0), confirm(100)),
            Err(Refusal::Busy)
        ));
        let reused = needs.confirm(profile(), id(100), confirm(15)).unwrap();
        assert_eq!(needs.snapshot(profile()).0.len(), MAX_CONFIRMS);
        needs.expire(Instant::now() + CONTROL_REQUEST_TIMEOUT);
        assert_eq!(block_on(reused), Err(Refusal::ConfirmTimeout));
        assert_eq!(
            block_on(waiting.pop().unwrap()),
            Err(Refusal::ConfirmTimeout)
        );
        assert!(needs.snapshot(profile()).0.is_empty());

        let remaining = needs.confirm(profile(), id(100), confirm(100)).unwrap();
        needs.shutdown();
        assert_eq!(block_on(remaining), Err(Refusal::Unavailable));
        assert!(matches!(
            needs.confirm(profile(), id(100), confirm(100)),
            Err(Refusal::Unavailable)
        ));
    }

    #[test]
    fn malformed_pairing_does_not_admit_or_narrow_a_valid_pending_request() {
        let needs = ControlNeeds::new(|_| {});
        let mut invalid = pair(1, ControlPairKindV1::Cli);
        invalid.name = "x".repeat(41);
        assert!(matches!(
            needs.pair(profile(), "peer".into(), invalid),
            Err(Refusal::Invalid)
        ));
        let waiting = needs
            .pair(profile(), "peer".into(), pair(1, ControlPairKindV1::Cli))
            .unwrap();
        assert!(matches!(
            needs.pair(profile(), "peer".into(), pair(2, ControlPairKindV1::Mcp)),
            Err(Refusal::Busy)
        ));
        let invalid = ControlPairAnswerV1::Allow {
            preset: ControlPresetV1::CommandLine,
            browser_access: true,
            ask_start_stop: false,
        };
        assert_eq!(
            needs.answer_pair(profile(), &id(1), invalid),
            Err(Refusal::Invalid)
        );
        let allowed = ControlPairAnswerV1::Allow {
            preset: ControlPresetV1::CommandLine,
            browser_access: false,
            ask_start_stop: false,
        };
        assert_eq!(
            needs.snapshot(profile()).1[0].presets,
            [ControlPresetV1::CommandLine]
        );
        assert_eq!(
            needs.answer_pair(profile(), &id(1), allowed.clone()),
            Ok(())
        );
        assert_eq!(block_on(waiting), Ok(allowed));
    }

    #[test]
    fn pairing_limits_one_per_peer_and_at_most_the_connection_cap() {
        let needs = ControlNeeds::new(|_| {});
        let pending = (0..MAX_PAIRS)
            .map(|n| {
                needs.pair(
                    profile(),
                    format!("peer {n}"),
                    pair(n, ControlPairKindV1::Mcp),
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(needs.snapshot(profile()).1.len(), MAX_PAIRS);
        assert!(matches!(
            needs.pair(
                profile(),
                "new peer".into(),
                pair(100, ControlPairKindV1::Mcp)
            ),
            Err(Refusal::Busy)
        ));
        drop(pending);
        assert!(needs.snapshot(profile()).1.is_empty());
    }

    #[test]
    fn three_denials_within_ten_minutes_suppress_retry_for_the_next_ten() {
        let needs = ControlNeeds::new(|_| {});
        let first = Instant::now();
        let deny_at = |n, now| {
            let waiting = needs
                .pair_at(
                    profile(),
                    "peer".into(),
                    pair(n, ControlPairKindV1::Mcp),
                    now,
                )
                .unwrap();
            assert_eq!(
                needs.answer(
                    profile(),
                    &id(n),
                    Answer::Pair(ControlPairAnswerV1::Deny),
                    now
                ),
                Ok(())
            );
            assert_eq!(block_on(waiting), Err(Refusal::ConfirmDeclined));
        };
        deny_at(1, first);
        deny_at(2, first + Duration::from_secs(500));
        deny_at(3, first + Duration::from_secs(601));
        let cutoff = first + Duration::from_secs(602);
        deny_at(4, cutoff);
        assert!(matches!(
            needs.pair_at(
                profile(),
                "peer".into(),
                pair(5, ControlPairKindV1::Mcp),
                cutoff
            ),
            Err(Refusal::Unauthorized)
        ));
        let waiting = needs
            .pair_at(
                profile(),
                "peer".into(),
                pair(5, ControlPairKindV1::Mcp),
                cutoff + PAIR_DENIAL_WINDOW,
            )
            .unwrap();
        let allowed = ControlPairAnswerV1::Allow {
            preset: ControlPresetV1::ReadAndChange,
            browser_access: true,
            ask_start_stop: true,
        };
        let late = cutoff + PAIR_DENIAL_WINDOW + CONTROL_REQUEST_TIMEOUT;
        assert_eq!(
            needs.answer(profile(), &id(5), Answer::Pair(allowed), late),
            Err(Refusal::ConfirmTimeout)
        );
        assert_eq!(block_on(waiting), Err(Refusal::ConfirmTimeout));
    }
}
