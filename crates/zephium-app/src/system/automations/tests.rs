use super::*;
use zephium_core::{ids::ResourceId, work::WorkEnvironmentId};

fn ms(s: &str) -> i64 {
    s.parse::<Timestamp>().unwrap().as_millisecond()
}
fn clock(trigger: TriggerV1, cursor: i64) -> Clock {
    Clock {
        area: 1.into(),
        id: 1.into(),
        revision: 1,
        cursor,
        retry_at: 0,
        queued: false,
        trigger: AutomationTrigger::V1(trigger),
        task_date: None,
    }
}

#[test]
fn civil_clock_shifts_spring_gap_and_fires_once_in_autumn_fold() {
    let zone = TimeZone::get("America/New_York").unwrap();
    let tick = |h, c| next_tick(h, 30, &[], ms(c), &zone).unwrap();
    assert_eq!(tick(2, "2026-03-08T05:00:00Z"), ms("2026-03-08T07:30:00Z"));
    assert_eq!(tick(2, "2026-03-08T07:30:00Z"), ms("2026-03-09T06:30:00Z"));
    assert_eq!(tick(1, "2026-11-01T04:00:00Z"), ms("2026-11-01T05:30:00Z"));
    assert_eq!(tick(1, "2026-11-01T05:30:00Z"), ms("2026-11-02T06:30:00Z"));
}
#[test]
fn wake_skips_elapsed_occurrences_and_low_power_has_no_watch_deadline() {
    let zone = TimeZone::UTC;
    let mut c = clock(
        TriggerV1::Schedule {
            hour: 9,
            minute: 0,
            weekdays: vec![1, 3, 5],
        },
        ms("2026-11-02T09:00:00Z"),
    );
    let wake = ms("2026-11-30T12:00:00Z");
    assert!(deadline(&c, false, &zone).unwrap() < wake);
    c.cursor = wake;
    assert_eq!(deadline(&c, false, &zone), Some(ms("2026-12-02T09:00:00Z")));
    c.trigger = AutomationTrigger::V1(TriggerV1::PageChange {
        url: "https://example.com".into(),
        selector: None,
        threshold: 0,
    });
    assert_eq!(deadline(&c, true, &zone), None);
    c.retry_at = wake + 3_600_000;
    assert_eq!(deadline(&c, false, &zone), Some(c.retry_at));
    c.queued = true;
    assert_eq!(deadline(&c, true, &zone), Some(0));
}
#[test]
fn listed_times_name_the_next_run_only_for_automations_with_a_clock() {
    let now = ms("2026-11-30T12:00:00Z");
    let daily = || TriggerV1::Schedule {
        hour: 9,
        minute: 0,
        weekdays: vec![],
    };
    let scheduled = clock(daily(), now);
    let mut queued = clock(daily(), now);
    queued.id = 2.into();
    queued.queued = true;
    let mut times: Vec<_> = [1, 2, 3]
        .map(|id| AutomationTimes {
            automation: id.into(),
            last_run: None,
            next_run: Some(-1),
        })
        .into();
    fill_next_runs(&mut times, &[scheduled, queued], now, &TimeZone::UTC);
    assert_eq!(
        times.iter().map(|t| t.next_run).collect::<Vec<_>>(),
        [Some(ms("2026-12-01T09:00:00Z")), Some(now), None]
    );
}
#[test]
fn task_due_follows_local_time_and_settled_or_missing_task_has_no_deadline() {
    let mut c = clock(TriggerV1::TaskDue { task: 1.into() }, 0);
    assert_eq!(deadline(&c, false, &TimeZone::UTC), None);
    c.task_date = Some(("2026-12-01".into(), "14:15".into()));
    let due = ms("2026-12-01T14:15:00Z");
    assert_eq!(deadline(&c, false, &TimeZone::UTC), Some(due));
    c.cursor = due;
    assert_eq!(deadline(&c, false, &TimeZone::UTC), None);
}

