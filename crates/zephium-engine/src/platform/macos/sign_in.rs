//! The browser's own side of a site's sign-in form on WebKit: what a person
//! typed, so it can be kept if they say so, and what they kept, filled in
//! when they ask.
//!
//! Like the store's button, the script lives in a content world of its own.
//! The page can neither reach it nor post to its handler, and WebKit names
//! the world, frame and view of every message. The site is WebKit's own word
//! for the frame, never the page's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass as _, MainThreadOnly};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSError, NSNumber, NSObjectProtocol, NSString,
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView,
};
use url::Url;
use zephium_core::ids::ProfileId;
use zephium_core::sign_in::{SignIn, SignInSite};

const WORLD: &str = "zephium-sign-in";
const HANDLER: &str = "zephiumSignIn";
/// A message holds at most this much; the limits of a [`SignIn`] are lower.
const MAX_PART_UTF16: usize = 4096;

pub(crate) enum SignInMessage {
    /// The person sent this; whether it worked is not known yet.
    Sent(SignIn),
    /// The form it was typed into is no longer there.
    Gone,
}

thread_local! {
    /// Profiles that keep passwords, and whether they offer to. A private
    /// window's is never here, so its pages carry no script at all.
    static KEEPING: RefCell<HashMap<ProfileId, bool>> = RefCell::new(HashMap::new());
}

pub(crate) fn keeps(profile: ProfileId) -> bool {
    KEEPING.with(|keeping| keeping.borrow().contains_key(&profile))
}
fn offers(profile: ProfileId) -> bool {
    KEEPING.with(|keeping| keeping.borrow().get(&profile).copied().unwrap_or(false))
}
pub(crate) fn set_keeping(profile: ProfileId, offers: bool) {
    KEEPING.with(|keeping| keeping.borrow_mut().insert(profile, offers));
}

pub(crate) fn remove_profile(profile: ProfileId) {
    KEEPING.with_borrow_mut(|keeping| keeping.remove(&profile));
}

struct FirstStep {
    site: SignInSite,
    name: String,
    at: Instant,
}
impl FirstStep {
    fn for_site(self, site: &SignInSite) -> Option<String> {
        (self.site == *site && self.at.elapsed() < Duration::from_secs(60)).then_some(self.name)
    }
}

struct HandlerIvars {
    first: RefCell<Option<FirstStep>>,
    page: Weak<WKWebView>,
    world: Retained<WKContentWorld>,
    profile: ProfileId,
    on_message: Box<dyn Fn(SignInMessage)>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumSignInHandler"]
    // Boxed: Objective-C keeps nothing aligned as widely as a profile's id.
    #[ivars = Box<HandlerIvars>]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    unsafe impl WKScriptMessageHandler for Handler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let ivars = self.ivars();
            if let Some(message) = admit(ivars, message) {
                // Never unwind through WebKit's Objective-C callback frame.
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| (ivars.on_message)(message)));
            }
        }
    }
);

fn admit(ivars: &HandlerIvars, message: &WKScriptMessage) -> Option<SignInMessage> {
    // A password manager that took over, or a switch turned off since.
    if !offers(ivars.profile) || super::autofill::is_off(ivars.profile) {
        return None;
    }
    let page = ivars.page.load()?;
    // SAFETY: WebKit delivers the message on the main thread and keeps it
    // alive for this call; every accessor returns retained objects.
    let (world, frame, view, body) = unsafe {
        (
            message.world(),
            message.frameInfo(),
            message.webView(),
            message.body(),
        )
    };
    if Retained::as_ptr(&world) != Retained::as_ptr(&ivars.world)
        || view.is_none_or(|view| Retained::as_ptr(&view) != Retained::as_ptr(&page))
    {
        return None;
    }
    // SAFETY: as above.
    let (main, origin) = unsafe { (frame.isMainFrame(), frame.securityOrigin()) };
    if !main {
        return None;
    }
    let parts = body.downcast::<NSArray>().ok()?;
    let part = |n: usize| {
        let part = (n < parts.count()).then(|| parts.objectAtIndex(n))?;
        let part = part.downcast::<NSString>().ok()?;
        (part.length() <= MAX_PART_UTF16).then(|| part.to_string())
    };
    match part(0)?.as_str() {
        "gone" => Some(SignInMessage::Gone),
        action @ ("sent" | "name") => {
            // SAFETY: as above.
            let (scheme, host, port) = unsafe { (origin.protocol(), origin.host(), origin.port()) };
            let port = u16::try_from(port).ok()?;
            let host = host.to_string();
            let host = if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]")
            } else {
                host
            };
            let mut address = format!("{scheme}://{host}");
            if port != 0 {
                address.push_str(&format!(":{port}"));
            }
            let site = SignInSite::of(&Url::parse(&address).ok()?)?;
            let mut name = part(1)?;
            if action == "name" {
                ivars.first.replace(Some(FirstStep {
                    site,
                    name,
                    at: Instant::now(),
                }));
                return None;
            }
            if let Some(first) = ivars.first.take()
                && name.is_empty()
            {
                name = first.for_site(&site).unwrap_or_default();
            }
            let password = part(2)?;
            if name.trim() == password {
                name.clear();
            }
            SignIn::new(site, name, password).map(SignInMessage::Sent)
        }
        _ => None,
    }
}

