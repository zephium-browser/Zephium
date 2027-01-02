// Shared by the storage scriptlets: `$remove$` takes the key away, anything else is stored as text. A page that may not store anything is left alone.
function zephiumStoreItem(area, key, value) {
    if (typeof key !== 'string' || key === '' || value === null) return;
    try {
        const store = self[area];
        if (value === '$remove$') store.removeItem(key);
        else if (store.getItem(key) !== value) store.setItem(key, value);
    } catch {}
}
