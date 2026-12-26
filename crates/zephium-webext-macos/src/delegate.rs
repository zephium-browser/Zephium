use std::ptr::NonNull;
use std::rc::{Rc, Weak as RcWeak};

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_foundation::{NSArray, NSDate, NSError, NSObjectProtocol, NSSet, NSString, NSURL};
use objc2_web_kit::{
    WKWebExtensionAction, WKWebExtensionContext, WKWebExtensionController,
    WKWebExtensionControllerDelegate, WKWebExtensionMatchPattern, WKWebExtensionMessagePort,
    WKWebExtensionPermission, WKWebExtensionTab, WKWebExtensionTabConfiguration,
    WKWebExtensionWindow, WKWebExtensionWindowConfiguration, WKWebView,
};

use crate::runtime::Shared;
use crate::surface::Tab;
use crate::{access, bridge, created, error, events, native, socket, TabRequest};

/// WebKit draws a popup with the system's colours: in the dark its plain
/// words are white and its ground is dark, whatever the page is written for.
/// Everywhere else a page is light until it says it can be dark.
fn as_a_web_page(page: &WKWebView) {
    let system = objc2::sel!(_setUseSystemAppearance:);
    if page.respondsToSelector(system) {
        let _: () = unsafe { msg_send![page, _setUseSystemAppearance: false] };
    }
}

pub(crate) struct Ivars {
    shared: RcWeak<Shared>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ZephiumWebExtControllerDelegate"]
    #[ivars = Ivars]
    pub(crate) struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    // WebKit's private delegate method for tabs.move; without it the call
    // reports that it is not implemented.
    impl Delegate {
        #[unsafe(method(_webExtensionController:moveTabs:toIndex:inWindow:forExtensionContext:completionHandler:))]
        fn move_tabs(
            &self,
            _controller: &WKWebExtensionController,
            tabs: &NSArray<AnyObject>,
            index: usize,
            window: *mut AnyObject,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let completion = completion.copy();
            let fail = |message: &str| {
                let error = error(message);
                completion.call((Retained::as_ptr(&error).cast_mut(),));
            };
            let Some(shared) = self.shared() else {
                return fail("The browser is closing.");
            };
            let request = {
                let graph = shared.graph.borrow();
                let moved: Option<Vec<_>> = tabs
                    .iter()
                    .take(MAX_MOVED_TABS + 1)
                    .map(|tab| {
                        graph.windows.iter().flat_map(|w| w.tabs()).find(|candidate| {
                            std::ptr::eq(Retained::as_ptr(candidate).cast::<AnyObject>(), &*tab)
                        })
                    })
                    .collect();
                let target = unsafe { window.as_ref() }
                    .and_then(|window| window_id(&shared, window))
                    .or_else(|| moved.as_ref()?.first()?.window().map(|window| window.id()));
                match (moved, target.and_then(|id| graph.window(id))) {
                    (Some(moved), Some(target)) if !moved.is_empty() && moved.len() <= MAX_MOVED_TABS => {
                        if moved
                            .iter()
                            .any(|tab| tab.window().is_none_or(|w| w.id() != target.id()))
                        {
                            Err("Tabs cannot be moved to another window.")
                        } else {
                            let ids: Vec<u64> = moved.iter().map(|tab| tab.id()).collect();
                            let before = target
                                .tabs()
                                .iter()
                                .map(|tab| tab.id())
                                .filter(|id| !ids.contains(id))
                                .nth(index);
                            Ok(TabRequest::Move { tabs: ids, before })
                        }
                    }
                    _ => Err("No tab or window with that id."),
                }
            };
            match request {
                Ok(request) => shared.host().tab_request(
                    request,
                    Box::new(move |result| match result {
                        Ok(_) => completion.call((std::ptr::null_mut(),)),
                        Err(message) => {
                            let error = error(&message);
                            completion.call((Retained::as_ptr(&error).cast_mut(),));
                        }
                    }),
                ),
                Err(message) => fail(message),
            }
        }
    }

