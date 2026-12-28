use std::cell::RefCell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use system_configuration::core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{kCFAllocatorDefault, CFIndex, CFType, TCFType},
    dictionary::{CFDictionary, CFDictionaryRef},
    number::CFNumber,
    runloop::{
        CFRunLoop, CFRunLoopRunResult, CFRunLoopSource, CFRunLoopSourceInvalidate,
        CFRunLoopSourceRef,
    },
    string::{CFString, CFStringRef},
    url::{CFURLCreateWithString, CFURLRef, CFURL},
};
use system_configuration::dynamic_store::SCDynamicStoreBuilder;

use super::{mac_route, revision_of, Flag, MacProxies, Scoped};
use super::{MAX_SCOPED_ENTRIES, SCOPED_ENABLE_KEYS};
use crate::route::Route;

/// A proxy script that takes longer than this is given up.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(10);

type Settings = CFDictionary<CFString, CFType>;
type Callback = unsafe extern "C" fn(*mut c_void, CFArrayRef, *const c_void);

#[repr(C)]
struct ClientContext {
    version: CFIndex,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    describe: *const c_void,
}

#[link(name = "CFNetwork", kind = "framework")]
unsafe extern "C" {
    fn CFNetworkCopyProxiesForURL(url: CFURLRef, settings: CFDictionaryRef) -> CFArrayRef;
    fn CFNetworkExecuteProxyAutoConfigurationURL(
        script: CFURLRef,
        target: CFURLRef,
        done: Callback,
        context: *mut ClientContext,
    ) -> CFRunLoopSourceRef;
    fn CFNetworkExecuteProxyAutoConfigurationScript(
        script: CFStringRef,
        target: CFURLRef,
        done: Callback,
        context: *mut ClientContext,
    ) -> CFRunLoopSourceRef;
}

fn number(proxies: &Settings, key: &'static str) -> Option<i64> {
    proxies
        .find(CFString::from_static_string(key))
        .and_then(|value| value.downcast::<CFNumber>())
        .and_then(|value| value.to_i64())
}

fn text(proxies: &Settings, key: &'static str) -> Option<String> {
    proxies
        .find(CFString::from_static_string(key))
        .and_then(|value| value.downcast::<CFString>())
        .map(|value| value.to_string())
}

fn flag(proxies: &Settings, key: &'static str) -> Flag {
    match proxies.find(CFString::from_static_string(key)) {
        None => Flag::Absent,
        Some(value) => value
            .downcast::<CFNumber>()
            .and_then(|value| value.to_i64())
            .map_or(Flag::Other, Flag::Number),
    }
}

/// `value` as a dictionary of a property list: string keys, CF values.
fn dictionary(value: &CFType) -> Option<Settings> {
    let entry = value.downcast::<CFDictionary>()?;
    // SAFETY: `entry` is a live CFDictionary (checked by `downcast`) from a property
    // list, so every key and value is a CF object and may be read as `CFType`.
    Some(unsafe { TCFType::wrap_under_get_rule(entry.as_concrete_TypeRef()) })
}

fn scoped(proxies: &Settings) -> Scoped {
    let Some(value) = proxies.find(CFString::from_static_string("__SCOPED__")) else {
        return Scoped::Absent;
    };
    let Some(scoped) = value.downcast::<CFDictionary>() else {
        return Scoped::Unreadable;
    };
    if scoped.len() > MAX_SCOPED_ENTRIES {
        return Scoped::Unreadable;
    }
    let (_, values) = scoped.get_keys_and_values();
    Scoped::Entries(
        values
            .into_iter()
            .map(|value| {
                if value.is_null() {
                    return None;
                }
                // SAFETY: `value` is a non-null value of `scoped`, which is alive and retains it;
                // the get rule takes our own reference.
                let value = unsafe { CFType::wrap_under_get_rule(value) };
                let entry = dictionary(&value)?;
                Some(SCOPED_ENABLE_KEYS.map(|key| flag(&entry, key)))
            })
            .collect(),
    )
}

