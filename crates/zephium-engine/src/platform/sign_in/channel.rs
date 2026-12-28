//! A single document owns the transport. Every outstanding completion holds
//! only a weak reference, including the deliberately long-lived report wait.
use super::{FirstStep, SignIn, SignInMessage, SignInSite};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

pub(crate) type Reply = Box<dyn FnOnce(Value)>;
pub(crate) type Call = Rc<dyn Fn(&'static str, Value, Reply)>;
type Answer = Box<dyn FnOnce(bool)>;

pub(crate) struct Document {
    pub site: SignInSite,
    pub key: String,
    pub call: Call,
    pub current: Box<dyn Fn() -> bool>,
    pub offering: Box<dyn Fn() -> bool>,
    pub send: Rc<dyn Fn(SignInMessage)>,
    pub first: Rc<RefCell<Option<FirstStep>>>,
    pub state: State,
}

#[derive(Default)]
pub(crate) struct State {
    #[cfg(windows)]
    timer: RefCell<Option<crate::platform::windows::ContentPolicyTimeout>>,
    expired: Cell<bool>,
    object: RefCell<Option<String>>,
    active: RefCell<Option<(bool, Answer)>>,
    waiting: RefCell<Option<(Option<SignIn>, Answer)>>,
}

#[derive(PartialEq)]
struct Root {
    frame: String,
    loader: String,
}

// The handle must carry an isolate. V8 redacts it to zero for untrusted
// sessions. A different encoding needs review before we send any secrets.
fn address(id: &str, context: i64) -> bool {
    let mut parts = id.split('.');
    id.len() <= 96
        && parts
            .next()
            .and_then(|n| n.parse::<i64>().ok())
            .is_some_and(|n| n != 0)
        && parts.next().and_then(|n| n.parse::<i64>().ok()) == Some(context)
        && parts
            .next()
            .and_then(|n| n.parse::<i32>().ok())
            .is_some_and(|n| n > 0)
        && parts.next().is_none()
}

impl Document {
    fn live(&self) -> bool {
        !self.state.expired.get() && (self.current)()
    }

    // Only the report wait is allowed to outlive this deadline.
    #[cfg(windows)]
    fn deadline(self: &Rc<Self>) {
        use crate::platform::windows::schedule_browser_timeout;
        let weak = Rc::downgrade(self);
        let timer = schedule_browser_timeout(std::time::Duration::from_secs(5), move || {
            if let Some(doc) = weak.upgrade() {
                doc.expire();
            }
        });
        if timer.is_none() {
            self.expire();
        }
        self.state.timer.replace(timer);
    }

    pub fn expire(&self) {
        self.state.expired.set(true);
        #[cfg(windows)]
        self.state.timer.take();
        if let Some((fallback, done)) = self.state.active.take() {
            done(fallback);
        }
        if let Some((sign, done)) = self.state.waiting.take() {
            done(sign.is_none());
        }
    }

    fn issue(
        self: &Rc<Self>,
        method: &'static str,
        params: Value,
        next: impl FnOnce(Rc<Self>, Value) + 'static,
    ) {
        if !self.live() {
            return;
        }
        let weak = Rc::downgrade(self);
        (self.call)(
            method,
            params,
            Box::new(move |reply| {
                if let Some(doc) = weak.upgrade().filter(|doc| doc.live()) {
                    next(doc, reply);
                }
            }),
        );
    }

    fn root(&self, reply: &Value) -> Option<Root> {
        let root = &reply["frameTree"]["frame"];
        let read = |field: &str| {
            root[field]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 256)
                .map(str::to_owned)
        };
        if root["securityOrigin"] != self.site.as_str() || root.get("parentId").is_some() {
            return None;
        }
        Some(Root {
            frame: read("id")?,
            loader: read("loaderId")?,
        })
    }

    pub fn start(self: &Rc<Self>) {
        #[cfg(windows)]
        self.deadline();
        self.issue("Page.getFrameTree", json!({}), |doc, reply| {
            let Some(root) = doc.root(&reply) else {
                return doc.expire();
            };
            doc.issue(
                "Page.createIsolatedWorld",
                json!({"frameId":root.frame,"worldName":doc.key,"grantUniveralAccess":false}),
                move |doc, reply| {
                    let Some(context) = reply["executionContextId"].as_i64().filter(|id| *id > 0)
                    else {
                        return doc.expire();
                    };
                    doc.pin(root, context);
                },
            );
        });
    }

    fn pin(self: &Rc<Self>, root: Root, context: i64) {
        // This is the ONLY call by number. Its receiver is the context's
        // global proxy. Read only unforgeable properties, publish nothing.
        let pin = "function(site,key){'use strict';
            if(this.location.origin!==site||this.top!==this)return null;
            return {__proto__:null,[key]:true}}";
        let params = json!({
            "executionContextId":context,
            "functionDeclaration":pin,
            "arguments":[{"value":self.site.as_str()},{"value":self.key}],
            "silent":true,"userGesture":false
        });
        self.issue("Runtime.callFunctionOn", params, move |doc, reply| {
            let Some(id) = reply["result"]["objectId"]
                .as_str()
                .filter(|s| address(s, context))
                .map(str::to_owned)
            else {
                return doc.expire();
            };
            doc.issue("Page.getFrameTree", json!({}), move |doc, reply| {
                if doc.root(&reply) != Some(root) {
                    return doc.expire();
                }
                #[cfg(windows)]
                doc.state.timer.take();
                doc.state.object.replace(Some(id));
                doc.listen(true);
                if let Some((sign, done)) = doc.state.waiting.take() {
                    doc.ask(sign.as_ref(), done);
                }
            });
        });
    }

    fn invoke(
        self: &Rc<Self>,
        body: &str,
        args: Value,
        next: impl FnOnce(Rc<Self>, Value) + 'static,
    ) {
        let Some(id) = self.state.object.borrow().clone() else {
            return;
        };
        self.issue(
            "Runtime.callFunctionOn",
            json!({
                "objectId":id, "functionDeclaration":body, "arguments":args,
                "returnByValue":true,"silent":true,"userGesture":false,"awaitPromise":true
            }),
            move |doc, mut reply| {
                let value = reply
                    .pointer_mut("/result/value")
                    .map(Value::take)
                    .unwrap_or_default();
                next(doc, value);
            },
        );
    }

    fn listen(self: &Rc<Self>, first: bool) {
        let body = if first {
            concat!(
                "function(site,key,observe){'use strict';",
                "if(location.origin!==site||this[key]!==true||self!==top||self.origin!==site)return;",
                include_str!("reports.js"),
                include_str!("../sign_in.js"),
                "this[key]={next,forms:globalThis.__zephiumSignIn};return observe?next():null;}"
            )
        } else {
            "function(site,key){'use strict';if(location.origin===site&&this[key])return this[key].next()}"
        };
        self.invoke(
            body,
            json!([{"value":self.site.as_str()},{"value":self.key},{"value":(self.offering)()}]),
            |doc, reply| {
                let Value::Array(mut fields) = reply else {
                    return;
                };
                if !(doc.offering)() {
                    return;
                }
                match fields.as_slice() {
                    [op] if op == "gone" => (doc.send)(SignInMessage::Gone),
                    [op, Value::String(name)] if op == "name" && name.len() <= 1024 => {
                        doc.first.replace(Some(FirstStep {
                            site: doc.site.clone(),
                            name: name.clone(),
                            at: Instant::now(),
                        }));
                    }
                    [op, Value::String(_), Value::String(_)] if op == "sent" => {
                        let Value::String(password) = fields.swap_remove(2) else {
                            return;
                        };
                        let Value::String(mut name) = fields.swap_remove(1) else {
                            return;
                        };
                        if let Some(old) = doc.first.take()
                            && name.is_empty()
                        {
                            name = old.for_site(&doc.site).unwrap_or_default()
                        }
                        if name.trim() == password {
                            name.clear()
                        }
                        if let Some(sign) = SignIn::new(doc.site.clone(), name, password) {
                            (doc.send)(SignInMessage::Sent(sign))
                        }
                    }
                    _ => return,
                }
                doc.listen(false);
            },
        );
    }

    pub fn ask(self: &Rc<Self>, sign: Option<&SignIn>, done: Answer) {
        let fallback = sign.is_none();
        if !self.live() || sign.is_some_and(|s| s.site != self.site) {
            return done(fallback);
        }
        if self.state.object.borrow().is_none() {
            if self.state.waiting.borrow().is_some() {
                return done(fallback);
            }
            self.state.waiting.replace(Some((sign.cloned(), done)));
            return;
        }
        if self.state.active.borrow().is_some() {
            return done(fallback);
        }
        self.state.active.replace(Some((fallback, done)));
        #[cfg(windows)]
        self.deadline();
        let mut args = vec![
            json!({"value":self.site.as_str()}),
            json!({"value":self.key}),
        ];
        let body = if let Some(sign) = sign {
            args.extend([
                json!({"value":sign.name}),
                json!({"value":sign.password.as_str()}),
            ]);
            "function(site,key,name,password){'use strict';if(location.origin!==site||!this[key])return false;return this[key].forms.fill(site,name,password)}"
        } else {
            "async function(site,key){'use strict';if(location.origin!==site||!this[key])return true;await new Promise(r=>setTimeout(r,700));return this[key].forms.stays()}"
        };
        self.invoke(body, Value::Array(args), |doc, result| {
            #[cfg(windows)]
            doc.state.timer.take();
            if let Some((fallback, done)) = doc.state.active.take() {
                done(result.as_bool().unwrap_or(fallback));
            }
        });
    }
}

#[cfg(test)]
mod tests;