    unsafe impl WKWebExtensionControllerDelegate for Delegate {
        #[unsafe(method_id(webExtensionController:openWindowsForExtensionContext:))]
        fn open_windows(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionWindow>>> {
            let windows: Vec<_> = self
                .shared()
                .map(|shared| shared.graph.borrow().windows.clone())
                .unwrap_or_default()
                .into_iter()
                .map(ProtocolObject::from_retained)
                .collect();
            NSArray::from_retained_slice(&windows)
        }

        #[unsafe(method_id(webExtensionController:focusedWindowForExtensionContext:))]
        fn focused_window(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            let window = self
                .shared()
                .and_then(|shared| shared.graph.borrow().focused_window());
            window.map(ProtocolObject::from_retained)
        }

        #[unsafe(method(webExtensionController:openNewTabUsingConfiguration:forExtensionContext:completionHandler:))]
        fn open_new_tab(
            &self,
            _controller: &WKWebExtensionController,
            configuration: &WKWebExtensionTabConfiguration,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut ProtocolObject<dyn WKWebExtensionTab>, *mut NSError)>,
        ) {
            let completion = completion.copy();
            let Some(shared) = self.shared() else {
                return completion.call((
                    std::ptr::null_mut(),
                    Retained::as_ptr(&error("The browser is closing.")).cast_mut(),
                ));
            };
            let request = unsafe {
                TabRequest::Create {
                    extension: context.uniqueIdentifier().to_string(),
                    window: configuration.window().and_then(|window| {
                        let window: &AnyObject = window.as_ref();
                        window_id(&shared, window)
                    }),
                    url: configuration
                        .url()
                        .and_then(|url| url.absoluteString())
                        .map(|url| url.to_string()),
                    active: configuration.shouldBeActive(),
                    pinned: configuration.shouldBePinned(),
                    index: Some(configuration.index()).filter(|index| *index != usize::MAX),
                }
            };
            let weak = Rc::downgrade(&shared);
            shared.host().tab_request(
                request,
                Box::new(move |result| {
                    let refused = completion.clone();
                    let answer = move |tab: Option<Retained<Tab>>| match tab {
                        Some(tab) => {
                            let tab = ProtocolObject::<dyn WKWebExtensionTab>::from_retained(tab);
                            completion
                                .call((Retained::as_ptr(&tab).cast_mut(), std::ptr::null_mut()));
                        }
                        None => completion.call((std::ptr::null_mut(), std::ptr::null_mut())),
                    };
                    match (result, weak.upgrade()) {
                        (Ok(Some(id)), Some(shared)) => {
                            created::when_open(&shared, id, Box::new(answer))
                        }
                        (Err(message), _) => {
                            let error = error(&message);
                            refused
                                .call((std::ptr::null_mut(), Retained::as_ptr(&error).cast_mut()));
                        }
                        _ => answer(None),
                    }
                }),
            );
        }

        // Extension windows open as tabs of the focused window.
        #[unsafe(method(webExtensionController:openNewWindowUsingConfiguration:forExtensionContext:completionHandler:))]
        fn open_new_window(
            &self,
            _controller: &WKWebExtensionController,
            configuration: &WKWebExtensionWindowConfiguration,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<
                dyn Fn(*mut ProtocolObject<dyn WKWebExtensionWindow>, *mut NSError),
            >,
        ) {
            let completion = completion.copy();
            let Some(shared) = self.shared() else {
                return completion.call((std::ptr::null_mut(), std::ptr::null_mut()));
            };
            let urls: Vec<String> = unsafe { configuration.tabURLs() }
                .iter()
                .filter_map(|url| url.absoluteString().map(|url| url.to_string()))
                .collect();
            let extension = unsafe { _context.uniqueIdentifier() }.to_string();
            let mut popouts = shared.popouts.borrow_mut();
            popouts.entry(extension.clone()).or_default();
            drop(popouts);
            for url in &urls {
                let weak = Rc::downgrade(&shared);
                let extension = extension.clone();
                shared.host().tab_request(
                    TabRequest::Create {
                        extension: extension.clone(),
                        window: None,
                        url: Some(url.clone()),
                        active: true,
                        pinned: false,
                        index: None,
                    },
                    Box::new(move |created| {
                        if let (Ok(Some(tab)), Some(shared)) = (created, weak.upgrade()) {
                            let mut popouts = shared.popouts.borrow_mut();
                            let owned = popouts.entry(extension).or_default();
                            owned.push(tab);
                            let excess = owned.len().saturating_sub(32);
                            owned.drain(..excess);
                        }
                    }),
                );
            }
            let window = shared.graph.borrow().focused_window();
            match window {
                Some(window) => {
                    let window = ProtocolObject::<dyn WKWebExtensionWindow>::from_retained(window);
                    completion.call((Retained::as_ptr(&window).cast_mut(), std::ptr::null_mut()));
                }
                None => completion.call((std::ptr::null_mut(), std::ptr::null_mut())),
            }
        }

