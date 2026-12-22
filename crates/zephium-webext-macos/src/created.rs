//! Answers `tabs.create` once the new tab is one the extension can see.
//!
//! The browser makes the tab first and publishes its windows a frame later.
//! An answer in between carries no tab, and extensions read its id at once.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::NSTimer;

use crate::runtime::Shared;
use crate::surface::Tab;

/// How long a tab may take to show up before the answer goes without it.
const PATIENCE_SECONDS: f64 = 2.0;

type Answer = Box<dyn FnOnce(Option<Retained<Tab>>)>;
pub(crate) type Waiting = RefCell<Vec<(u64, Answer)>>;

pub(crate) fn when_open(shared: &Rc<Shared>, tab: u64, answer: Answer) {
    let open = shared.graph.borrow().tab(tab);
    if open.is_some() {
        return answer(open);
    }
    shared.created.borrow_mut().push((tab, answer));
    later(shared, PATIENCE_SECONDS, move |shared| {
        settle(shared, |waiting| waiting == tab)
    });
}

/// The browser published its windows. The views are bound right after, so the
/// answers wait for the end of this turn.
pub(crate) fn published(shared: &Rc<Shared>) {
    let here = {
        let graph = shared.graph.borrow();
        let waiting = shared.created.borrow();
        waiting.iter().any(|(tab, _)| graph.tab(*tab).is_some())
    };
    if here {
        later(shared, 0.0, |shared| {
            settle(shared, |tab| shared.graph.borrow().tab(tab).is_some())
        });
    }
}

fn settle(shared: &Shared, ready: impl Fn(u64) -> bool) {
    let ready: Vec<_> = shared
        .created
        .borrow_mut()
        .extract_if(.., |(tab, _)| ready(*tab))
        .collect();
    for (tab, answer) in ready {
        let open = shared.graph.borrow().tab(tab);
        answer(open);
    }
}

fn later(shared: &Rc<Shared>, seconds: f64, run: impl Fn(&Shared) + 'static) {
    let weak = Rc::downgrade(shared);
    let fire = RcBlock::new(move |_: NonNull<NSTimer>| {
        if let Some(shared) = weak.upgrade() {
            run(&shared);
        }
    });
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, false, &fire) };
}