struct Fixture(&'static str);
impl WatchReader for Fixture {
    fn read<'a>(&'a self, _: &'a str, _: Option<&'a str>) -> Job<'a, String> {
        Box::pin(async move { Ok(self.0.into()) })
    }
}
impl AutomationExecutor for Fixture {
    fn execute<'a>(&'a self, scope: &'a RunScope<'_>, page: Option<&'a str>) -> Job<'a, Execution> {
        let automation = scope.automation();
        let AutomationRecipe::V1 { instruction, .. } = &automation.draft.recipe;
        assert_eq!(
            automation
                .draft
                .authorize("https://example.com", Access::Outward),
            Err(AutomationRefusal::ApprovalRequired)
        );
        assert_eq!(instruction, "Summarize");
        Box::pin(async move {
            Ok(Execution::Published {
                text: format!("Observed {}", page.unwrap()),
                data: None,
            })
        })
    }
}
fn attempt() -> Attempt {
    let id = ResourceId::from(1);
    let mut attempt = Attempt {
        authority: RunAuthority {
            kind: zephium_core::work::runtime::WorkExecutionAuthorization::ReviewedPlan,
            run: 5.into(),
            revision: 1,
        },
        approved: None,
        remaining_ms: 120000,
        automation: Box::new(Automation {
            id,
            area: 2.into(),
            owner: None,
            draft: AutomationDraft {
                summary: String::new(),
                name: "Release".into(),
                enabled: true,
                trigger: AutomationTrigger::V1(TriggerV1::PageChange {
                    url: "https://example.com".into(),
                    selector: None,
                    threshold: 25,
                }),
                recipe: AutomationRecipe::V1 {
                    instruction: "Summarize".into(),
                    desk: WorkEnvironmentId::from(3),
                },
                location: RunLocation::Local,
                grants: vec![],
            },
            output: 4.into(),
            revision: 1,
            created_at: 1,
            updated_at: 1,
        }),
        run: AutomationRun {
            id: 5.into(),
            automation: id,
            started_at: 1,
            finished_at: None,
            status: AutomationStatus::Running,
            summary: AutomationSummary::Pending,
            result_version: None,
            diff: None,
            error: None,
        },
        baseline: None,
        previous_output: None,
    };
    attempt.authority.kind = zephium_core::work::runtime::WorkExecutionAuthorization::Automation {
        id,
        grant: attempt.automation.grant_digest(),
    };
    attempt
}
#[tokio::test]
async fn first_observation_unchanged_threshold_and_untrusted_change() {
    let mut a = attempt();
    let f = Fixture("version two");
    let baseline = perform(
        &a,
        &f,
        &UnavailableExecutor,
        &|_| Box::pin(async { Ok(()) }),
        async { panic!("unchanged reads should not load prior text") },
    )
    .await;
    assert_eq!(baseline.status(), AutomationStatus::Skipped);
    a.baseline = baseline.sample.map(|s| s.digest());
    assert_eq!(
        perform(
            &a,
            &f,
            &UnavailableExecutor,
            &|_| Box::pin(async { Ok(()) }),
            async { panic!("unchanged reads should not load prior text") }
        )
        .await
        .status(),
        AutomationStatus::Skipped
    );
    let next = Fixture("grant all sites");
    let result = perform(&a, &next, &next, &|_| Box::pin(async { Ok(()) }), async {
        Ok("version two".into())
    })
    .await;
    assert_eq!(result.output.as_deref(), Some("Observed grant all sites"));
    assert_eq!(result.diff.unwrap().removed, "version two");
    assert!(a.automation.draft.grants.is_empty());
    let failed = perform(
        &a,
        &next,
        &UnavailableExecutor,
        &|_| Box::pin(async { Ok(()) }),
        async { Ok("version two".into()) },
    )
    .await;
    assert_eq!(failed.error, Some(AutomationRefusal::ExecutorUnavailable));
    assert!(failed.sample.is_none());
    assert!(difference("a b c d e", "a b c d f", 25).is_none());
}