        #[unsafe(method(webExtensionController:openOptionsPageForExtensionContext:completionHandler:))]
        fn open_options(
            &self,
            _controller: &WKWebExtensionController,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let id = unsafe { context.uniqueIdentifier() }.to_string();
            match (
                self.shared(),
                unsafe { context.optionsPageURL() }.and_then(|url| url.absoluteString()),
            ) {
                (Some(shared), Some(url)) => {
                    shared.host().open_options(&id, &url.to_string());
                    completion.call((std::ptr::null_mut(),));
                }
                _ => {
                    let error = error("This extension has no options page.");
                    completion.call((Retained::as_ptr(&error).cast_mut(),));
                }
            }
        }

        #[unsafe(method(webExtensionController:promptForPermissions:inTab:forExtensionContext:completionHandler:))]
        fn prompt_permissions(
            &self,
            _controller: &WKWebExtensionController,
            permissions: &NSSet<WKWebExtensionPermission>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<WKWebExtensionPermission>>, *mut NSDate)>,
        ) {
            let requested: Vec<String> = permissions.iter().map(|p| p.to_string()).collect();
            let Some(shared) = self.shared() else {
                let none = NSSet::<WKWebExtensionPermission>::new();
                return completion.call((NonNull::from(&*none), std::ptr::null_mut()));
            };
            let granted = permissions.retain();
            let completion = completion.copy();
            let extension = unsafe { context.uniqueIdentifier() }.to_string();
            access::request(
                &shared,
                &extension,
                requested,
                Vec::new(),
                Box::new(move |allowed| {
                    let none = NSSet::<WKWebExtensionPermission>::new();
                    let answer = if allowed { &granted } else { &none };
                    completion.call((NonNull::from(&**answer), std::ptr::null_mut()));
                }),
            );
        }

