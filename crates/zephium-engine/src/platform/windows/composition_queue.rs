use std::cell::RefCell;
use std::rc::{Rc, Weak};

use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};

thread_local! {
    static QUEUE: RefCell<Weak<CompositionQueue>> = const { RefCell::new(Weak::new()) };
}

/// The UI thread has one queue, whichever window needed it first.
pub struct CompositionQueue(Option<DispatcherQueueController>);

impl CompositionQueue {
    pub fn current() -> Option<Rc<Self>> {
        QUEUE.with(|slot| {
            if let Some(queue) = slot.borrow().upgrade() {
                return Some(queue);
            }
            let controller = if DispatcherQueue::GetForCurrentThread().is_ok() {
                None
            } else {
                Some(Self::create()?)
            };
            let queue = Rc::new(Self(controller));
            slot.replace(Rc::downgrade(&queue));
            Some(queue)
        })
    }

    fn create() -> Option<DispatcherQueueController> {
        let options = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: the calling thread already owns its apartment and message loop.
        unsafe { CreateDispatcherQueueController(options) }.ok()
    }
}

impl Drop for CompositionQueue {
    fn drop(&mut self) {
        if let Some(controller) = &self.0 {
            let _ = controller.ShutdownQueueAsync();
        }
    }
}
