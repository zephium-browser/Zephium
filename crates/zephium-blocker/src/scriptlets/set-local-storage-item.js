// Implements set-local-storage-item from uBlock Origin's wiki, Resources Library: a fixed set of words or a small number.
function zephiumSetLocalStorageItem(key, raw) {
    zephiumStoreItem('localStorage', key, raw === '$remove$' ? raw : zephiumAnswer(raw, true));
}
