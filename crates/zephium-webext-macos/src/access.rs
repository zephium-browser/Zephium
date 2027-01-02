//! Run-time access requests (`permissions.request`). WebKit asks about API
//! permissions and match patterns in separate callbacks for one request;
//! they are gathered into a single question to the user, whose one answer
//! settles both.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak as RcWeak};

use block2::RcBlock;
use objc2_foundation::NSTimer;

use crate::runtime::Shared;
use crate::AccessRequest;

type Answer = Box<dyn FnOnce(bool)>;

#[derive(Default)]
struct Batch {
    timer: Rc<()>,
    permissions: Vec<String>,
    patterns: Vec<String>,
    answers: Vec<Answer>,
}

/// A profile's requests still gathering their second callback.
#[derive(Default)]
pub(crate) struct Batches(RefCell<HashMap<String, Batch>>);

impl Batches {
    fn push(
        &self,
        extension: &str,
        permissions: Vec<String>,
        patterns: Vec<String>,
        answer: Answer,
    ) -> Option<Rc<()>> {
        let mut batches = self.0.borrow_mut();
        let batch = batches.entry(extension.to_owned()).or_default();
        let first = batch.answers.is_empty();
        batch.permissions.extend(permissions);
        batch.patterns.extend(patterns);
        batch.answers.push(answer);
        first.then(|| batch.timer.clone())
    }

    fn take(&self, extension: &str, timer: &Rc<()>) -> Option<Batch> {
        let mut batches = self.0.borrow_mut();
        if !Rc::ptr_eq(&batches.get(extension)?.timer, timer) {
            return None;
        }
        batches.remove(extension)
    }

    pub(crate) fn cancel(&self, extension: &str) {
        let batch = self.0.borrow_mut().remove(extension);
        if let Some(Batch { answers, .. }) = batch {
            for answer in answers {
                answer(false);
            }
        }
    }
}

/// Long enough for WebKit's second callback of the same request.
const GATHER_SECONDS: f64 = 0.05;

pub(crate) fn request(
    shared: &Rc<Shared>,
    extension: &str,
    permissions: Vec<String>,
    patterns: Vec<String>,
    answer: Answer,
) {
    let Some(timer) = shared.access.push(extension, permissions, patterns, answer) else {
        return;
    };
    let shared = Rc::downgrade(shared);
    let extension = extension.to_string();
    let flush = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
        ask(&shared, &extension, &timer);
    });
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(GATHER_SECONDS, false, &flush) };
}

fn ask(shared: &RcWeak<Shared>, extension: &str, timer: &Rc<()>) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let Some(batch) = shared.access.take(extension, timer) else {
        return;
    };
    let answers = batch.answers;
    let settle: Answer = Box::new(move |allowed| {
        for answer in answers {
            answer(allowed);
        }
    });
    let request = AccessRequest {
        extension: extension.to_string(),
        warnings: zephium_webext::permissions::access_warnings(&batch.permissions, &batch.patterns),
        permissions: batch.permissions,
        patterns: batch.patterns,
    };
    shared.host().prompt_access(request, settle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unload_denies_both_callbacks_and_the_old_timer_leaves_the_new_batch_alone() {
        let batches = Batches::default();
        let answers = Rc::new(RefCell::new(Vec::new()));
        let answer = || -> Answer {
            let answers = answers.clone();
            Box::new(move |allowed| answers.borrow_mut().push(allowed))
        };
        let old = batches
            .push("ext", vec!["tabs".into()], vec![], answer())
            .unwrap();
        assert!(batches
            .push(
                "ext",
                vec![],
                vec!["https://example.test/*".into()],
                answer()
            )
            .is_none());
        batches.cancel("ext");
        assert_eq!(&*answers.borrow(), &[false, false]);

        let new = batches
            .push("ext", vec!["idle".into()], vec![], answer())
            .unwrap();
        assert!(batches.take("ext", &old).is_none());
        let batch = batches.take("ext", &new).unwrap();
        assert_eq!(batch.permissions, ["idle"]);
        assert!(batch.patterns.is_empty());
        for reply in batch.answers {
            reply(true);
        }
        assert_eq!(&*answers.borrow(), &[false, false, true]);
    }
}
