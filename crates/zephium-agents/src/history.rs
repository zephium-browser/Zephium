use crate::{bounds::*, *};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
#[derive(Clone, Default)]
pub(crate) struct HistoryBudget(Arc<Mutex<usize>>);
impl HistoryBudget {
    pub fn shared() -> Self {
        static SHARED: std::sync::OnceLock<HistoryBudget> = std::sync::OnceLock::new();
        SHARED.get_or_init(Self::default).clone()
    }
}
const RESIDENT: usize = HISTORY * 4;
#[derive(Default)]
struct OutputTail {
    bytes: VecDeque<u8>,
    trimmed: bool,
}
impl OutputTail {
    fn append(&mut self, s: &str) {
        let s = if s.len() >= TEXT - MARK.len() && s.ends_with(MARK) {
            self.trimmed = true;
            self.bytes.clear();
            &s[..s.len() - MARK.len()]
        } else {
            s
        };
        if self.bytes.len() + s.len() > TEXT {
            self.trimmed = true
        }
        let max = if self.trimmed {
            TEXT - MARK.len()
        } else {
            TEXT
        };
        if s.len() >= max {
            self.bytes.clear();
            self.bytes.extend(&s.as_bytes()[s.len() - max..]);
        } else {
            let drop = (self.bytes.len() + s.len()).saturating_sub(max);
            self.bytes.drain(..drop);
            self.bytes.extend(s.as_bytes())
        }
        while self.bytes.front().is_some_and(|b| b & 0xc0 == 0x80) {
            self.bytes.pop_front();
        }
    }
    fn text(&self) -> String {
        let mut bytes = Vec::with_capacity(self.bytes.len() + MARK.len());
        bytes.extend(&self.bytes);
        if self.trimmed {
            bytes.extend(MARK.as_bytes())
        }
        String::from_utf8(bytes).expect("UTF-8 command tail")
    }
}
struct Resident {
    item: Item,
    weight: usize,
    tail: OutputTail,
}
#[derive(Default)]
pub(crate) struct History {
    items: VecDeque<Resident>,
    seq: u64,
    budget: HistoryBudget,
    charged: usize,
}
impl History {
    pub fn is_new(&self) -> bool {
        self.seq == 0
    }
    pub fn after(seq: u64, budget: HistoryBudget) -> Self {
        Self {
            seq,
            budget,
            charged: 0,
            items: VecDeque::new(),
        }
    }
    pub fn evict(&mut self) {
        self.items = VecDeque::new();
        *self.budget.0.lock().expect("history budget") -= self.charged;
        self.charged = 0;
    }
    fn reserve(&mut self, id: &ItemId, growth: isize, insert: bool) -> Result<(), Failure> {
        let mut shared = self.budget.0.lock().expect("history budget");
        loop {
            let count = self.items.len() + usize::from(insert);
            let cap = self.items.capacity();
            let next = if count > cap {
                (cap * 2).clamp(4, ITEMS)
            } else {
                cap
            };
            let required =
                self.charged.saturating_add_signed(growth) + (next - cap) * size_of::<Resident>();
            let others = *shared - self.charged;
            if count <= ITEMS && required <= HISTORY && required <= RESIDENT - others {
                if next > cap {
                    self.items.reserve_exact(next - self.items.len())
                }
                self.charged = required;
                *shared = others + required;
                return Ok(());
            }
            let pos = self
                .items
                .iter()
                .position(|r| r.item.status != ItemStatus::Running && &r.item.id != id)
                .ok_or(Failure::Overloaded)?;
            let evicted = self.items.remove(pos).expect("retained item");
            self.charged -= evicted.weight;
            *shared -= evicted.weight;
        }
    }
    pub fn settle_user(
        &mut self,
        mut item: Item,
        revision: Option<(u64, u32)>,
    ) -> Result<Item, Failure> {
        if let Some((seq, rev)) = revision
            && !self.items.iter().any(|r| r.item.id == item.id)
        {
            item.seq = seq;
            item.rev = rev.saturating_add(1);
            return Ok(item);
        }
        self.upsert(item)
    }
    pub fn upsert(&mut self, mut item: Item) -> Result<Item, Failure> {
        let previous = self.items.iter().find(|r| r.item.id == item.id);
        let old_weight = previous.map_or(0, |r| r.weight);
        let insert = previous.is_none();
        if let Some(resident) = previous {
            let mut old = resident.snapshot();
            if let ItemBody::Tool {
                name,
                result,
                error,
                ..
            } = &item.body
                && name.is_empty()
            {
                match &mut old.body {
                    ItemBody::Command { output_tail, .. } => *output_tail = tail(result, TEXT),
                    ItemBody::Tool {
                        result: previous,
                        error: failed,
                        ..
                    } => {
                        if !result.is_empty() {
                            *previous = cap(result, TOOL_RESULT)
                        }
                        *failed = *error
                    }
                    _ => {}
                }
                item.body = old.body.clone();
            }
            match (&mut item.body, &old.body) {
                (ItemBody::Agent { markdown }, ItemBody::Agent { markdown: prev })
                    if markdown.is_empty() =>
                {
                    markdown.clone_from(prev)
                }
                (ItemBody::Reasoning { summary }, ItemBody::Reasoning { summary: prev })
                    if summary.is_empty() =>
                {
                    summary.clone_from(prev)
                }
                (
                    ItemBody::Command { output_tail, .. },
                    ItemBody::Command {
                        output_tail: prev, ..
                    },
                ) if output_tail.is_empty() => output_tail.clone_from(prev),
                _ => {}
            }
            if item.parent.is_none() {
                item.parent.clone_from(&old.parent);
            }
            item.rev = old.rev.saturating_add(1);
            item.seq = old.seq;
        } else {
            item.seq = self.seq.checked_add(1).ok_or(Failure::Overloaded)?;
            item.rev = 1;
        }
        let weight = weight_of(&item);
        match self.reserve(&item.id, weight as isize - old_weight as isize, insert) {
            Ok(()) => {
                let resident = Resident {
                    item: item.clone(),
                    weight,
                    tail: OutputTail::default(),
                };
                if insert {
                    self.items.push_back(resident)
                } else {
                    *self
                        .items
                        .iter_mut()
                        .find(|r| r.item.id == item.id)
                        .expect("retained item") = resident;
                }
            }
            Err(reason) if item.status == ItemStatus::Running => return Err(reason),
            Err(_) => {
                // A completed upsert can go straight to the archive when resident space is exhausted.
                if let Some(pos) = self.items.iter().position(|r| r.item.id == item.id) {
                    let old = self.items.remove(pos).expect("retained item");
                    self.charged -= old.weight;
                    *self.budget.0.lock().expect("history budget") -= old.weight;
                }
            }
        }
        self.seq = self.seq.max(item.seq);
        if item.status != ItemStatus::Running
            && let ItemBody::Command { output_tail, .. } = &mut item.body
        {
            *output_tail = tail(output_tail, COMMAND_PERSIST)
        }
        Ok(item)
    }
    pub fn delta(&mut self, id: &ItemId, append: &str) -> Result<bool, Failure> {
        let Some(resident) = self
            .items
            .iter_mut()
            .rev()
            .find(|r| &r.item.id == id && r.item.status == ItemStatus::Running)
        else {
            return Ok(false);
        };
        let command = matches!(resident.item.body, ItemBody::Command { .. });
        let Some(text) = resident.text_mut() else {
            return Ok(false);
        };
        if !command && text.ends_with(MARK) {
            return Ok(false);
        }
        let len = text.len();
        let old_text = text.capacity();
        let old_ring = resident.tail.bytes.capacity();
        let old = if command { old_ring } else { old_text };
        let needed = (len + resident.tail.bytes.len() + append.len()).min(TEXT);
        let next = if needed > old {
            needed.max((old * 2).clamp(8, TEXT))
        } else {
            old
        };
        let growth = next as isize - old as isize - if command { old_text as isize } else { 0 };
        let resident = if growth != 0 {
            self.reserve(id, growth, false)?;
            self.items
                .iter_mut()
                .rev()
                .find(|r| &r.item.id == id)
                .expect("reserved running item")
        } else {
            resident
        };
        resident.weight = resident.weight.saturating_add_signed(growth);
        resident.item.rev = resident.item.rev.saturating_add(1);
        if let ItemBody::Command { output_tail, .. } = &mut resident.item.body {
            let ring = &mut resident.tail;
            if next > old_ring {
                ring.bytes.reserve_exact(next - ring.bytes.len())
            }
            if !output_tail.is_empty() {
                ring.append(output_tail);
                *output_tail = String::new();
            }
            ring.append(append);
            return Ok(true);
        }
        let text = resident.text_mut().expect("text item");
        if next > old_text {
            text.reserve_exact(next - text.len())
        }
        if text.len() + append.len() <= TEXT {
            text.push_str(append)
        } else {
            text.truncate(text.floor_char_boundary(TEXT - MARK.len()).min(text.len()));
            text.push_str(
                &append[..append
                    .floor_char_boundary((TEXT - MARK.len() - text.len()).min(append.len()))],
            );
            text.push_str(MARK);
        }
        Ok(true)
    }
    pub fn page(&self, before: Option<u64>, limit: usize) -> Vec<Item> {
        let mut v: Vec<_> = self
            .items
            .iter()
            .rev()
            .filter(|r| before.is_none_or(|s| r.item.seq < s))
            .take(limit.min(100))
            .map(Resident::snapshot)
            .collect();
        v.reverse();
        v
    }
    pub fn live(&self, id: &ItemId) -> Option<Item> {
        let all = self.items.iter().rev();
        let mut live = all.filter(|r| r.item.status == ItemStatus::Running);
        live.find(|r| r.item.id == *id).map(|r| r.snapshot())
    }
    pub fn running(&self) -> Vec<Item> {
        self.items
            .iter()
            .filter(|r| r.item.status == ItemStatus::Running)
            .map(|r| {
                let mut i = r.snapshot();
                i.status = ItemStatus::Interrupted;
                i
            })
            .collect()
    }
    pub fn edit(&self, id: &ItemId, turn: &str) -> Option<&[FileDiff]> {
        self.items
            .iter()
            .rev()
            .map(|r| &r.item)
            .find_map(|i| match &i.body {
                ItemBody::FileChange { files }
                    if &i.id == id && i.turn.0 == turn && i.status == ItemStatus::Running =>
                {
                    Some(files.as_slice())
                }
                _ => None,
            })
    }
    pub fn diff(&self, turn: &TurnId) -> String {
        let mut out = String::new();
        for i in self.items.iter().map(|r| &r.item) {
            if &i.turn == turn
                && i.status == ItemStatus::Done
                && let ItemBody::FileChange { files } = &i.body
            {
                for f in files {
                    out.push_str(&format!("--- a/{}\n+++ b/{}\n{}\n", f.path, f.path, f.diff));
                    if out.len() > TURN_DIFF {
                        return cap(&out, TURN_DIFF);
                    }
                }
            }
        }
        out
    }
}
impl Resident {
    fn text_mut(&mut self) -> Option<&mut String> {
        match &mut self.item.body {
            ItemBody::Agent { markdown } => Some(markdown),
            ItemBody::Reasoning { summary } => Some(summary),
            ItemBody::Command { output_tail, .. } => Some(output_tail),
            ItemBody::Plan { entries } => entries.first_mut().map(|p| &mut p.text),
            _ => None,
        }
    }
    fn snapshot(&self) -> Item {
        let mut item = self.item.clone();
        if self.tail.bytes.capacity() > 0
            && let ItemBody::Command { output_tail, .. } = &mut item.body
        {
            *output_tail = self.tail.text();
        }
        item
    }
}
impl Drop for History {
    fn drop(&mut self) {
        *self.budget.0.lock().expect("history budget") -= self.charged;
    }
}
fn weight_of(i: &Item) -> usize {
    // Serialization bounds nested variable-size fields; account separately for collection storage.
    serde_json::to_vec(i).expect("serializable item").len()
        + match &i.body {
            ItemBody::Plan { entries } => entries.capacity() * size_of::<PlanEntry>(),
            ItemBody::FileChange { files } => files.capacity() * size_of::<FileDiff>(),
            ItemBody::User { attachments, .. } => {
                attachments.capacity() * size_of::<AttachmentRef>()
            }
            _ => 0,
        }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flood_is_folded_even_without_a_consumer() {
        let mut history = History::default();
        let item = Item {
            id: ItemId("item".into()),
            turn: TurnId("turn".into()),
            seq: 0,
            rev: 0,
            status: ItemStatus::Running,
            body: ItemBody::Agent {
                markdown: String::new(),
            },
            parent: None,
        };
        history.upsert(item.clone()).unwrap();
        let now = std::time::Instant::now();
        for _ in 0..100_000 {
            assert!(history.delta(&item.id, "x").unwrap())
        }
        let duration = now.elapsed();
        let retained = history.charged;
        let done = history
            .upsert(Item {
                status: ItemStatus::Done,
                ..item
            })
            .unwrap();
        assert!(matches!(done.body,ItemBody::Agent{markdown} if markdown.len()==100_000));
        eprintln!("100000 deltas in {duration:?}, {retained} retained bytes");
        assert!(retained < HISTORY);
    }
    #[test]
    fn multibyte_text_and_command_tail_stay_bounded() {
        let s = "😀".repeat(TEXT / 4 + 40);
        let mut h = History::default();
        let item = Item {
            id: ItemId("cmd".into()),
            turn: TurnId("t".into()),
            rev: 0,
            seq: 0,
            status: ItemStatus::Running,
            body: ItemBody::Command {
                command: "sample".into(),
                cwd: ".".into(),
                output_tail: String::new(),
                exit_code: None,
                duration_ms: None,
            },
            parent: None,
        };
        h.upsert(item.clone()).unwrap();
        h.delta(&item.id, &s).unwrap();
        h.delta(&item.id, "last").unwrap();
        let out = h
            .upsert(Item {
                status: ItemStatus::Done,
                ..item
            })
            .unwrap();
        assert!(
            matches!(&out.body,ItemBody::Command{output_tail,..} if output_tail.len()<=COMMAND_PERSIST && output_tail.contains("last"))
        );
        assert!(
            matches!(&h.page(None,1)[0].body,ItemBody::Command{output_tail,..} if output_tail.len()<=TEXT && output_tail.ends_with(MARK))
        );
    }
}