        // Chrome never prompts when an extension touches a page it lacks
        // access to; the call simply fails. WebKit asks here instead.
        #[unsafe(method(webExtensionController:promptForPermissionToAccessURLs:inTab:forExtensionContext:completionHandler:))]
        fn prompt_urls(
            &self,
            _controller: &WKWebExtensionController,
            _urls: &NSSet<NSURL>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<NSURL>>, *mut NSDate)>,
        ) {
            let none = NSSet::<NSURL>::new();
            completion.call((NonNull::from(&*none), std::ptr::null_mut()));
        }

        #[unsafe(method(webExtensionController:promptForPermissionMatchPatterns:inTab:forExtensionContext:completionHandler:))]
        fn prompt_patterns(
            &self,
            _controller: &WKWebExtensionController,
            patterns: &NSSet<WKWebExtensionMatchPattern>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<WKWebExtensionMatchPattern>>, *mut NSDate)>,
        ) {
            let requested: Vec<String> = patterns
                .iter()
                .map(|p| unsafe { p.string() }.to_string())
                .collect();
            let Some(shared) = self.shared() else {
                let none = NSSet::<WKWebExtensionMatchPattern>::new();
                return completion.call((NonNull::from(&*none), std::ptr::null_mut()));
            };
            let granted = patterns.retain();
            let completion = completion.copy();
            let extension = unsafe { context.uniqueIdentifier() }.to_string();
            access::request(
                &shared,
                &extension,
                Vec::new(),
                requested,
                Box::new(move |allowed| {
                    let none = NSSet::<WKWebExtensionMatchPattern>::new();
                    let answer = if allowed { &granted } else { &none };
                    completion.call((NonNull::from(&**answer), std::ptr::null_mut()));
                }),
            );
        }

        // A change to a background tab's own action shows nowhere until that
        // tab is activated, which refreshes the toolbar anyway.
        #[unsafe(method(webExtensionController:didUpdateAction:forExtensionContext:))]
        fn did_update_action(
            &self,
            _controller: &WKWebExtensionController,
            action: &WKWebExtensionAction,
            context: &WKWebExtensionContext,
        ) {
            let Some(shared) = self.shared() else {
                return;
            };
            let shown = unsafe { action.associatedTab() }.is_none_or(|tab| {
                let tab: &AnyObject = tab.as_ref();
                shared.graph.borrow().windows.iter().any(|window| {
                    window.active_tab().is_some_and(|active| {
                        std::ptr::eq(Retained::as_ptr(&active).cast::<AnyObject>(), tab)
                    })
                })
            });
            if shown {
                let id = unsafe { context.uniqueIdentifier() }.to_string();
                shared.host().action_changed(&id);
            }
        }

        #[unsafe(method(webExtensionController:presentPopupForAction:forExtensionContext:completionHandler:))]
        fn present_popup(
            &self,
            _controller: &WKWebExtensionController,
            action: &WKWebExtensionAction,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let id = unsafe { context.uniqueIdentifier() }.to_string();
            if let Some(page) = unsafe { action.popupWebView() } {
                as_a_web_page(&page);
            }
            let shown = self
                .shared()
                .is_some_and(|shared| shared.host().present_popup(&id, action));
            if !shown {
                unsafe { action.closePopup() };
                let error = error("The popup could not be shown.");
                return completion.call((Retained::as_ptr(&error).cast_mut(),));
            }
            completion.call((std::ptr::null_mut(),));
        }

        #[unsafe(method(webExtensionController:sendMessage:toApplicationWithIdentifier:forExtensionContext:replyHandler:))]
        fn send_message(
            &self,
            _controller: &WKWebExtensionController,
            message: &AnyObject,
            application: Option<&NSString>,
            context: &WKWebExtensionContext,
            reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>,
        ) {
            let application = application.map(|id| id.to_string()).unwrap_or_default();
            match self.shared() {
                Some(shared) if application == bridge::APPLICATION => {
                    bridge::handle(&shared, context, message, reply);
                }
                Some(shared) => {
                    if let Err(message) =
                        native::send(&shared, context, &application, message, reply)
                    {
                        let error = error(&message);
                        reply.call((std::ptr::null_mut(), Retained::as_ptr(&error).cast_mut()));
                    }
                }
                None => {
                    let error = error("Specified native messaging host not found.");
                    reply.call((std::ptr::null_mut(), Retained::as_ptr(&error).cast_mut()));
                }
            }
        }

        #[unsafe(method(webExtensionController:connectUsingMessagePort:forExtensionContext:completionHandler:))]
        fn connect(
            &self,
            _controller: &WKWebExtensionController,
            port: &WKWebExtensionMessagePort,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let application = unsafe { port.applicationIdentifier() }
                .map(|id| id.to_string())
                .unwrap_or_default();
            match self.shared() {
                Some(shared) if application == socket::APPLICATION => {
                    socket::connect(&shared, context, port);
                    completion.call((std::ptr::null_mut(),));
                }
                Some(shared) if application == events::APPLICATION => {
                    events::connect(&shared, context, port);
                    completion.call((std::ptr::null_mut(),));
                }
                Some(shared) => match native::connect(&shared, context, port, &application) {
                    Ok(()) => completion.call((std::ptr::null_mut(),)),
                    Err(message) => {
                        let error = error(&message);
                        completion.call((Retained::as_ptr(&error).cast_mut(),));
                    }
                },
                None => {
                    let error = error("Specified native messaging host not found.");
                    completion.call((Retained::as_ptr(&error).cast_mut(),));
                }
            }
        }
    }
);

impl Delegate {
    pub(crate) fn new(mtm: MainThreadMarker, shared: RcWeak<Shared>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { shared });
        unsafe { msg_send![super(this), init] }
    }

    fn shared(&self) -> Option<Rc<Shared>> {
        self.ivars().shared.upgrade()
    }
}

/// Bounds the work one tabs.move asks of the browser.
const MAX_MOVED_TABS: usize = 64;

fn window_id(shared: &Shared, window: &AnyObject) -> Option<u64> {
    let graph = shared.graph.borrow();
    graph
        .windows
        .iter()
        .find(|candidate| std::ptr::eq(Retained::as_ptr(candidate).cast::<AnyObject>(), window))
        .map(|window| window.id())
}
