use crate::{bounds::*, *};
use std::collections::{HashMap, VecDeque};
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
#[derive(Default)]
pub(crate) struct History {
    items: VecDeque<(Item, usize)>,
    tails: HashMap<ItemId, OutputTail>,
    bytes: usize,
    seq: u64,
}
impl History {
    pub fn is_new(&self) -> bool {
        self.seq == 0
    }
    pub fn after(seq: u64) -> Self {
        Self {
            seq,
            ..Self::default()
        }
    }
    fn trim(&mut self) -> Result<(), Failure> {
        while self.items.len() > ITEMS
            || self.bytes + self.items.capacity() * size_of::<(Item, usize)>() > HISTORY
        {
            let pos = self
                .items
                .iter()
                .position(|(i, _)| i.status != ItemStatus::Running)
                .ok_or(Failure::Overloaded)?;
            self.bytes -= self.items.remove(pos).expect("retained item").1;
        }
        Ok(())
    }
    pub fn upsert(&mut self, mut item: Item) -> Result<Item, Failure> {
        if let Some(pos) = self.items.iter().position(|(i, _)| i.id == item.id) {
            let (old, weight) = &mut self.items[pos];
            if let Some(tail) = self.tails.remove(&item.id) {
                if let ItemBody::Command { output_tail, .. } = &mut old.body {
                    *output_tail = tail.text()
                }
            }
            if let ItemBody::Tool {
                name,
                result,
                error,
                ..
            } = &item.body
            {
                if name.is_empty() {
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
            item.rev = old.rev.saturating_add(1);
            item.seq = old.seq;
            self.bytes -= *weight;
            *weight = weight_of(&item);
            self.bytes += *weight;
            *old = item.clone();
        } else {
            self.seq = self.seq.checked_add(1).ok_or(Failure::Overloaded)?;
            item.seq = self.seq;
            item.rev = 1;
            let weight = weight_of(&item);
            self.items.push_back((item.clone(), weight));
            self.bytes += weight;
        }
        self.trim()?;
        if item.status != ItemStatus::Running {
            if let ItemBody::Command { output_tail, .. } = &mut item.body {
                *output_tail = tail(output_tail, COMMAND_PERSIST)
            }
        }
        Ok(item)
    }
    pub fn delta(&mut self, id: &ItemId, append: &str) -> Result<bool, Failure> {
        let Some((item, size)) = self
            .items
            .iter_mut()
            .rev()
            .find(|(i, _)| &i.id == id && i.status == ItemStatus::Running)
        else {
            return Ok(false);
        };
        if let ItemBody::Command { output_tail, .. } = &mut item.body {
            let ring = self.tails.entry(id.clone()).or_default();
            let before = ring.bytes.capacity() + output_tail.capacity();
            if !output_tail.is_empty() {
                ring.append(output_tail);
                *output_tail = String::new();
            }
            ring.append(append);
            let after = ring.bytes.capacity();
            self.bytes = self.bytes + after - before;
            *size = *size + after - before;
            item.rev = item.rev.saturating_add(1);
            self.trim()?;
            return Ok(true);
        }
        let text = match &mut item.body {
            ItemBody::Agent { markdown } => markdown,
            ItemBody::Reasoning { summary } => summary,
            ItemBody::Command { output_tail, .. } => output_tail,
            ItemBody::Plan { entries } if !entries.is_empty() => &mut entries[0].text,
            _ => return Ok(false),
        };
        if text.ends_with(MARK) {
            return Ok(false);
        }
        let old = text.capacity();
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
        let new = text.capacity();
        self.bytes = self.bytes + new - old;
        *size = *size + new - old;
        item.rev = item.rev.saturating_add(1);
        self.trim()?;
        Ok(true)
    }
    fn snapshot(&self, item: &Item) -> Item {
        let mut item = item.clone();
        if let Some(tail) = self.tails.get(&item.id) {
            if let ItemBody::Command { output_tail, .. } = &mut item.body {
                *output_tail = tail.text()
            }
        }
        item
    }
    pub fn page(&self, before: Option<u64>, limit: usize) -> Vec<Item> {
        let mut v: Vec<_> = self
            .items
            .iter()
            .rev()
            .filter(|(i, _)| before.is_none_or(|s| i.seq < s))
            .take(limit.min(100))
            .map(|(i, _)| self.snapshot(i))
            .collect();
        v.reverse();
        v
    }
    pub fn running(&self) -> Vec<Item> {
        self.items
            .iter()
            .filter(|(i, _)| i.status == ItemStatus::Running)
            .map(|(i, _)| {
                let mut i = self.snapshot(i);
                i.status = ItemStatus::Interrupted;
                i
            })
            .collect()
    }
    pub fn diff(&self, turn: &TurnId) -> String {
        let mut out = String::new();
        for (i, _) in &self.items {
            if &i.turn == turn && i.status == ItemStatus::Done {
                if let ItemBody::FileChange { files } = &i.body {
                    for f in files {
                        out.push_str(&format!("--- a/{}\n+++ b/{}\n{}\n", f.path, f.path, f.diff));
                        if out.len() > TURN_DIFF {
                            return cap(&out, TURN_DIFF);
                        }
                    }
                }
            }
        }
        out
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
        };
        history.upsert(item.clone()).unwrap();
        let now = std::time::Instant::now();
        for _ in 0..100_000 {
            assert!(history.delta(&item.id, "x").unwrap())
        }
        let duration = now.elapsed();
        let retained = history.bytes + history.items.capacity() * size_of::<(Item, usize)>();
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
