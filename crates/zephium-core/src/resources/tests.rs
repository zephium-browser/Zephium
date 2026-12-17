use super::*;
fn paragraph() -> DocumentNode {
    DocumentNode {
        kind: "paragraph".into(),
        content: vec![],
        text: None,
        attrs: None,
        marks: vec![],
    }
}
#[test]
fn validates_real_calendar_dates_and_exact_revisions() {
    assert!(valid_date("2028-02-29"));
    assert!(!valid_date("2027-02-29"));
    assert!(!valid_date("2027-13-01"));
    assert_eq!(revision("9007199254740993"), Some(9007199254740993));
    assert_eq!(revision("01"), None);
}
#[test]
fn accepts_empty_paragraphs_but_rejects_executable_or_unknown_document_shapes() {
    let mut doc = NoteDocument {
        version: 1,
        document: DocumentNode {
            kind: "doc".into(),
            content: vec![paragraph()],
            text: None,
            attrs: None,
            marks: vec![],
        },
    };
    assert!(doc.validate());
    doc.document.content[0].kind = "script".into();
    assert!(!doc.validate());
}
#[test]
fn document_limits_bound_depth_and_node_count() {
    let mut doc = NoteDocument {
        version: 1,
        document: DocumentNode {
            kind: "doc".into(),
            content: vec![paragraph(); 4096],
            text: None,
            attrs: None,
            marks: vec![],
        },
    };
    assert!(!doc.validate());
    doc.document.content = vec![paragraph()];
    for _ in 0..18 {
        let child = doc.document.content.remove(0);
        doc.document.content.push(DocumentNode {
            kind: "blockquote".into(),
            content: vec![child],
            text: None,
            attrs: None,
            marks: vec![],
        });
    }
    assert!(!doc.validate());
}

#[test]
#[cfg(feature = "ipc-types")]
fn boxed_mutation_preserves_json_and_specta_contract() {
    use specta::Type as _;
    let wire = serde_json::json!({"kind":"mutate","command":{
        "version":1,"request_id":"request-0000000000000001",
        "intent":{"kind":"trash","id":"resource-1","expected_revision":"1"}
    }});
    let call: ResourceCall = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(call).unwrap(), wire);
    let mut types = specta::Types::default();
    assert_eq!(
        ResourceCommand::definition(&mut types),
        Box::<ResourceCommand>::definition(&mut types)
    );
    assert!(std::mem::size_of::<ResourceCall>() < std::mem::size_of::<ResourceCommand>());
}

#[test]
fn callers_cannot_mint_object_provenance_or_preview_objects() {
    use crate::work::artifact::*;
    let object =
        |provenance: Option<WorkObjectProvenance>, data: WorkArtifactDataV1| ResourceDraft {
            title: "Object".into(),
            pinned: false,
            content: ResourceContent::Object {
                object: WorkObjectV1 {
                    version: 1,
                    data,
                    evidence: vec![],
                    provenance,
                },
            },
            related: vec![],
        };
    let checklist = WorkArtifactDataV1::Checklist {
        items: vec![WorkChecklistItem {
            text: "Do".into(),
            completed: false,
        }],
    };
    let plain = object(None, checklist.clone());
    assert!(plain.validate() && plain.caller_owned());
    let minted = object(
        Some(WorkObjectProvenance {
            objective: 1.into(),
            execution: 2.into(),
            artifact: 3.into(),
            basis: WorkObjectBasis::Original,
            review: crate::work::WorkOutputReview::Mechanical,
        }),
        checklist,
    );
    assert!(minted.validate() && !minted.caller_owned());
    let call = ResourceCall::Mutate {
        command: Box::new(ResourceCommand {
            version: 1,
            request_id: "request-0000000000000009".into(),
            intent: ResourceIntent::Create { draft: minted },
        }),
    };
    assert!(!call.validate());
    let preview = object(
        None,
        WorkArtifactDataV1::BrowserResourcePreview {
            title: "Page".into(),
            url: "https://example.com/".into(),
            summary: "Descriptive".into(),
        },
    );
    assert!(!preview.validate());
}

#[test]
fn media_assets_are_shaped_by_kind_origin_and_bounds() {
    let asset = |kind: MediaKind, mime: &str, bytes: u32, origin: MediaOrigin| MediaAssetV1 {
        version: 1,
        kind,
        mime: mime.into(),
        bytes,
        digest: "a".repeat(64),
        name: "shot.png".into(),
        origin,
        width: (kind == MediaKind::Image).then_some(64),
        height: (kind == MediaKind::Image).then_some(48),
    };
    let fetched = MediaOrigin::Fetched {
        url: "https://cdn.example/a.png".into(),
        observed_at: "2026-09-14".into(),
    };
    assert!(asset(MediaKind::Image, "image/png", 1024, MediaOrigin::Imported).validate());
    assert!(asset(
        MediaKind::Image,
        "image/webp",
        MAX_MEDIA_FETCHED_IMAGE_BYTES,
        fetched.clone()
    )
    .validate());
    assert!(!asset(
        MediaKind::Image,
        "image/webp",
        MAX_MEDIA_FETCHED_IMAGE_BYTES + 1,
        fetched.clone()
    )
    .validate());
    assert!(!asset(MediaKind::Pdf, "application/pdf", 10, fetched).validate());
    assert!(asset(MediaKind::Pdf, "application/pdf", 10, MediaOrigin::Imported).validate());
    assert!(!asset(MediaKind::Image, "image/svg+xml", 10, MediaOrigin::Imported).validate());
    assert!(!asset(
        MediaKind::File,
        "application/octet-stream",
        0,
        MediaOrigin::Imported
    )
    .validate());
    let mut bad_name = asset(
        MediaKind::File,
        "application/octet-stream",
        5,
        MediaOrigin::Imported,
    );
    bad_name.name = "a/b".into();
    assert!(!bad_name.validate());
    let mut bad_dims = asset(MediaKind::Image, "image/png", 5, MediaOrigin::Imported);
    bad_dims.width = Some(MAX_MEDIA_DIMENSION + 1);
    assert!(!bad_dims.validate());
    let draft = ResourceDraft {
        title: "shot".into(),
        pinned: false,
        content: ResourceContent::Media {
            asset: asset(MediaKind::Image, "image/png", 5, MediaOrigin::Imported),
        },
        related: vec![],
    };
    assert!(draft.validate());
    assert_eq!(draft.kind(), ResourceKind::Media);
    assert!(!draft.caller_owned(), "media is minted by Rust only");
}