#[cfg(test)]
mod resident_tests {
    use super::*;

    #[test]
    fn shared_budget_evicts_completed_items_and_sleep_releases_the_allocation() {
        let budget = HistoryBudget::default();
        let mut histories: Vec<_> = (0..LIVE)
            .map(|_| History::after(0, budget.clone()))
            .collect();
        let mut peak = 0;
        for (session, history) in histories.iter_mut().enumerate() {
            for n in 0..80 {
                history
                    .upsert(Item {
                        id: ItemId(format!("{session}-{n}")),
                        turn: TurnId("turn".into()),
                        seq: 0,
                        rev: 0,
                        status: ItemStatus::Done,
                        body: ItemBody::Agent {
                            markdown: "a".repeat(TEXT),
                        },
                        parent: None,
                    })
                    .unwrap();
                let bytes = *budget.0.lock().unwrap();
                peak = peak.max(bytes);
                assert!(bytes <= RESIDENT && history.charged <= HISTORY);
            }
        }
        assert!(peak > RESIDENT - TEXT);
        for h in &mut histories {
            h.evict();
            assert!(h.items.capacity() == 0 && h.seq == 80)
        }
        let sleeping = *budget.0.lock().unwrap();
        assert_eq!(sleeping, 0);
        eprintln!("Shared resident history peaked at {peak} / {RESIDENT} bytes; sleeping histories retained {sleeping} bytes");
    }

    #[test]
    fn failed_growth_preserves_running_items_for_terminal_settlement() {
        let mut h = History::default();
        for n in 0..ITEMS {
            let r = h.upsert(Item {
                id: ItemId(n.to_string()),
                turn: TurnId("turn".into()),
                seq: 0,
                rev: 0,
                status: ItemStatus::Running,
                body: ItemBody::Agent {
                    markdown: "x".repeat(TEXT),
                },
                parent: None,
            });
            if r == Err(Failure::Overloaded) {
                assert_eq!(h.running().len(), n);
                assert!(h.charged <= HISTORY);
                return;
            }
            r.unwrap();
        }
        panic!("running items exceeded their budget");
    }
}
