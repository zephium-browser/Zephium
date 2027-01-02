//! SQL shared with the build-time product reference.
pub(crate) const EMPTY_PROFILE: &str = include_str!("empty_profile_v55.sql");
pub(crate) const BASE: &str = include_str!("hub/product/schema.sql");
pub(crate) const RETIRE: &str = include_str!("hub/product/retire.sql");

pub(crate) const PRODUCT_STEPS: [(i64, &str); 19] = [
    (57, include_str!("hub/product/edits.sql")),
    (58, include_str!("hub/product/window.sql")),
    (59, include_str!("hub/product/workflow_spaces.sql")),
    (60, include_str!("hub/product/checkpoints.sql")),
    (61, include_str!("hub/product/records.sql")),
    (62, include_str!("hub/product/drafts.sql")),
    (63, include_str!("hub/product/today.sql")),
    (64, include_str!("hub/product/windows.sql")),
    (65, include_str!("hub/product/home.sql")),
    (66, include_str!("hub/product/planner.sql")),
    (67, include_str!("hub/product/time.sql")),
    (68, include_str!("hub/product/watches.sql")),
    (69, include_str!("hub/product/work.sql")),
    (70, include_str!("hub/product/library.sql")),
    (71, include_str!("hub/product/questions.sql")),
    (72, include_str!("hub/product/documents.sql")),
    (73, include_str!("hub/product/lists.sql")),
    (74, include_str!("hub/product/steps.sql")),
    (75, include_str!("hub/product/aged.sql")),
];
pub(crate) const LATEST: i64 = PRODUCT_STEPS[PRODUCT_STEPS.len() - 1].0;
