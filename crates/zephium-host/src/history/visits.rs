//! Visits in the parts they were read in. A list of many thousands grows and
//! changes a part at a time, and what did not change is the same memory.
use std::collections::HashSet;
use std::sync::Arc;
use zephium_core::ports::store::HistoryVisit;

/// Smaller parts at the front are joined.
const PART: usize = 100;

/// Newest first, by when they happened.
#[derive(Clone, Default)]
pub struct Visits(Vec<Arc<[HistoryVisit]>>);

impl Visits {
    pub(super) fn of(visits: Vec<HistoryVisit>) -> Self {
        let mut all = Self::default();
        all.append(visits);
        all
    }
    pub fn parts(&self) -> &[Arc<[HistoryVisit]>] {
        &self.0
    }
    pub fn iter(&self) -> impl Iterator<Item = &HistoryVisit> {
        self.0.iter().flat_map(|part| part.iter())
    }
    pub fn len(&self) -> usize {
        self.0.iter().map(|part| part.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn newest(&self) -> Option<(i64, i64)> {
        self.0.first()?.first().map(|v| (v.visited_at, v.id))
    }
    pub(super) fn oldest(&self) -> Option<(i64, i64)> {
        self.0.last()?.last().map(|v| (v.visited_at, v.id))
    }
    pub(super) fn append(&mut self, visits: Vec<HistoryVisit>) {
        if !visits.is_empty() {
            self.0.push(visits.into());
        }
    }
    pub(super) fn put_first(&mut self, mut visits: Vec<HistoryVisit>) {
        if visits.is_empty() {
            return;
        }
        if self.0.first().is_some_and(|part| part.len() < PART) {
            let part = self.0.remove(0);
            visits.extend(part.iter().cloned());
        }
        self.0.insert(0, visits.into());
    }
    /// True when it was among them.
    pub(super) fn name(&mut self, id: i64, title: &str) -> bool {
        let part = self.0.iter_mut().find(|p| p.iter().any(|v| v.id == id));
        let Some(part) = part else { return false };
        for visit in Arc::make_mut(part).iter_mut().filter(|v| v.id == id) {
            visit.title = title.to_owned();
        }
        true
    }
    pub(super) fn keep(&mut self, stays: impl Fn(&HistoryVisit) -> bool) {
        for part in &mut self.0 {
            if !part.iter().all(&stays) {
                *part = part.iter().filter(|v| stays(v)).cloned().collect();
            }
        }
        self.0.retain(|part| !part.is_empty());
    }
    pub(super) fn without(&mut self, gone: &HashSet<i64>) {
        self.keep(|v| !gone.contains(&v.id));
    }
}
