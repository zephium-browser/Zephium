// Implements set-session-storage-item from uBlock Origin's wiki, Resources Library: a fixed set of words or a small number.
function zephiumSetSessionStorageItem(key, raw) {
    zephiumStoreItem('sessionStorage', key, raw === '$remove$' ? raw : zephiumAnswer(raw, true));
}
