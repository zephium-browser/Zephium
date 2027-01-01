//! The master key WebKit wraps a page's stored encryption keys with. A data
//! store that keeps nothing gets one of its own, in memory, so WebKit never
//! reads or makes the login Keychain's entry for it. A program that keeps its
//! own key gives it to the others.

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
use objc2_foundation::{NSData, NSObjectProtocol};
use objc2_web_kit::WKWebsiteDataStore;

define_class!(
    // SAFETY: an NSObject subclass that only hands out its own bytes.
    #[unsafe(super(NSObject))]
    #[name = "ZephiumPageKeys"]
    #[ivars = [u8; 16]]
    struct PageKeys;

    impl PageKeys {
        #[unsafe(method(webCryptoMasterKey:))]
        fn master_key(&self, done: &DynBlock<dyn Fn(*mut NSData)>) {
            let key = NSData::with_bytes(self.ivars());
            done.call((Retained::as_ptr(&key).cast_mut(),));
        }
    }

    unsafe impl NSObjectProtocol for PageKeys {}
);

/// Makes `store` answer for its pages and workers with a fresh key that lives
/// exactly as long as the store does.
pub(crate) fn answer(store: &WKWebsiteDataStore) -> Result<(), &'static str> {
    let mut key = [0u8; 16];
    // SAFETY: the buffer is exactly as long as the length passed.
    unsafe { libc::arc4random_buf(key.as_mut_ptr().cast(), key.len()) };
    answer_with(store, key)
}

pub(crate) fn answer_with(store: &WKWebsiteDataStore, key: [u8; 16]) -> Result<(), &'static str> {
    if !store.respondsToSelector(sel!(set_delegate:)) {
        return Err("this WebKit cannot be given a key for pages that keep nothing");
    }
    let keys = PageKeys::alloc().set_ivars(key);
    // SAFETY: NSObject's designated initializer.
    let keys: Retained<PageKeys> = unsafe { msg_send![super(keys), init] };
    static OWNER: u8 = 0;
    // SAFETY: the store holds its delegate weakly, so the association is what
    // keeps it, under an address nothing else uses.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            std::ptr::from_ref(store).cast_mut().cast::<AnyObject>(),
            std::ptr::from_ref(&OWNER).cast(),
            Retained::as_ptr(&keys).cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
        let _: () = msg_send![store, set_delegate: &*keys];
    }
    Ok(())
}
