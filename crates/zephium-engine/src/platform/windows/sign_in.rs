//! WebView2 adapter for the document-owned sign-in channel.
use crate::navigation_epoch::{NavigationEpoch, NavigationEpochTracker};
use crate::platform::sign_in::{
    channel::{Call, Document, Reply},
    keeps, offers, FirstStep, SignInMessage,
};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows_core::{GUID, HSTRING};
use wry::WebViewExtWindows;
use zephium_core::{
    ids::ProfileId,
    sign_in::{SignIn, SignInSite},
};
use zeroize::Zeroizing;

fn transport(view: &wry::WebView) -> Call {
    let core = view.webview();
    Rc::new(move |method, params: Value, done: Reply| {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status, response| {
                let response = Zeroizing::new(response);
                let value = if status.is_ok() && response.len() <= 512 * 1024 {
                    serde_json::from_str(&response).unwrap_or_default()
                } else {
                    Value::Null
                };
                done(value);
                Ok(())
            },
        ));
        let data = Zeroizing::new(params.to_string());
        // SAFETY: WebView2 copies both strings on the owning STA. Pending
        // callbacks hold no controller or document alive.
        let _ = unsafe {
            core.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(data.as_str()),
                &handler,
            )
        };
    })
}

pub(crate) struct SignInForms {
    call: Call,
    navigation: NavigationEpochTracker,
    profile: ProfileId,
    first: Rc<RefCell<Option<FirstStep>>>,
    send: Rc<dyn Fn(SignInMessage)>,
    document: RefCell<Option<Rc<Document>>>,
}
impl SignInForms {
    pub(crate) fn install(
        view: &wry::WebView,
        navigation: NavigationEpochTracker,
        profile: ProfileId,
        send: impl Fn(SignInMessage) + 'static,
    ) -> Option<Self> {
        keeps(profile).then(|| Self {
            call: transport(view),
            navigation,
            profile,
            first: Default::default(),
            send: Rc::new(send),
            document: Default::default(),
        })
    }

    pub(crate) fn commit(&self, epoch: NavigationEpoch) {
        self.document.take();
        if offers(self.profile) {
            self.open(epoch)
        }
    }

    fn open(&self, epoch: NavigationEpoch) {
        let Some((now, url)) = self.navigation.committed_snapshot() else {
            return;
        };
        if now != epoch || !keeps(self.profile) {
            return;
        }
        let Some(site) = url::Url::parse(&url).ok().and_then(|u| SignInSite::of(&u)) else {
            return;
        };
        let Ok(random) = GUID::new() else { return };
        let profile = self.profile;
        let nav = self.navigation.clone();
        let doc = Rc::new(Document {
            site,
            key: format!("zephium-login-{:032x}", random.to_u128()),
            call: self.call.clone(),
            send: self.send.clone(),
            first: self.first.clone(),
            current: Box::new(move || {
                nav.current_committed() == Some(epoch)
                    && !nav.document_replaced(epoch)
                    && keeps(profile)
            }),
            offering: Box::new(move || offers(profile)),
            state: Default::default(),
        });
        self.document.replace(Some(doc.clone()));
        doc.start();
    }

    pub(crate) fn fill(&self, sign: &SignIn, done: impl Fn(bool) + 'static) {
        // With offers turned off a press is the first reason to contact the page.
        if self.document.borrow().is_none()
            && let Some(epoch) = self.navigation.current_committed()
        {
            self.open(epoch);
        }
        let doc = self.document.borrow().clone();
        match doc {
            Some(doc) => doc.ask(Some(sign), Box::new(done)),
            None => done(false),
        }
    }
    pub(crate) fn stays(&self, done: impl Fn(bool) + 'static) {
        let doc = self.document.borrow().clone();
        match doc {
            Some(doc) => doc.ask(None, Box::new(done)),
            None => done(true),
        }
    }
}