/// The settings an answer depends on, as one number.
fn revision(proxies: &Settings) -> u64 {
    let numbers = [
        "HTTPEnable",
        "HTTPPort",
        "HTTPSEnable",
        "HTTPSPort",
        "SOCKSEnable",
        "SOCKSPort",
        "ProxyAutoConfigEnable",
        "ProxyAutoDiscoveryEnable",
        "ExcludeSimpleHostnames",
    ]
    .map(|key| number(proxies, key));
    let texts = [
        "HTTPProxy",
        "HTTPSProxy",
        "SOCKSProxy",
        "ProxyAutoConfigURLString",
        "ProxyAutoConfigJavaScript",
    ]
    .map(|key| text(proxies, key));
    let exceptions = proxies
        .find(CFString::from_static_string("ExceptionsList"))
        .map(|list| format!("{list:?}"));
    revision_of(&(numbers, texts, exceptions))
}

fn settings() -> Option<Settings> {
    SCDynamicStoreBuilder::new("zephium-public-fetch")
        .build()?
        .get_proxies()
}

fn facts(proxies: &Settings) -> MacProxies {
    let enabled = |key| number(proxies, key) == Some(1);
    MacProxies {
        auto_config: enabled("ProxyAutoConfigEnable"),
        auto_discovery: enabled("ProxyAutoDiscoveryEnable"),
        http: enabled("HTTPEnable"),
        https: enabled("HTTPSEnable"),
        socks: enabled("SOCKSEnable"),
        scoped: scoped(proxies),
        supplemental: proxies
            .find(CFString::from_static_string("__SUPPLEMENTAL__"))
            .is_some(),
        revision: revision(proxies),
    }
}

pub(crate) fn system_route() -> Route {
    settings().map_or(Route::Unsupported, |proxies| mac_route(&facts(&proxies)))
}

pub(crate) fn resolve(url: &url::Url) -> Route {
    settings().map_or(Route::Unsupported, |proxies| resolve_with(&proxies, url))
}

/// One proxy the system named for an address.
enum Named {
    Route(Route),
    Script(CFType),
}

fn cf_url(text: &str) -> Option<CFURL> {
    let text = CFString::new(text);
    // SAFETY: `text` is a live string; a null result is checked below.
    let url = unsafe {
        CFURLCreateWithString(
            kCFAllocatorDefault,
            text.as_concrete_TypeRef(),
            std::ptr::null(),
        )
    };
    // SAFETY: a non-null result follows the create rule.
    (!url.is_null()).then(|| unsafe { CFURL::wrap_under_create_rule(url) })
}

/// The first of the proxies a script listed: what the system would try first.
fn first(list: CFArrayRef) -> Route {
    if list.is_null() {
        return Route::Unsupported;
    }
    // SAFETY: `list` is a live CFArray; the get rule takes our own reference.
    let list: CFArray<CFType> = unsafe { TCFType::wrap_under_get_rule(list) };
    match list.get(0).map(|entry| named(&entry)) {
        Some(Named::Route(route)) => route,
        _ => Route::Unsupported,
    }
}

/// One entry of a proxy list.
fn named(entry: &CFType) -> Named {
    let unsupported = Named::Route(Route::Unsupported);
    let Some(entry) = dictionary(entry) else {
        return unsupported;
    };
    let server = |kind: fn(Route) -> Route| {
        let host = text(&entry, "kCFProxyHostNameKey").unwrap_or_default();
        let port = number(&entry, "kCFProxyPortNumberKey").unwrap_or_default();
        let address = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        Named::Route(kind(crate::route::http_proxy(&address)))
    };
    match text(&entry, "kCFProxyTypeKey").as_deref() {
        Some("kCFProxyTypeNone") => Named::Route(Route::Direct),
        Some("kCFProxyTypeHTTP" | "kCFProxyTypeHTTPS") => server(|route| route),
        Some("kCFProxyTypeSOCKS") => server(|route| match route {
            Route::Http { host, port } => Route::Socks { host, port },
            other => other,
        }),
        Some("kCFProxyTypeAutoConfigurationURL") => entry
            .find(CFString::from_static_string(
                "kCFProxyAutoConfigurationURLKey",
            ))
            .map_or(unsupported, |script| Named::Script(script.clone())),
        Some("kCFProxyTypeAutoConfigurationJavaScript") => entry
            .find(CFString::from_static_string(
                "kCFProxyAutoConfigurationJavaScriptKey",
            ))
            .map_or(unsupported, |script| Named::Script(script.clone())),
        _ => unsupported,
    }
}