/// The world and handler of one view; dropping it removes the handler.
pub(crate) struct SignInForms {
    controller: Retained<WKUserContentController>,
    world: Retained<WKContentWorld>,
    page: Weak<WKWebView>,
    _handler: Retained<Handler>,
}

impl SignInForms {
    pub(crate) fn install(
        page: &WKWebView,
        profile: ProfileId,
        on_message: impl Fn(SignInMessage) + 'static,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: main thread proven above; the name is constant ASCII.
        let world = unsafe { WKContentWorld::worldWithName(&NSString::from_str(WORLD), mtm) };
        // SAFETY: main-thread WebKit calls on a live view.
        let controller = unsafe { page.configuration().userContentController() };
        let handler = Handler::alloc(mtm).set_ivars(Box::new(HandlerIvars {
            first: RefCell::default(),
            page: Weak::from(page),
            world: world.clone(),
            profile,
            on_message: Box::new(on_message),
        }));
        // SAFETY: a freshly allocated instance with initialized ivars.
        let handler: Retained<Handler> = unsafe { msg_send![super(handler), init] };
        objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*handler),
                &world,
                &NSString::from_str(HANDLER),
            );
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(include_str!("sign_in.js")),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &world,
            );
            controller.addUserScript(&script);
        }))
        .ok()?;
        Some(Self {
            controller,
            world,
            page: Weak::from(page),
            _handler: handler,
        })
    }

    /// Fills what the person chose into the form of the document that is
    /// shown now. The script refuses any other site.
    pub(crate) fn fill(&self, sign_in: &SignIn, done: impl Fn(bool) + 'static) {
        self.ask(
            "return globalThis.__zephiumSignIn?.fill(site, name, password) ?? false;",
            &[
                ("site", sign_in.site.as_str()),
                ("name", &sign_in.name),
                ("password", &sign_in.password),
            ],
            false,
            done,
        );
    }
    /// Whether the document still asks for a password, once it has had a
    /// moment to draw itself.
    pub(crate) fn stays(&self, done: impl Fn(bool) + 'static) {
        self.ask(
            "await new Promise((next) => setTimeout(next, 700)); \
             return globalThis.__zephiumSignIn?.stays() ?? true;",
            &[],
            true,
            done,
        );
    }
    fn ask(
        &self,
        body: &str,
        given: &[(&str, &str)],
        fallback: bool,
        done: impl Fn(bool) + 'static,
    ) {
        let Some(page) = self.page.load() else {
            return done(fallback);
        };
        let names: Vec<_> = given.iter().map(|(n, _)| NSString::from_str(n)).collect();
        let values: Vec<Retained<AnyObject>> = given
            .iter()
            .map(|(_, v)| NSString::from_str(v).into())
            .collect();
        let names: Vec<&NSString> = names.iter().map(|n| &**n).collect();
        let given = NSDictionary::from_retained_objects(&names, &values);
        let answer = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
            // SAFETY: WebKit keeps the value alive for the block's call.
            let yes = unsafe { value.as_ref() }
                .and_then(|value| value.downcast_ref::<NSNumber>())
                .map_or(fallback, NSNumber::boolValue);
            done(yes);
        });
        // SAFETY: main-thread WebKit call on a live view and world; no frame
        // means the main one.
        unsafe {
            page.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                Some(&given),
                None,
                &self.world,
                Some(&answer),
            );
        }
    }
}

impl Drop for SignInForms {
    fn drop(&mut self) {
        let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            self.controller
                .removeScriptMessageHandlerForName_contentWorld(
                    &NSString::from_str(HANDLER),
                    &self.world,
                );
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_takes_the_handler() {
        use objc2::ClassType as _;
        assert_eq!(Handler::class().name(), c"ZephiumSignInHandler");
    }

    #[test]
    fn a_first_step_belongs_to_one_site_for_one_minute() {
        let site = SignInSite::parse("https://shop.example").unwrap();
        let first = |at| FirstStep {
            site: site.clone(),
            name: "ana".into(),
            at,
        };
        let now = Instant::now();
        assert_eq!(first(now).for_site(&site).as_deref(), Some("ana"));
        assert!(first(now - Duration::from_secs(61))
            .for_site(&site)
            .is_none());
        for other in ["https://shop.example:444", "https://other.example"] {
            assert!(first(now)
                .for_site(&SignInSite::parse(other).unwrap())
                .is_none());
        }
    }
    #[test]
    fn removing_one_profile_drops_its_forms_only() {
        let (a, b) = (ProfileId::generate(), ProfileId::generate());
        set_keeping(a, true);
        set_keeping(b, false);
        remove_profile(a);
        assert!(!keeps(a) && !offers(a) && keeps(b) && !offers(b));
        remove_profile(b);
    }
}
