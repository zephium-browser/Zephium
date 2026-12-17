use super::*;
use zephium_core::resources::{
    ResourceCall, ResourceCommand, ResourceContent, ResourceIntent, ResourceResponse,
};

#[test]
#[ignore = "Production authoring mints a fresh Work ID and has no retired-ID reuse path"]
fn dropping_an_old_saved_picture_after_work_id_reuse_releases_only_its_pixels() {
    with_preserved_picture(|hub, work, id, old| {
        let replacement = objective(hub, P1, 70);
        assert_eq!(replacement.id, work.id);
        seed_work_picture(hub, &replacement);
        assert_eq!(protected_picture_count(hub, work), 2);
        let ResourceResponse::Record { mut record } =
            hub.resource_call(work.profile, ResourceCall::Get { id: id.into() })
        else {
            panic!("saved object")
        };
        let ResourceContent::Object { object } = &mut record.draft.content else {
            panic!("object")
        };
        object.data.clear_record_media();
        object.provenance = None;
        let edit = hub.resource_call(
            work.profile,
            ResourceCall::Mutate {
                command: Box::new(ResourceCommand {
                    version: 1,
                    request_id: "drop-previous-work-picture".into(),
                    intent: ResourceIntent::Replace {
                        id: id.into(),
                        expected_revision: record.revision,
                        draft: record.draft,
                    },
                }),
            },
        );
        assert!(matches!(edit, ResourceResponse::Applied { .. }));
        let directory = root(hub);
        drop(std::mem::replace(hub, Hub::in_memory().unwrap()));
        let mut hub = open(&directory);
        for _ in 0..3 {
            call(&mut hub, P1, DeskCall::OwnerOf { objective: work.id }).unwrap();
        }
        let old_rows: usize = hub.meta.query_row(
            "SELECT count(*) FROM work_record_media WHERE profile_id=?1 AND attempt_id=?2 AND step_id=?3 AND record_index=?4",
            params![work.profile.to_string(), old.attempt.to_string(), old.step.to_string(), old.record], |row| row.get(0),
        ).unwrap();
        assert_eq!((old_rows, protected_picture_count(&hub, work)), (0, 1));
    });
}
