use super::*;
use std::collections::VecDeque;

const SITE: &str = "https://shop.example";
#[derive(Default)]
struct Pipe {
    calls: RefCell<VecDeque<(&'static str, Value, Reply)>>,
    enabled: Cell<bool>,
    reports: Cell<usize>,
    epoch: Cell<usize>,
}
impl Pipe {
    // One session for both clients. Context events require an enabled
    // runtime. Command replies, including awaited promises, do not.
    fn submit(&self, method: &'static str, args: Value, done: Reply) {
        match method {
            "Runtime.enable" => self.enabled.set(true),
            "Runtime.disable" => self.enabled.set(false),
            _ => return self.calls.borrow_mut().push_back((method, args, done)),
        }
        done(json!({}));
    }

    fn reader(&self, method: &'static str) {
        self.submit(method, json!({}), Box::new(|_| {}));
    }

    fn open(self: &Rc<Self>) -> Rc<Document> {
        let epoch = self.epoch.get() + 1;
        self.epoch.set(epoch);
        let (reader, channel, sink) = (self.clone(), self.clone(), self.clone());
        let doc = Rc::new(Document {
            site: SignInSite::parse(SITE).unwrap(),
            key: format!("fixture-{epoch}"),
            call: Rc::new(move |method, args, done| channel.submit(method, args, done)),
            current: Box::new(move || reader.epoch.get() == epoch),
            offering: Box::new(|| true),
            first: Default::default(),
            state: Default::default(),
            send: Rc::new(move |_| sink.reports.set(sink.reports.get() + 1)),
        });
        doc.start();
        doc
    }

    fn pop(&self) -> (&'static str, Value, Reply) {
        self.calls.borrow_mut().pop_front().unwrap()
    }
    fn answer(&self, step: usize) {
        let (method, args, done) = self.pop();
        let value = match step {
            0 | 3 => {
                assert_eq!(method, "Page.getFrameTree");
                json!({"frameTree":{"frame":{"id":"root","loaderId":"loader","securityOrigin":SITE}}})
            }
            1 => {
                assert_eq!(method, "Page.createIsolatedWorld");
                json!({"executionContextId":7})
            }
            2 => {
                assert_eq!(method, "Runtime.callFunctionOn");
                assert_eq!(args["executionContextId"], 7);
                assert_eq!(args["arguments"].as_array().unwrap().len(), 2);
                json!({"result":{"objectId":"547.7.1"}})
            }
            _ => {
                assert_eq!(method, "Runtime.callFunctionOn");
                assert_eq!(args["objectId"], "547.7.1");
                assert_eq!(args["awaitPromise"], true);
                json!({"result":{"value":["gone"]}})
            }
        };
        done(value)
    }
}

#[test]
fn shared_reader_changes_do_not_consume_or_duplicate_the_wait() {
    for enable in 0..=6 {
        for disable in enable..=6 {
            let pipe = Rc::new(Pipe::default());
            let mut opening = None;
            for step in 0..=7 {
                if step == enable {
                    pipe.reader("Runtime.enable");
                }
                if step == disable {
                    assert!(pipe.enabled.get(), "the reader lost its context event");
                    pipe.reader("Runtime.disable");
                }
                if step == 0 {
                    opening = Some(pipe.open());
                } else {
                    pipe.answer(step - 1);
                }
                assert_eq!(pipe.enabled.get(), (enable..disable).contains(&step));
                assert_eq!(pipe.calls.borrow().len(), 1);
            }
            let doc = opening.unwrap();
            assert_eq!(pipe.reports.get(), 3);
            // A wait that never resolves does not block a fill or own the document.
            let (_, _, wait) = pipe.pop();
            let sign = SignIn::new(doc.site.clone(), "fixture".into(), "made-up".into()).unwrap();
            let filled = Rc::new(Cell::new(None));
            let out = filled.clone();
            doc.ask(Some(&sign), Box::new(move |ok| out.set(Some(ok))));
            let (_, args, late) = pipe.pop();
            assert!(args["objectId"] == "547.7.1" && args.get("executionContextId").is_none());
            doc.expire();
            late(json!({"result":{"value":true}}));
            assert_eq!(filled.get(), Some(false));
            let weak = Rc::downgrade(&doc);
            drop(doc);
            assert!(weak.upgrade().is_none());
            drop(wait);
        }
    }
}

#[test]
fn late_answers_at_every_step_stop_at_the_old_document() {
    for cut in 0..=5 {
        let pipe = Rc::new(Pipe::default());
        let _old = pipe.open();
        for step in 0..cut {
            pipe.answer(step)
        }
        let before = pipe.reports.get();
        let _new = pipe.open();
        pipe.answer(cut);
        assert_eq!(before, pipe.reports.get());
        assert_eq!(pipe.calls.borrow().len(), 1);
        for step in 0..=4 {
            pipe.answer(step)
        }
        assert_eq!(before + 1, pipe.reports.get());
    }
}

#[test]
fn a_process_swap_or_stalled_setup_cannot_receive_a_queued_fill() {
    for failure in ["timeout", "loader", "redacted", "other context"] {
        let pipe = Rc::new(Pipe::default());
        let doc = pipe.open();
        let sign = SignIn::new(doc.site.clone(), "fixture".into(), "made-up".into()).unwrap();
        let refused = Rc::new(Cell::new(false));
        let answer = refused.clone();
        doc.ask(Some(&sign), Box::new(move |ok| answer.set(!ok)));
        pipe.answer(0);
        pipe.answer(1);
        match failure {
            "timeout" => {
                doc.expire();
                pipe.answer(2)
            }
            "loader" => {
                pipe.answer(2);
                pipe.pop().2(
                    json!({"frameTree":{"frame":{"id":"root","loaderId":"different","securityOrigin":SITE}}}),
                )
            }
            other => pipe.pop().2(
                json!({"result":{"objectId":if other=="redacted"{"0.7.1"}else{"547.8.1"}}}),
            ),
        }
        assert!(refused.get() && pipe.calls.borrow().is_empty());
    }
}
