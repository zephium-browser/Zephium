use super::*;
use std::time::Instant;
use zephium_core::{ids::WindowId, time::*};

pub enum Clock {
    Clear,
    Report(TimeQuery, Option<u32>),
    Options(FocusOptions),
    Finished(Round),
}

#[derive(Default)]
pub(super) struct Meter {
    retention: Option<u16>,
    tracker: Tracker,
    owner: Option<(WindowId, WorkspaceId)>,
}

pub(super) fn local_ms() -> i64 {
    let now = jiff::Zoned::now();
    now.timestamp().as_millisecond() + i64::from(now.offset().seconds()) * 1000
}

impl State {
    pub(super) fn account(
        &mut self,
        window: Option<WindowId>,
        workspace: Option<WorkspaceId>,
        place: Option<Place>,
        at: Instant,
        wall: i64,
    ) {
        let Some((_, profile)) = self.root.as_ref() else {
            return;
        };
        let profile = *profile;
        let next = window.zip(workspace).filter(|_| place.is_some());
        let meter = &mut self.meter;
        let current = meter.owner;
        let days = meter.retention.unwrap_or(90);
        if next.is_none() && window.is_some() && window != current.map(|c| c.0) {
            return;
        }
        let mut ledger = Ledger::default();
        if current != next
            && let Some(segment) = meter.tracker.set(None, at, wall).closed
        {
            ledger.spend(&segment);
        }
        let transition = meter.tracker.set(
            place.map(|place| zephium_core::time::Attention { profile, place }),
            at,
            wall,
        );
        if let Some(segment) = transition.closed {
            ledger.spend(&segment)
        }
        meter.owner = next;
        if let Some((_, w)) = current
            && !ledger.is_empty()
        {
            let _ = self.store.spend(w, &ledger.take(profile), wall, days);
        }
        if let (Some((_, w)), Some((_, site))) = (next, transition.opened) {
            ledger.open(profile, site, wall);
            let _ = self.store.spend(w, &ledger.take(profile), wall, days);
        }
    }
    /// Writes down the stretch that still runs, which goes on from here.
    fn bank(&mut self, at: Instant, wall: i64) {
        let Some(((_, profile), (_, workspace))) = self.root.as_ref().zip(self.meter.owner) else {
            return;
        };
        let Some(segment) = self.meter.tracker.checkpoint(at, wall) else {
            return;
        };
        let mut ledger = Ledger::default();
        ledger.spend(&segment);
        let days = self.meter.retention.unwrap_or(90);
        let _ = self
            .store
            .spend(workspace, &ledger.take(*profile), wall, days);
    }
    pub(super) fn finish_attention(&mut self) {
        self.account(None, None, None, Instant::now(), local_ms());
    }
}

impl ProductService {
    pub fn attention(
        &self,
        window: WindowId,
        workspace: WorkspaceId,
        place: Option<Place>,
        days: u16,
    ) -> Result<(), Error> {
        if !matches!(days, 30 | 90 | 365) {
            return Err(Error::Invalid);
        }
        let at = Instant::now();
        let wall = local_ms();
        self.send(Request::Job(Box::new(move |s| {
            if s.meter.retention != Some(days) && s.store.spend(workspace, &[], wall, days).is_ok()
            {
                s.meter.retention = Some(days);
            }
            s.account(Some(window), Some(workspace), place, at, wall)
        })))
    }
    /// Time as it was spent, for a made-up life.
    #[cfg(all(debug_assertions, feature = "life-check"))]
    pub async fn lived(&self, workspace: WorkspaceId, hours: Vec<HourTally>) -> Result<(), Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Job(Box::new(move |s| {
            let _ = send.send(s.store.spend(workspace, &hours, local_ms(), 90).map(|_| ()));
        })))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
    pub async fn clock(&self, scope: Scope, call: Clock) -> Result<Overview, Error> {
        let (send, recv) = oneshot::channel();
        self.send(Request::Job(Box::new(move |s| {
            let result = (|| {
                if !s.root.as_ref().is_some_and(|(_, id)| *id == scope.profile) {
                    return Err(Error::Missing);
                }
                match call {
                    Clock::Clear => {
                        s.meter = Meter {
                            retention: s.meter.retention,
                            ..Meter::default()
                        };
                        s.store.clear_hours().map(|_| Overview::default())
                    }
                    Clock::Report(q, chosen) => {
                        // A page looked at for long has not been left yet.
                        s.bank(Instant::now(), local_ms());
                        s.store.overview(q, chosen, local_ms())
                    }
                    Clock::Options(options) => {
                        s.store.save_options(&options).map(|_| Overview::default())
                    }
                    Clock::Finished(r) => s.store.finish_round(r).map(|_| Overview::default()),
                }
            })();
            let _ = send.send(result);
        })))?;
        recv.await.map_err(|_| Error::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_report_counts_the_page_that_has_not_been_left_once() {
        let (_dir, p, s) = crate::tests::setup().await;
        let start = Instant::now();
        p.attention(
            WindowId::from(1_u64),
            s.workspace.unwrap(),
            Some(Place::Work),
            90,
        )
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        // Two days, so that midnight does not come between.
        let q = TimeQuery {
            from_hour: local_ms().div_euclid(24 * HOUR_MS) * 24 - 24,
            bucket_hours: 24,
            buckets: 3,
            site: None,
        };
        let mut seen = 0;
        for _ in 0..2 {
            let clock = Clock::Report(q.clone(), None);
            let report = p.clock(s, clock).await.unwrap().report;
            let spent = report.buckets.iter().map(|b| b.work_ms).sum::<i64>();
            assert!(spent >= 40.max(seen), "{spent} after {seen}");
            assert!(spent <= start.elapsed().as_millis() as i64, "{spent}");
            seen = spent;
        }
    }
}