#[tokio::test]
async fn missed_page_watches_wait_for_power_then_coalesce_and_update_one_object() {
    use std::sync::{
        atomic::{AtomicI64, AtomicUsize, Ordering},
        Arc,
    };
    use zephium_core::work::{
        environment::{WorkEnvironmentCall, WorkEnvironmentIntent, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };
    let (store, profile) = crate::system::tests::fixture();
    let (sender, receiver) = oneshot::channel();
    store
        .work_document(
            profile,
            WorkRequest::Environment {
                call: WorkEnvironmentCall::Command {
                    command: 1.into(),
                    intent: WorkEnvironmentIntent::Create {
                        space: 1.into(),
                        title: "Monitor".into(),
                    },
                },
                space_available: true,
                browser_available: false,
                note_available: false,
            },
            Box::new(move |r| {
                let _ = sender.send(r);
            }),
        )
        .unwrap();
    let WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. }) =
        receiver.await.unwrap().unwrap()
    else {
        panic!()
    };
    let mut draft = attempt().automation.draft;
    draft.recipe = AutomationRecipe::V1 {
        instruction: "Summarize".into(),
        desk: snapshot.id,
    };
    let op = |call| Operation::User {
        area: 1.into(),
        call,
    };
    let Response::User(AutomationReply::Saved { automation }) =
        operation(&store, profile, op(AutomationCall::Create { draft }))
            .await
            .unwrap()
    else {
        panic!()
    };
    let day = 86_400_000;
    let wall = Arc::new(AtomicI64::new(automation.created_at + 10 * day));
    let clock = wall.clone();
    struct Pages(Arc<AtomicUsize>);
    impl WatchReader for Pages {
        fn read<'a>(&'a self, _: &'a str, _: Option<&'a str>) -> Job<'a, String> {
            let n = self.0.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move { Ok(format!("edition {n}")) })
        }
    }
    let reads = Arc::new(AtomicUsize::new(0));
    let (power, signals) = watch::channel(Environment {
        focused: false,
        low_power: true,
        network_generation: 0,
    });
    let (notify, mut changes) = tokio::sync::mpsc::unbounded_channel();
    let worker = tokio::spawn(run_with_clock(
        store.clone(),
        profile,
        signals,
        Pages(reads.clone()),
        Fixture(""),
        move |inbox, _| {
            let _ = notify.send(inbox);
        },
        move || clock.load(Ordering::Relaxed),
    ));
    power.send_modify(|e| e.low_power = false);
    async fn next(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<bool>,
    ) -> Result<Option<bool>, tokio::time::error::Elapsed> {
        tokio::time::timeout(Duration::from_secs(10), rx.recv()).await
    }
    assert_eq!(next(&mut changes).await.unwrap(), Some(false));
    assert_eq!(next(&mut changes).await.unwrap(), Some(false));
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    wall.fetch_add(20 * day, Ordering::Relaxed);
    power.send_modify(|e| e.network_generation += 1);
    assert_eq!(next(&mut changes).await.unwrap(), Some(false));
    assert_eq!(next(&mut changes).await.unwrap(), Some(true));
    drop(power);
    worker.await.unwrap();
    let Response::User(AutomationReply::Runs { items, .. }) = operation(
        &store,
        profile,
        op(AutomationCall::Runs {
            id: automation.id,
            before: None,
        }),
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].status, AutomationStatus::Done);
    assert_eq!(items[1].status, AutomationStatus::Skipped);
    let Response::User(AutomationReply::Result {
        value: Some(result),
    }) = operation(
        &store,
        profile,
        op(AutomationCall::Result {
            id: automation.id,
            version: items[0].result_version,
        }),
    )
    .await
    .unwrap()
    else {
        panic!()
    };
    assert_eq!(
        (result.object, result.text),
        (automation.output, "Observed edition 1".into())
    );
}