/// What the system's own rules give for `url`: exceptions, then a proxy, or
/// whatever its script answers.
fn resolve_with(proxies: &Settings, url: &url::Url) -> Route {
    let Some(target) = cf_url(url.as_str()) else {
        return Route::Unsupported;
    };
    // SAFETY: both arguments are live; the result follows the create rule.
    let list = unsafe {
        CFNetworkCopyProxiesForURL(target.as_concrete_TypeRef(), proxies.as_concrete_TypeRef())
    };
    if list.is_null() {
        return Route::Unsupported;
    }
    // SAFETY: non-null and owned by us; released when `owned` drops.
    let owned: CFArray<CFType> = unsafe { TCFType::wrap_under_create_rule(list) };
    follow(&owned, &target)
}

/// The system's list in its own order. A script that cannot be had leaves what
/// is listed after it, as it does for the pages: a proxy set by hand, else
/// none.
fn follow(list: &CFArray<CFType>, target: &CFURL) -> Route {
    let mut passed = false;
    for entry in list.iter() {
        match named(&entry) {
            Named::Route(route) => return route,
            Named::Script(script) => match run(&script, target) {
                Some(route) => return route,
                None => passed = true,
            },
        }
    }
    if passed {
        Route::Direct
    } else {
        Route::Unsupported
    }
}

/// `Some(None)` once the script could not be fetched or run.
type Answer = RefCell<Option<Option<Route>>>;

unsafe extern "C" fn answered(info: *mut c_void, list: CFArrayRef, error: *const c_void) {
    // SAFETY: `info` is the `Answer` `run` keeps alive until the source is invalidated.
    let answer = unsafe { &*info.cast::<Answer>() };
    *answer.borrow_mut() = Some(error.is_null().then(|| first(list)));
}

