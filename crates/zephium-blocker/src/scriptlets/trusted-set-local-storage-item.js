// Implements trusted-set-local-storage-item from uBlock Origin's wiki, Resources Library: any value, with the times it names filled in.
function zephiumTrustedSetLocalStorageItem(key, raw = '') {
    zephiumStoreItem('localStorage', key, zephiumAnswerTime(raw));
}