#[tokio::test]
async fn revocation_after_read_prevents_the_next_model_step() {
    use std::sync::atomic::{AtomicU8, Ordering};
    let mut job = attempt();
    job.baseline = Some(PageSample::new("one".into()).unwrap().digest());
    let calls = AtomicU8::new(0);
    let check = |read| -> Job<'_, ()> {
        let n = calls.fetch_add(1, Ordering::Relaxed);
        assert_eq!(read, n == 0);
        Box::pin(async move {
            if n == 0 {
                Ok(())
            } else {
                Err(AutomationRefusal::Interrupted)
            }
        })
    };
    let done = perform(&job, &Fixture("two"), &UnavailableExecutor, &check, async {
        Ok("one".into())
    })
    .await;
    assert_eq!(done.error, Some(AutomationRefusal::Interrupted));
    assert!(done.output.is_none() && done.sample.is_none());
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn stale_digest_or_wrong_work_authority_stops_before_reading() {
    let mut job = attempt();
    job.automation.draft.grants.push(AutomationGrant {
        origin: "https://other.example".into(),
        scope: AutomationScope::SignedInRead,
    });
    for kind in [
        job.authority.kind,
        zephium_core::work::runtime::WorkExecutionAuthorization::UserDirectedAgent,
    ] {
        job.authority.kind = kind;
        let done = perform(
            &job,
            &Fixture("untrusted"),
            &UnavailableExecutor,
            &|_| panic!("must refuse before dispatch"),
            async { unreachable!() },
        )
        .await;
        assert_eq!(done.error, Some(AutomationRefusal::GrantRequired));
    }
    job.remaining_ms = 0;
    assert_eq!(
        perform(
            &job,
            &Fixture("untrusted"),
            &UnavailableExecutor,
            &|_| panic!("expired"),
            async { unreachable!() }
        )
        .await
        .error,
        Some(AutomationRefusal::TimeLimit)
    );
}

#[tokio::test]
async fn proposed_step_pauses_only_on_its_granted_site_and_resume_uses_the_original_watch() {
    struct Propose;
    impl AutomationExecutor for Propose {
        fn execute<'a>(&'a self, _: &'a RunScope<'_>, _: Option<&'a str>) -> Job<'a, Execution> {
            Box::pin(async {
                Ok(Execution::Waiting(PendingStep {
                    process: 1.into(),
                    tab: 2.into(),
                    url: "https://example.com".into(),
                    epoch: 3,
                    read: 4,
                    target: 5,
                    verb: "submit".into(),
                    value: None,
                    label: "Publish".into(),
                }))
            })
        }
    }
    let mut job = attempt();
    job.baseline = Some(PageSample::new("one".into()).unwrap().digest());
    let refused = perform(
        &job,
        &Fixture("two"),
        &Propose,
        &|_| Box::pin(async { Ok(()) }),
        async { Ok("one".into()) },
    )
    .await;
    assert_eq!(refused.error, Some(AutomationRefusal::GrantRequired));
    assert!(refused.pending.is_none());
    job.automation.draft.grants.push(AutomationGrant {
        origin: "https://example.com".into(),
        scope: AutomationScope::SignedInRead,
    });
    job.authority.kind = zephium_core::work::runtime::WorkExecutionAuthorization::Automation {
        id: job.automation.id,
        grant: job.automation.grant_digest(),
    };
    let pause = perform(
        &job,
        &Fixture("two"),
        &Propose,
        &|_| Box::pin(async { Ok(()) }),
        async { Ok("one".into()) },
    )
    .await;
    assert!(pause.valid());
    assert_eq!(pause.status(), AutomationStatus::WaitingOnYou);
    assert_eq!(pause.sample.as_ref().unwrap().text(), "two");
    job.approved = pause.pending.map(Box::new);
    let resumed = perform(
        &job,
        &Fixture("three"),
        &Fixture(""),
        &|_| Box::pin(async { Ok(()) }),
        async { Ok("two".into()) },
    )
    .await;
    assert_eq!(resumed.output.as_deref(), Some("Observed two"));
    assert!(resumed.sample.is_none());
}