/// Has the system run a proxy script, fetching it first when it is an address,
/// and waits on this thread. The script runs in the system's process, not ours.
/// `None` when it cannot be had.
fn run(script: &CFType, target: &CFURL) -> Option<Route> {
    let answer = Answer::default();
    let mut context = ClientContext {
        version: 0,
        info: std::ptr::from_ref(&answer).cast_mut().cast(),
        retain: std::ptr::null(),
        release: std::ptr::null(),
        describe: std::ptr::null(),
    };
    let target = target.as_concrete_TypeRef();
    let source = if let Some(address) = script.downcast::<CFURL>() {
        let address = address.as_concrete_TypeRef();
        // SAFETY: every argument is live, and `answer` outlives the source.
        unsafe {
            CFNetworkExecuteProxyAutoConfigurationURL(address, target, answered, &mut context)
        }
    } else if let Some(text) = script.downcast::<CFString>() {
        let text = text.as_concrete_TypeRef();
        // SAFETY: as above.
        unsafe {
            CFNetworkExecuteProxyAutoConfigurationScript(text, target, answered, &mut context)
        }
    } else {
        return Some(Route::Unsupported);
    };
    if source.is_null() {
        return None;
    }
    // SAFETY: non-null and returned retained.
    let source = unsafe { CFRunLoopSource::wrap_under_create_rule(source) };
    let mode = CFString::from_static_string("zephium.proxy");
    CFRunLoop::get_current().add_source(&source, mode.as_concrete_TypeRef());
    let deadline = Instant::now() + SCRIPT_TIMEOUT;
    while answer.borrow().is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero()
            || CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), left, true)
                == CFRunLoopRunResult::Finished
        {
            break;
        }
    }
    // SAFETY: invalidating keeps a late answer from reaching `answer`.
    unsafe { CFRunLoopSourceInvalidate(source.as_concrete_TypeRef()) };
    answer.into_inner().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use system_configuration::core_foundation::array::CFArray;

    fn settings_of(pairs: &[(&'static str, CFType)]) -> Settings {
        let pairs: Vec<_> = pairs
            .iter()
            .map(|(key, value)| (CFString::from_static_string(key), value.clone()))
            .collect();
        CFDictionary::from_CFType_pairs(&pairs)
    }

    fn on() -> CFType {
        CFNumber::from(1).into_CFType()
    }

    fn word(text: &str) -> CFType {
        CFString::new(text).into_CFType()
    }

    fn ask(settings: &Settings, url: &str) -> Route {
        resolve_with(settings, &url::Url::parse(url).unwrap())
    }

    fn http(host: &str, port: u16) -> Route {
        Route::Http {
            host: host.into(),
            port,
        }
    }

    const SCRIPT: &str = r#"function FindProxyForURL(url, host) {
        if (shExpMatch(host, "*.internal.test")) return "DIRECT";
        if (host == "socks.test") return "SOCKS s.test:1080";
        return "PROXY p.test:3128; DIRECT";
    }"#;

    #[test]
    fn exceptions_are_the_systems_own_and_never_reach_the_proxy() {
        let exceptions = CFArray::from_CFTypes(&[CFString::new("*.internal.test")]);
        let settings = settings_of(&[
            ("HTTPSEnable", on()),
            ("HTTPSProxy", word("p.test")),
            ("HTTPSPort", CFNumber::from(8080).into_CFType()),
            ("ExceptionsList", exceptions.into_CFType()),
            ("ExcludeSimpleHostnames", on()),
        ]);
        assert_eq!(ask(&settings, "https://docs.test/"), http("p.test", 8080));
        assert_eq!(ask(&settings, "https://wiki.internal.test/"), Route::Direct);
        assert_eq!(ask(&settings, "https://intranet/"), Route::Direct);
    }

    #[test]
    fn a_script_answers_for_each_address() {
        let settings = settings_of(&[
            ("ProxyAutoConfigEnable", on()),
            ("ProxyAutoConfigJavaScript", word(SCRIPT)),
        ]);
        assert_eq!(ask(&settings, "https://docs.test/"), http("p.test", 3128));
        assert_eq!(ask(&settings, "https://a.internal.test/"), Route::Direct);
        assert_eq!(
            ask(&settings, "https://socks.test/"),
            Route::Socks {
                host: "s.test".into(),
                port: 1080
            }
        );
    }

    #[test]
    fn a_script_is_fetched_from_its_address() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/proxy.pac", server.local_addr().unwrap());
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = server.accept() {
                let mut request = [0; 2048];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{SCRIPT}",
                    SCRIPT.len()
                );
            }
        });
        let settings = settings_of(&[
            ("ProxyAutoConfigEnable", on()),
            ("ProxyAutoConfigURLString", word(&address)),
        ]);
        assert_eq!(ask(&settings, "https://docs.test/"), http("p.test", 3128));
    }

    #[test]
    fn a_script_that_cannot_be_had_leaves_what_the_system_lists_next() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let gone = format!("http://127.0.0.1:{port}/proxy.pac");
        let mut pairs = vec![
            ("ProxyAutoConfigEnable", on()),
            ("ProxyAutoConfigURLString", word(&gone)),
        ];
        let url = "https://docs.test/";
        assert_eq!(ask(&settings_of(&pairs), url), Route::Direct);
        let broken = settings_of(&[
            ("ProxyAutoConfigEnable", on()),
            (
                "ProxyAutoConfigJavaScript",
                word("function FindProxyForURL(url, host) { throw 1; }"),
            ),
        ]);
        assert_eq!(ask(&broken, url), Route::Direct);
        // A proxy set beside it is what the pages take, so never around it.
        pairs.extend([
            ("HTTPSEnable", on()),
            ("HTTPSProxy", word("p.test")),
            ("HTTPSPort", CFNumber::from(8080).into_CFType()),
        ]);
        assert_eq!(ask(&settings_of(&pairs), url), http("p.test", 8080));
    }

    #[test]
    fn reading_this_hosts_proxy_dictionary_returns() {
        let _ = settings().map(|proxies| facts(&proxies));
    }
}
