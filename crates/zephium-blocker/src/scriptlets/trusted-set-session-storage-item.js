// Implements trusted-set-session-storage-item from uBlock Origin's wiki, Resources Library: any value, with the times it names filled in.
function zephiumTrustedSetSessionStorageItem(key, raw = '') {
    zephiumStoreItem('sessionStorage', key, zephiumAnswerTime(raw));
}