/// Functional update does not reach inside an enum variant, so the parts a test
/// varies live in a struct and the variant is built from it.
#[derive(Default)]
struct TaskParts {
    completed: bool,
    due_date: Option<String>,
    due_time: Option<String>,
    status: TaskState,
    context: Option<TaskContext>,
    sort_key: Option<String>,
    work: Option<String>,
}
fn task(parts: TaskParts) -> ResourceDraft {
    ResourceDraft {
        title: "Review the evidence".into(),
        pinned: false,
        related: vec![],
        content: ResourceContent::Task {
            details: Default::default(),
            description: String::new(),
            completed: parts.completed,
            due_date: parts.due_date,
            due_time: parts.due_time,
            status: parts.status,
            owner: TaskOwner::You,
            area: (parts.status != TaskState::Inbox).then_some(1.into()),
            project: None,
            agent: None,
            next_action: None,
            repeat: None,
            reminders: vec![],
            origin: TaskOrigin::You,
            context: parts.context,
            sort_key: parts.sort_key,
            work: parts.work,
        },
    }
}
#[test]
fn task_status_and_completed_must_agree() {
    assert!(task(TaskParts::default()).validate());
    assert!(task(TaskParts {
        completed: true,
        status: TaskState::Done,
        ..TaskParts::default()
    })
    .validate());
    // Done-ness reached through only one of the two representations is exactly
    // the state the listing column and the drawn row would disagree about.
    assert!(!task(TaskParts {
        completed: true,
        ..TaskParts::default()
    })
    .validate());
    assert!(!task(TaskParts {
        status: TaskState::Done,
        ..TaskParts::default()
    })
    .validate());
    // An in-flight task is not a finished one.
    assert!(task(TaskParts {
        status: TaskState::Running,
        ..TaskParts::default()
    })
    .validate());
}
#[test]
fn task_context_accepts_only_a_url_the_browser_would_commit() {
    let with = |url: &str| {
        task(TaskParts {
            context: Some(TaskContext {
                url: url.into(),
                title: "Pricing".into(),
            }),
            ..TaskParts::default()
        })
        .validate()
    };
    assert!(with("https://example.com/pricing"));
    assert!(!with("javascript:alert(1)"));
    assert!(!with("file:///etc/passwd"));
    assert!(!with("https://user:secret@example.com/"));
    assert!(!with("not a url"));
}
#[test]
fn task_ordering_and_reserved_binding_stay_bounded() {
    let sorted = |key: &str| {
        task(TaskParts {
            sort_key: Some(key.into()),
            ..TaskParts::default()
        })
        .validate()
    };
    assert!(sorted("m"));
    assert!(!sorted(""));
    assert!(!sorted("has space"));
    assert!(!sorted(&"k".repeat(65)));
    let bound = |value: &str| {
        task(TaskParts {
            work: Some(value.into()),
            ..TaskParts::default()
        })
        .validate()
    };
    assert!(bound("00000000000000000000000001"));
    assert!(!bound("not-a-ulid"));
}

#[test]
fn a_due_time_is_a_wall_clock_moment_on_a_day_it_has() {
    let at = |time: &str, date: Option<&str>| {
        task(TaskParts {
            due_date: date.map(Into::into),
            due_time: Some(time.into()),
            ..TaskParts::default()
        })
        .validate()
    };
    assert!(at("09:30", Some("2026-09-21")));
    assert!(at("00:00", Some("2026-09-21")));
    assert!(at("23:59", Some("2026-09-21")));
    assert!(!at("24:00", Some("2026-09-21")));
    assert!(!at("09:60", Some("2026-09-21")));
    assert!(!at("9:30", Some("2026-09-21")));
    assert!(!at("09:30:00", Some("2026-09-21")));
    // A time with no day is not a moment, and nothing could sort or show it.
    assert!(!at("09:30", None));
    // A day without a time stays perfectly ordinary.
    assert!(task(TaskParts {
        due_date: Some("2026-09-21".into()),
        ..TaskParts::default()
    })
    .validate());
}

#[test]
fn task_details_reject_ambiguous_membership_and_duplicate_subtasks() {
    let mut draft = task(TaskParts::default());
    let ResourceContent::Task { project, .. } = &mut draft.content else {
        panic!()
    };
    *project = Some(2.into());
    assert!(!draft.validate());
    let ResourceContent::Task {
        project, details, ..
    } = &mut draft.content
    else {
        panic!()
    };
    *project = None;
    let step = TaskStep {
        id: "step-00000000000001".into(),
        title: "Read the source".into(),
        completed: false,
    };
    details.steps = vec![step.clone(), step];
    assert!(!draft.validate());
    let ResourceContent::Task { details, .. } = &mut draft.content else {
        panic!()
    };
    details.steps.pop();
    assert!(draft.validate());
}
