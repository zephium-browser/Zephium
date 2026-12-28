//! The way requests that are not a page's leave this computer.

/// Whether this computer reaches the web through a proxy, so a page that did
/// not come can say where else the fault may be.
pub fn behind_proxy() -> bool {
    zephium_public_fetch::app_is_proxied()
}

/// Every crate of ours that builds its own client takes the app's proxy: the
/// one set in Zephium, else what the system says for each address.
pub(crate) fn install() {
    zephium_engine::recognise_system_proxy(zephium_public_fetch::is_system_proxy);
    zephium_updater::use_proxy(zephium_public_fetch::app_proxy());
    zephium_account::use_proxy(zephium_public_fetch::app_proxy());
    zephium_blocker_service::use_proxy(zephium_public_fetch::app_proxy());
}
